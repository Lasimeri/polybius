//! Port of `packages/shared/src/web-remote-control-rpc-transport.ts`: the raw RPC transport of
//! web remote control: the frame and ack schemas, the exact byte measurement of the relay
//! envelope, the fragmenting encoder and the single-assembly state machine of the receiver.
//!
//! The schemas, the exact measurement, the encoding and the single-assembly state machine share
//! one set of physical invariants.
//!
//! Differences from the TypeScript:
//! - Limits and sequence numbers are `u64`; the TypeScript `Number.isSafeInteger(v) && v > 0`
//!   checks become `0 < v <= Number.MAX_SAFE_INTEGER`.
//! - A timestamp of the measurement is `Maybe<u64>`: absent means the worst case
//!   (`Number.MAX_SAFE_INTEGER`), `null` leaves the key out.
//! - Throwing functions return `Result<_, WebRemoteControlRpcTransportEncodingError>`;
//!   `Object.freeze` is ownership.
//! - The assembler's clock is a boxed closure (default `Date.now`), and `accept` / `expire`
//!   take `now: Option<i64>`.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;
use zc_regex::JsRegex;
use zc_schema::{IssueSpec, PathSegment, Schema, literal, number, object, string, union};

use crate::zcode_protocol_v4::core::PROTOCOL_V4_LIMITS;
use crate::zcode_protocol_v4::wire_binary::{
    crc32_wire_bytes, decode_wire_base64, encode_wire_bytes_base64,
};
use crate::zcode_task_types_core::{literal_tag, tagged_union};

/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// The limits of the raw RPC transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebRemoteControlRpcTransportLimits {
    /// The largest physical frame (the relay envelope JSON in UTF-8 bytes).
    pub max_physical_frame_bytes: u64,
    /// The largest message.
    pub max_message_bytes: u64,
    /// The most fragments of one message.
    pub max_fragments: u64,
    /// How long an assembly may stay incomplete.
    pub assembly_timeout_ms: u64,
    /// The longest transport id.
    pub transport_id_max_chars: u64,
}

/// `WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS`.
pub const WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS: WebRemoteControlRpcTransportLimits =
    WebRemoteControlRpcTransportLimits {
        max_physical_frame_bytes: PROTOCOL_V4_LIMITS.max_frame_bytes,
        max_message_bytes: 16 * 1024 * 1024,
        max_fragments: 64,
        assembly_timeout_ms: 30_000,
        transport_id_max_chars: PROTOCOL_V4_LIMITS.transport_envelope_id_max_chars,
    };

fn positive_safe_integer_schema() -> Schema {
    number().int().positive().max(MAX_SAFE_INTEGER)
}

fn nonnegative_safe_integer_schema() -> Schema {
    number().int().nonnegative().max(MAX_SAFE_INTEGER)
}

fn regex(source: &str) -> JsRegex {
    JsRegex::new(source, "u").expect("the constant pattern is a valid JavaScript expression")
}

static TRANSPORT_ID: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^[A-Za-z0-9._~-]+$"));
static CRC32_HEX: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^[0-9a-f]{8}$"));

/// `webRemoteControlRpcTransportIdSchema`.
pub fn web_remote_control_rpc_transport_id_schema() -> Schema {
    string()
        .min(1)
        .max(WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.transport_id_max_chars)
        .regex(TRANSPORT_ID.clone())
}

/// `webRemoteControlRpcTransportIdentitySchema`.
pub fn web_remote_control_rpc_transport_identity_schema() -> Schema {
    object([
        (
            "bridgeSessionId",
            web_remote_control_rpc_transport_id_schema(),
        ),
        (
            "bridgeGeneration",
            nonnegative_safe_integer_schema().optional(),
        ),
        (
            "recoveryId",
            web_remote_control_rpc_transport_id_schema().optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`web_remote_control_rpc_transport_identity_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WebRemoteControlRpcTransportIdentity {
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The recovery id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
}

/// `webRemoteControlRpcTransportChecksumSchema`.
pub fn web_remote_control_rpc_transport_checksum_schema() -> Schema {
    object([
        ("algorithm", literal("crc32")),
        ("value", string().regex(CRC32_HEX.clone())),
    ])
    .strict()
}

literal_tag!(
    /// `algorithm: "crc32"`.
    WebRemoteControlRpcTransportChecksumAlgorithm => "crc32"
);

/// The type inferred from [`web_remote_control_rpc_transport_checksum_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WebRemoteControlRpcTransportChecksum {
    /// `"crc32"`.
    pub algorithm: WebRemoteControlRpcTransportChecksumAlgorithm,
    /// Eight lowercase hex digits.
    pub value: String,
}

fn is_canonical_base64(value: &str) -> bool {
    // Later zod refines are not guaranteed to short-circuit after the max issue; gate on the raw
    // string first so no decoded buffer is allocated.
    let length = zc_json::utf16::len(value) as u64;
    if !(4..=WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_physical_frame_bytes).contains(&length) {
        return false;
    }
    decode_wire_base64(value)
        .is_some_and(|decoded| !decoded.is_empty() && encode_wire_bytes_base64(&decoded) == value)
}

/// `webRemoteControlRpcTransportFrameSchema`.
pub fn web_remote_control_rpc_transport_frame_schema() -> Schema {
    object([
        ("zcode_type", literal("rpc-frame")),
        (
            "bridgeSessionId",
            web_remote_control_rpc_transport_id_schema(),
        ),
        (
            "bridgeGeneration",
            nonnegative_safe_integer_schema().optional(),
        ),
        (
            "recoveryId",
            web_remote_control_rpc_transport_id_schema().optional(),
        ),
        ("seq", positive_safe_integer_schema()),
        ("messageSeq", positive_safe_integer_schema()),
        (
            "fragmentIndex",
            number()
                .int()
                .nonnegative()
                .max(WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_fragments - 1),
        ),
        (
            "fragmentCount",
            number()
                .int()
                .positive()
                .max(WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_fragments),
        ),
        (
            "messageBytes",
            number()
                .int()
                .positive()
                .max(WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_message_bytes),
        ),
        (
            "checksum",
            web_remote_control_rpc_transport_checksum_schema(),
        ),
        // The string length gate comes first, before decode / refine, so a malicious overlong
        // base64 does not allocate a decoded buffer first.
        (
            "dataBase64",
            string()
                .min(4)
                .max(WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_physical_frame_bytes)
                .refine(
                    |value| value.as_str().is_some_and(is_canonical_base64),
                    None,
                ),
        ),
    ])
    .strict()
    .super_refine(|value, context| {
        let field = |key: &str| value.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
        if field("fragmentIndex") >= field("fragmentCount") {
            context.add_issue(
                IssueSpec::custom("fragmentIndex must be smaller than fragmentCount")
                    .path(vec![PathSegment::Key("fragmentIndex".to_string())]),
            );
        }
        if field("fragmentCount") > field("messageBytes") {
            context.add_issue(
                IssueSpec::custom("non-empty fragments cannot exceed message bytes")
                    .path(vec![PathSegment::Key("fragmentCount".to_string())]),
            );
        }
    })
}

literal_tag!(
    /// `zcode_type: "rpc-frame"`.
    WebRemoteControlRpcTransportFrameType => "rpc-frame"
);
literal_tag!(
    /// `zcode_type: "rpc-frame-ack"`.
    WebRemoteControlRpcTransportAckType => "rpc-frame-ack"
);

/// The type inferred from [`web_remote_control_rpc_transport_frame_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WebRemoteControlRpcTransportFramePayload {
    /// `"rpc-frame"`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WebRemoteControlRpcTransportFrameType,
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The recovery id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    /// The physical sequence number.
    pub seq: u64,
    /// The message sequence number.
    pub message_seq: u64,
    /// The index of this fragment.
    pub fragment_index: u64,
    /// The number of fragments of the message.
    pub fragment_count: u64,
    /// The size of the whole message.
    pub message_bytes: u64,
    /// The checksum of the whole message.
    pub checksum: WebRemoteControlRpcTransportChecksum,
    /// This fragment in canonical base64.
    pub data_base64: String,
}

/// `webRemoteControlRpcTransportAckSchema`.
pub fn web_remote_control_rpc_transport_ack_schema() -> Schema {
    object([
        ("zcode_type", literal("rpc-frame-ack")),
        (
            "bridgeSessionId",
            web_remote_control_rpc_transport_id_schema(),
        ),
        (
            "bridgeGeneration",
            nonnegative_safe_integer_schema().optional(),
        ),
        (
            "recoveryId",
            web_remote_control_rpc_transport_id_schema().optional(),
        ),
        ("ackMessageSeq", positive_safe_integer_schema()),
    ])
    .strict()
}

/// The type inferred from [`web_remote_control_rpc_transport_ack_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WebRemoteControlRpcTransportAckPayload {
    /// `"rpc-frame-ack"`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WebRemoteControlRpcTransportAckType,
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The recovery id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    /// The last completed message.
    pub ack_message_seq: u64,
}

/// `webRemoteControlRpcTransportPayloadSchema`.
pub fn web_remote_control_rpc_transport_payload_schema() -> Schema {
    union(vec![
        web_remote_control_rpc_transport_frame_schema(),
        web_remote_control_rpc_transport_ack_schema(),
    ])
}

tagged_union! {
    /// The type inferred from [`web_remote_control_rpc_transport_payload_schema`].
    pub enum WebRemoteControlRpcTransportPayload ("zcode_type") {
        /// A frame.
        Frame(WebRemoteControlRpcTransportFramePayload) = "rpc-frame",
        /// An acknowledgement.
        Ack(WebRemoteControlRpcTransportAckPayload) = "rpc-frame-ack",
    }
}

/// `webRemoteControlRpcRelayEnvelopeSchema`.
pub fn web_remote_control_rpc_relay_envelope_schema() -> Schema {
    object([
        ("type", literal("data")),
        ("payload", web_remote_control_rpc_transport_payload_schema()),
        ("client_ts", nonnegative_safe_integer_schema().optional()),
        ("server_ts", nonnegative_safe_integer_schema().optional()),
    ])
    .strict()
}

literal_tag!(
    /// `type: "data"`.
    WebRemoteControlRpcRelayEnvelopeType => "data"
);

/// The type inferred from [`web_remote_control_rpc_relay_envelope_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebRemoteControlRpcRelayEnvelope {
    /// `"data"`.
    #[serde(rename = "type")]
    pub type_: WebRemoteControlRpcRelayEnvelopeType,
    /// The transport payload.
    pub payload: WebRemoteControlRpcTransportPayload,
    /// The client time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ts: Option<u64>,
    /// The server time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<u64>,
}

/// A transport fault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlRpcTransportFault {
    /// The reason code.
    pub reason_code: String,
    /// Whether the transport is dead after it.
    pub terminal: bool,
    /// The physical sequence of the offending frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    /// The message sequence of the offending frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_seq: Option<u64>,
    /// The expected physical sequence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_seq: Option<u64>,
    /// The expected message sequence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_message_seq: Option<u64>,
}

impl WebRemoteControlRpcTransportFault {
    fn terminal(reason_code: &str) -> Self {
        WebRemoteControlRpcTransportFault {
            reason_code: reason_code.to_string(),
            terminal: true,
            seq: None,
            message_seq: None,
            expected_seq: None,
            expected_message_seq: None,
        }
    }
}

/// The result of [`parse_web_remote_control_rpc_relay_envelope_json`].
#[derive(Debug, Clone, PartialEq)]
pub enum ParseWebRemoteControlRpcRelayEnvelopeResult {
    /// `kind: "accepted"`.
    Accepted {
        /// The UTF-8 size of the raw JSON.
        bytes: u64,
        /// The envelope.
        envelope: WebRemoteControlRpcRelayEnvelope,
    },
    /// `kind: "fault"`.
    Fault {
        /// The fault.
        fault: WebRemoteControlRpcTransportFault,
    },
}

/// The timestamps a measured envelope carries: absent is the worst case
/// (`Number.MAX_SAFE_INTEGER`), `null` leaves the key out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WebRemoteControlRpcRelayEnvelopeTimestamps {
    /// The client timestamp.
    pub client_timestamp: Maybe<u64>,
    /// The server timestamp.
    pub server_timestamp: Maybe<u64>,
}

fn timestamp(value: Maybe<u64>) -> Option<u64> {
    match value {
        Maybe::Absent => Some(MAX_SAFE_INTEGER),
        Maybe::Null => None,
        Maybe::Value(value) => Some(value),
    }
}

fn relay_envelope_for(
    payload: WebRemoteControlRpcTransportPayload,
    timestamps: WebRemoteControlRpcRelayEnvelopeTimestamps,
) -> WebRemoteControlRpcRelayEnvelope {
    WebRemoteControlRpcRelayEnvelope {
        type_: WebRemoteControlRpcRelayEnvelopeType::Value,
        payload,
        client_ts: timestamp(timestamps.client_timestamp),
        server_ts: timestamp(timestamps.server_timestamp),
    }
}

/// The exact UTF-8 byte count of the final relay JSON (by default with both worst-case client
/// and server timestamps).
pub fn measure_web_remote_control_rpc_relay_envelope_bytes(
    payload: &WebRemoteControlRpcTransportPayload,
    timestamps: Option<WebRemoteControlRpcRelayEnvelopeTimestamps>,
) -> u64 {
    let envelope = relay_envelope_for(payload.clone(), timestamps.unwrap_or_default());
    zc_json::stringify::stringify(&envelope).map_or(u64::MAX, |text| text.len() as u64)
}

fn is_positive_safe(value: u64) -> bool {
    value > 0 && value <= MAX_SAFE_INTEGER
}

fn bounded_positive(
    value: Option<u64>,
    maximum: u64,
    reason_code: &str,
) -> Result<u64, WebRemoteControlRpcTransportEncodingError> {
    let resolved = value.unwrap_or(maximum);
    if !is_positive_safe(resolved) {
        return Err(WebRemoteControlRpcTransportEncodingError::new(reason_code));
    }
    Ok(resolved.min(maximum))
}

/// `parseWebRemoteControlRpcTransportPayload`: `None` when the value is no valid payload.
pub fn parse_web_remote_control_rpc_transport_payload(
    value: &Value,
) -> Option<WebRemoteControlRpcTransportPayload> {
    let parsed = web_remote_control_rpc_transport_payload_schema().safe_parse(value);
    if !parsed.success {
        return None;
    }
    zc_schema::typed::from_value(parsed.data?).ok()
}

/// The options of [`parse_web_remote_control_rpc_relay_envelope_json`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ParseWebRemoteControlRpcRelayEnvelopeJsonOptions {
    /// The physical frame limit (default and maximum
    /// [`WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS`]).
    pub max_physical_frame_bytes: Option<u64>,
}

/// Called before `JSON.parse` when D3 is wired; this slice only provides the standalone
/// primitive.
pub fn parse_web_remote_control_rpc_relay_envelope_json(
    raw_json: &str,
    options: Option<ParseWebRemoteControlRpcRelayEnvelopeJsonOptions>,
) -> ParseWebRemoteControlRpcRelayEnvelopeResult {
    let options = options.unwrap_or_default();
    let max_physical_frame_bytes = match bounded_positive(
        options.max_physical_frame_bytes,
        WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_physical_frame_bytes,
        "remote.rpcFrame.invalidPhysicalLimit",
    ) {
        Ok(limit) => limit,
        Err(error) => {
            return ParseWebRemoteControlRpcRelayEnvelopeResult::Fault {
                fault: WebRemoteControlRpcTransportFault::terminal(&error.reason_code),
            };
        }
    };
    let bytes = raw_json.len() as u64;
    if bytes > max_physical_frame_bytes {
        return ParseWebRemoteControlRpcRelayEnvelopeResult::Fault {
            fault: WebRemoteControlRpcTransportFault::terminal("remote.rpcFrame.envelopeTooLarge"),
        };
    }
    let Ok(parsed) = serde_json::from_str::<Value>(raw_json) else {
        return ParseWebRemoteControlRpcRelayEnvelopeResult::Fault {
            fault: WebRemoteControlRpcTransportFault::terminal("remote.rpcFrame.invalidJson"),
        };
    };
    let envelope = web_remote_control_rpc_relay_envelope_schema().safe_parse(&parsed);
    let typed = envelope
        .data
        .filter(|_| envelope.success)
        .and_then(|data| zc_schema::typed::from_value(data).ok());
    match typed {
        Some(envelope) => ParseWebRemoteControlRpcRelayEnvelopeResult::Accepted { bytes, envelope },
        None => ParseWebRemoteControlRpcRelayEnvelopeResult::Fault {
            fault: WebRemoteControlRpcTransportFault::terminal("remote.rpcFrame.invalidEnvelope"),
        },
    }
}

/// An encoding or configuration error, identified by its reason code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebRemoteControlRpcTransportEncodingError {
    /// The reason code (also the message).
    pub reason_code: String,
}

impl WebRemoteControlRpcTransportEncodingError {
    /// The error name.
    pub const NAME: &'static str = "WebRemoteControlRpcTransportEncodingError";

    /// An error with a reason code.
    pub fn new(reason_code: impl Into<String>) -> Self {
        WebRemoteControlRpcTransportEncodingError {
            reason_code: reason_code.into(),
        }
    }
}

impl std::fmt::Display for WebRemoteControlRpcTransportEncodingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason_code)
    }
}

impl std::error::Error for WebRemoteControlRpcTransportEncodingError {}

/// The options of [`encode_web_remote_control_rpc_transport_message`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodeWebRemoteControlRpcTransportMessageOptions {
    /// The transport identity.
    pub identity: WebRemoteControlRpcTransportIdentity,
    /// The physical sequence of the first fragment.
    pub first_physical_seq: u64,
    /// The message sequence.
    pub message_seq: u64,
    /// The physical frame limit.
    pub max_physical_frame_bytes: Option<u64>,
    /// The message limit.
    pub max_message_bytes: Option<u64>,
    /// The fragment limit.
    pub max_fragments: Option<u64>,
}

fn identity_from(
    value: &WebRemoteControlRpcTransportIdentity,
) -> Result<WebRemoteControlRpcTransportIdentity, WebRemoteControlRpcTransportEncodingError> {
    let invalid =
        || WebRemoteControlRpcTransportEncodingError::new("remote.rpcFrame.invalidIdentity");
    let raw = serde_json::to_value(value).map_err(|_| invalid())?;
    let parsed = web_remote_control_rpc_transport_identity_schema().safe_parse(&raw);
    if !parsed.success {
        return Err(invalid());
    }
    zc_schema::typed::from_value(parsed.data.ok_or_else(invalid)?).map_err(|_| invalid())
}

fn assert_positive_safe(
    value: u64,
    reason_code: &str,
) -> Result<(), WebRemoteControlRpcTransportEncodingError> {
    if is_positive_safe(value) {
        Ok(())
    } else {
        Err(WebRemoteControlRpcTransportEncodingError::new(reason_code))
    }
}

fn base64_length(decoded_bytes: u64) -> u64 {
    4 * decoded_bytes.div_ceil(3)
}

struct FrameShell<'a> {
    identity: &'a WebRemoteControlRpcTransportIdentity,
    seq: u64,
    message_seq: u64,
    fragment_index: u64,
    fragment_count: u64,
    message_bytes: u64,
    checksum: &'a WebRemoteControlRpcTransportChecksum,
    data_base64: String,
}

fn frame_shell(params: FrameShell<'_>) -> WebRemoteControlRpcTransportFramePayload {
    WebRemoteControlRpcTransportFramePayload {
        zcode_type: WebRemoteControlRpcTransportFrameType::Value,
        bridge_session_id: params.identity.bridge_session_id.clone(),
        bridge_generation: params.identity.bridge_generation,
        recovery_id: params.identity.recovery_id.clone(),
        seq: params.seq,
        message_seq: params.message_seq,
        fragment_index: params.fragment_index,
        fragment_count: params.fragment_count,
        message_bytes: params.message_bytes,
        checksum: params.checksum.clone(),
        data_base64: params.data_base64,
    }
}

struct DecodedBudget<'a> {
    identity: &'a WebRemoteControlRpcTransportIdentity,
    end_seq: u64,
    message_seq: u64,
    fragment_count: u64,
    message_bytes: u64,
    checksum: &'a WebRemoteControlRpcTransportChecksum,
    max_physical_frame_bytes: u64,
}

fn find_decoded_budget(params: DecodedBudget<'_>) -> u64 {
    let empty = frame_shell(FrameShell {
        identity: params.identity,
        seq: params.end_seq,
        message_seq: params.message_seq,
        fragment_index: params.fragment_count - 1,
        fragment_count: params.fragment_count,
        message_bytes: params.message_bytes,
        checksum: params.checksum,
        // Only used to measure the fixed envelope exactly; the real payload must still be
        // non-empty canonical base64.
        data_base64: String::new(),
    });
    let fixed_bytes = measure_web_remote_control_rpc_relay_envelope_bytes(
        &WebRemoteControlRpcTransportPayload::Frame(empty),
        None,
    );
    let mut low = 0;
    let mut high = params.message_bytes;
    while low < high {
        let middle = (low + high).div_ceil(2);
        if fixed_bytes.saturating_add(base64_length(middle)) <= params.max_physical_frame_bytes {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

/// Raw channel bytes to an immutable, bounded batch of physical payloads.
pub fn encode_web_remote_control_rpc_transport_message(
    bytes: &[u8],
    options: &EncodeWebRemoteControlRpcTransportMessageOptions,
) -> Result<Vec<WebRemoteControlRpcTransportFramePayload>, WebRemoteControlRpcTransportEncodingError>
{
    let identity = identity_from(&options.identity)?;
    assert_positive_safe(
        options.first_physical_seq,
        "remote.rpcFrame.invalidPhysicalSeq",
    )?;
    assert_positive_safe(options.message_seq, "remote.rpcFrame.invalidMessageSeq")?;
    let max_physical_frame_bytes = bounded_positive(
        options.max_physical_frame_bytes,
        WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_physical_frame_bytes,
        "remote.rpcFrame.invalidPhysicalLimit",
    )?;
    let max_message_bytes = bounded_positive(
        options.max_message_bytes,
        WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_message_bytes,
        "remote.rpcFrame.invalidMessageLimit",
    )?;
    let max_fragments = bounded_positive(
        options.max_fragments,
        WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_fragments,
        "remote.rpcFrame.invalidFragmentLimit",
    )?;
    let message_bytes = bytes.len() as u64;
    if message_bytes == 0 {
        return Err(WebRemoteControlRpcTransportEncodingError::new(
            "remote.rpcFrame.emptyMessage",
        ));
    }
    if message_bytes > max_message_bytes {
        return Err(WebRemoteControlRpcTransportEncodingError::new(
            "remote.rpcFrame.messageTooLarge",
        ));
    }
    let checksum = WebRemoteControlRpcTransportChecksum {
        algorithm: WebRemoteControlRpcTransportChecksumAlgorithm::Value,
        value: crc32_wire_bytes(bytes),
    };

    let mut fragment_count = 1;
    let mut decoded_budget;
    loop {
        let end_seq = options.first_physical_seq + fragment_count - 1;
        if end_seq > MAX_SAFE_INTEGER {
            return Err(WebRemoteControlRpcTransportEncodingError::new(
                "remote.rpcFrame.sequenceOverflow",
            ));
        }
        decoded_budget = find_decoded_budget(DecodedBudget {
            identity: &identity,
            end_seq,
            message_seq: options.message_seq,
            fragment_count,
            message_bytes,
            checksum: &checksum,
            max_physical_frame_bytes,
        });
        if decoded_budget < 1 {
            return Err(WebRemoteControlRpcTransportEncodingError::new(
                "remote.rpcFrame.envelopeTooLarge",
            ));
        }
        let required = message_bytes.div_ceil(decoded_budget);
        if required > max_fragments {
            return Err(WebRemoteControlRpcTransportEncodingError::new(
                "remote.rpcFrame.fragmentLimitExceeded",
            ));
        }
        if required <= fragment_count {
            break;
        }
        fragment_count = required;
    }

    let mut frames = Vec::new();
    for fragment_index in 0..fragment_count {
        let start = (fragment_index * decoded_budget) as usize;
        let end = bytes.len().min(start + decoded_budget as usize);
        let payload = frame_shell(FrameShell {
            identity: &identity,
            seq: options.first_physical_seq + fragment_index,
            message_seq: options.message_seq,
            fragment_index,
            fragment_count,
            message_bytes,
            checksum: &checksum,
            data_base64: encode_wire_bytes_base64(&bytes[start..end]),
        });
        let wrapped = WebRemoteControlRpcTransportPayload::Frame(payload);
        let valid = serde_json::to_value(&wrapped).is_ok_and(|raw| {
            web_remote_control_rpc_transport_frame_schema()
                .safe_parse(&raw)
                .success
        });
        if measure_web_remote_control_rpc_relay_envelope_bytes(&wrapped, None)
            > max_physical_frame_bytes
            || !valid
        {
            return Err(WebRemoteControlRpcTransportEncodingError::new(
                "remote.rpcFrame.internalEnvelopeError",
            ));
        }
        if let WebRemoteControlRpcTransportPayload::Frame(payload) = wrapped {
            frames.push(payload);
        }
    }
    Ok(frames)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SettledFrameFingerprint {
    message_seq: u64,
    value: String,
}

#[derive(Debug, Clone)]
struct ActiveAssembly {
    message_seq: u64,
    fragment_count: u64,
    message_bytes: u64,
    checksum: WebRemoteControlRpcTransportChecksum,
    first_seen_at: i64,
    staged_bytes: u64,
    fragments: Vec<Vec<u8>>,
    frame_fingerprints_by_seq: HashMap<u64, SettledFrameFingerprint>,
}

/// What [`WebRemoteControlRpcTransportAssembler::accept`] concluded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebRemoteControlRpcTransportAssemblyEvent {
    /// `kind: "incomplete"`.
    Incomplete {
        /// The message being assembled.
        message_seq: u64,
        /// How many fragments arrived.
        received_fragments: u64,
    },
    /// `kind: "duplicate"`.
    Duplicate {
        /// The last completed message to acknowledge again, if any.
        ack_message_seq: Option<u64>,
    },
    /// `kind: "complete"`.
    Complete {
        /// The completed message.
        message_seq: u64,
        /// Its bytes.
        bytes: Vec<u8>,
    },
    /// `kind: "fault"`.
    Fault {
        /// The fault.
        fault: WebRemoteControlRpcTransportFault,
    },
}

/// The options of [`WebRemoteControlRpcTransportAssembler::new`].
pub struct WebRemoteControlRpcTransportAssemblerOptions {
    /// The expected identity.
    pub identity: WebRemoteControlRpcTransportIdentity,
    /// The first expected physical sequence (default 1).
    pub initial_physical_seq: Option<u64>,
    /// The first expected message sequence (default 1).
    pub initial_message_seq: Option<u64>,
    /// The physical frame limit.
    pub max_physical_frame_bytes: Option<u64>,
    /// The message limit.
    pub max_message_bytes: Option<u64>,
    /// The fragment limit.
    pub max_fragments: Option<u64>,
    /// The assembly timeout.
    pub timeout_ms: Option<u64>,
    /// The clock (default `Date.now`).
    pub now: Option<Box<dyn Fn() -> i64 + Send + Sync>>,
}

fn same_identity(
    expected: &WebRemoteControlRpcTransportIdentity,
    frame_value: &WebRemoteControlRpcTransportFramePayload,
) -> bool {
    frame_value.bridge_session_id == expected.bridge_session_id
        && frame_value.bridge_generation == expected.bridge_generation
        && frame_value.recovery_id == expected.recovery_id
}

/// JavaScript `!==` between a raw JSON property and an expected value (`None` is undefined).
fn raw_differs(raw: Option<&Value>, expected: Option<Value>) -> bool {
    match (raw, expected) {
        (None, None) => false,
        (Some(Value::Number(left)), Some(Value::Number(right))) => left.as_f64() != right.as_f64(),
        (Some(left), Some(right)) => *left != right,
        _ => true,
    }
}

fn has_raw_identity_mismatch(
    expected: &WebRemoteControlRpcTransportIdentity,
    candidate: &Value,
) -> bool {
    let Value::Object(value) = candidate else {
        return false;
    };
    let identity_keys = ["bridgeSessionId", "bridgeGeneration", "recoveryId"];
    if !identity_keys.iter().any(|key| value.contains_key(*key)) {
        return false;
    }
    raw_differs(
        value.get("bridgeSessionId"),
        Some(Value::String(expected.bridge_session_id.clone())),
    ) || raw_differs(
        value.get("bridgeGeneration"),
        expected.bridge_generation.map(Value::from),
    ) || raw_differs(
        value.get("recoveryId"),
        expected.recovery_id.clone().map(Value::String),
    )
}

fn frame_fingerprint(
    frame_value: &WebRemoteControlRpcTransportFramePayload,
    decoded: &[u8],
) -> SettledFrameFingerprint {
    SettledFrameFingerprint {
        message_seq: frame_value.message_seq,
        // The tombstone after completion keeps only bounded metadata plus a digest of the
        // fragment, not the whole base64.
        value: zc_json::stringify::to_string(&serde_json::json!([
            frame_value.bridge_session_id,
            frame_value.bridge_generation,
            frame_value.recovery_id,
            frame_value.seq,
            frame_value.message_seq,
            frame_value.fragment_index,
            frame_value.fragment_count,
            frame_value.message_bytes,
            "crc32",
            frame_value.checksum.value,
            decoded.len(),
            crc32_wire_bytes(decoded),
        ])),
    }
}

fn date_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// One instance per direction; after any terminal fault 04D-2 maps it to a degraded bridge.
pub struct WebRemoteControlRpcTransportAssembler {
    identity: WebRemoteControlRpcTransportIdentity,
    max_physical_frame_bytes: u64,
    max_message_bytes: u64,
    max_fragments: u64,
    timeout_ms: u64,
    now: Box<dyn Fn() -> i64 + Send + Sync>,
    expected_physical_seq: u64,
    expected_message_seq: u64,
    last_completed_message_seq: u64,
    physical_sequence_exhausted: bool,
    message_sequence_exhausted: bool,
    settled_frame_fingerprints_by_seq: HashMap<u64, SettledFrameFingerprint>,
    active: Option<ActiveAssembly>,
    terminal_reason: Option<String>,
}

impl std::fmt::Debug for WebRemoteControlRpcTransportAssembler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebRemoteControlRpcTransportAssembler")
            .field("identity", &self.identity)
            .field("expected_physical_seq", &self.expected_physical_seq)
            .field("expected_message_seq", &self.expected_message_seq)
            .field("terminal_reason", &self.terminal_reason)
            .finish_non_exhaustive()
    }
}

impl WebRemoteControlRpcTransportAssembler {
    /// A receiver for one direction of one bridge identity.
    pub fn new(
        options: WebRemoteControlRpcTransportAssemblerOptions,
    ) -> Result<Self, WebRemoteControlRpcTransportEncodingError> {
        let identity = identity_from(&options.identity)?;
        let expected_physical_seq = options.initial_physical_seq.unwrap_or(1);
        let expected_message_seq = options.initial_message_seq.unwrap_or(1);
        assert_positive_safe(expected_physical_seq, "remote.rpcFrame.invalidPhysicalSeq")?;
        assert_positive_safe(expected_message_seq, "remote.rpcFrame.invalidMessageSeq")?;
        Ok(WebRemoteControlRpcTransportAssembler {
            identity,
            max_physical_frame_bytes: bounded_positive(
                options.max_physical_frame_bytes,
                WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_physical_frame_bytes,
                "remote.rpcFrame.invalidPhysicalLimit",
            )?,
            max_message_bytes: bounded_positive(
                options.max_message_bytes,
                WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_message_bytes,
                "remote.rpcFrame.invalidMessageLimit",
            )?,
            max_fragments: bounded_positive(
                options.max_fragments,
                WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.max_fragments,
                "remote.rpcFrame.invalidFragmentLimit",
            )?,
            timeout_ms: bounded_positive(
                options.timeout_ms,
                WEB_REMOTE_CONTROL_RPC_TRANSPORT_LIMITS.assembly_timeout_ms,
                "remote.rpcFrame.invalidTimeout",
            )?,
            now: options.now.unwrap_or_else(|| Box::new(date_now)),
            expected_physical_seq,
            expected_message_seq,
            last_completed_message_seq: expected_message_seq - 1,
            physical_sequence_exhausted: false,
            message_sequence_exhausted: false,
            settled_frame_fingerprints_by_seq: HashMap::new(),
            active: None,
            terminal_reason: None,
        })
    }

    /// When the active assembly times out, if there is one.
    pub fn next_expiry_at(&self) -> Option<i64> {
        self.active
            .as_ref()
            .map(|active| active.first_seen_at + self.timeout_ms as i64)
    }

    fn fault(
        &mut self,
        reason_code: &str,
        terminal: bool,
        seq: Option<u64>,
        message_seq: Option<u64>,
    ) -> WebRemoteControlRpcTransportAssemblyEvent {
        if terminal {
            self.terminal_reason = Some(reason_code.to_string());
            self.active = None;
        }
        WebRemoteControlRpcTransportAssemblyEvent::Fault {
            fault: WebRemoteControlRpcTransportFault {
                reason_code: reason_code.to_string(),
                terminal,
                seq,
                message_seq,
                expected_seq: Some(self.expected_physical_seq),
                expected_message_seq: Some(self.expected_message_seq),
            },
        }
    }

    fn frame_fault(
        &mut self,
        reason_code: &str,
        frame_value: &WebRemoteControlRpcTransportFramePayload,
    ) -> WebRemoteControlRpcTransportAssemblyEvent {
        self.fault(
            reason_code,
            true,
            Some(frame_value.seq),
            Some(frame_value.message_seq),
        )
    }

    fn duplicate(&self) -> WebRemoteControlRpcTransportAssemblyEvent {
        WebRemoteControlRpcTransportAssemblyEvent::Duplicate {
            ack_message_seq: (self.last_completed_message_seq > 0)
                .then_some(self.last_completed_message_seq),
        }
    }

    /// Times out the active assembly when it is older than the timeout.
    pub fn expire(
        &mut self,
        now: Option<i64>,
    ) -> Option<WebRemoteControlRpcTransportAssemblyEvent> {
        let now = now.unwrap_or_else(|| (self.now)());
        let active = self.active.as_ref()?;
        if now - active.first_seen_at < self.timeout_ms as i64 {
            return None;
        }
        let message_seq = active.message_seq;
        Some(self.fault(
            "remote.rpcFrame.assemblyTimeout",
            true,
            None,
            Some(message_seq),
        ))
    }

    /// Accepts one raw candidate frame.
    pub fn accept(
        &mut self,
        candidate: &Value,
        now: Option<i64>,
    ) -> WebRemoteControlRpcTransportAssemblyEvent {
        let now = now.unwrap_or_else(|| (self.now)());
        // A foreign identity must be rejected before this connection's timeout, schema and
        // base64 work, or a bad foreign fragment would clear the owning assembly.
        if has_raw_identity_mismatch(&self.identity, candidate) {
            return self.fault("remote.rpcFrame.identityMismatch", false, None, None);
        }
        if let Some(reason) = self.terminal_reason.clone() {
            return self.fault(&reason, true, None, None);
        }
        if let Some(expired) = self.expire(Some(now)) {
            return expired;
        }

        if let Some(Value::String(raw_base64)) = candidate.get("dataBase64")
            && (zc_json::utf16::len(raw_base64) as u64 > self.max_physical_frame_bytes
                || !is_canonical_base64(raw_base64))
        {
            return self.fault("remote.rpcFrame.invalidBase64", true, None, None);
        }
        let parsed = web_remote_control_rpc_transport_frame_schema().safe_parse(candidate);
        let frame_value: Option<WebRemoteControlRpcTransportFramePayload> = parsed
            .data
            .filter(|_| parsed.success)
            .and_then(|data| zc_schema::typed::from_value(data).ok());
        let Some(frame_value) = frame_value else {
            return self.fault("remote.rpcFrame.invalidMetadata", true, None, None);
        };
        if !same_identity(&self.identity, &frame_value) {
            return self.fault(
                "remote.rpcFrame.identityMismatch",
                false,
                Some(frame_value.seq),
                Some(frame_value.message_seq),
            );
        }
        if frame_value.message_bytes > self.max_message_bytes {
            return self.frame_fault("remote.rpcFrame.messageTooLarge", &frame_value);
        }
        if frame_value.fragment_count > self.max_fragments {
            return self.frame_fault("remote.rpcFrame.fragmentLimitExceeded", &frame_value);
        }
        let wrapped = WebRemoteControlRpcTransportPayload::Frame(frame_value.clone());
        if measure_web_remote_control_rpc_relay_envelope_bytes(&wrapped, None)
            > self.max_physical_frame_bytes
        {
            return self.frame_fault("remote.rpcFrame.envelopeTooLarge", &frame_value);
        }

        let Some(decoded) =
            decode_wire_base64(&frame_value.data_base64).filter(|decoded| !decoded.is_empty())
        else {
            return self.frame_fault("remote.rpcFrame.invalidBase64", &frame_value);
        };
        let fingerprint = frame_fingerprint(&frame_value, &decoded);

        let active_fingerprint = self
            .active
            .as_ref()
            .and_then(|active| active.frame_fingerprints_by_seq.get(&frame_value.seq))
            .cloned();
        if let Some(active_fingerprint) = active_fingerprint {
            if active_fingerprint.value != fingerprint.value {
                return self.frame_fault("remote.rpcFrame.conflictingDuplicate", &frame_value);
            }
            return self.duplicate();
        }
        let settled_fingerprint = self
            .settled_frame_fingerprints_by_seq
            .get(&frame_value.seq)
            .cloned();
        if let Some(settled_fingerprint) = settled_fingerprint {
            if settled_fingerprint.value == fingerprint.value {
                return self.duplicate();
            }
            if self.physical_sequence_exhausted
                && frame_value.message_seq != settled_fingerprint.message_seq
            {
                return self.frame_fault("remote.rpcFrame.physicalSequenceExhausted", &frame_value);
            }
            return self.frame_fault("remote.rpcFrame.conflictingDuplicate", &frame_value);
        }

        if frame_value.seq < self.expected_physical_seq {
            return self.duplicate();
        }
        if self.physical_sequence_exhausted {
            return self.frame_fault("remote.rpcFrame.physicalSequenceExhausted", &frame_value);
        }
        if self.message_sequence_exhausted && self.active.is_none() {
            return self.frame_fault("remote.rpcFrame.messageSequenceExhausted", &frame_value);
        }
        if frame_value.seq > self.expected_physical_seq {
            return self.frame_fault("remote.rpcFrame.physicalGap", &frame_value);
        }
        if frame_value.message_seq != self.expected_message_seq {
            return self.frame_fault("remote.rpcFrame.messageGap", &frame_value);
        }

        if frame_value.seq == MAX_SAFE_INTEGER
            && frame_value.fragment_index + 1 < frame_value.fragment_count
        {
            return self.frame_fault("remote.rpcFrame.physicalSequenceExhausted", &frame_value);
        }

        let expected_fragment_index = self
            .active
            .as_ref()
            .map_or(0, |active| active.fragments.len() as u64);
        if frame_value.fragment_index != expected_fragment_index {
            return self.frame_fault("remote.rpcFrame.fragmentGap", &frame_value);
        }
        if let Some(active) = &self.active {
            if frame_value.fragment_count != active.fragment_count
                || frame_value.message_bytes != active.message_bytes
            {
                return self.frame_fault("remote.rpcFrame.metadataMismatch", &frame_value);
            }
            if frame_value.checksum.value != active.checksum.value {
                return self.frame_fault("remote.rpcFrame.checksumMismatch", &frame_value);
            }
        }
        let active = self.active.get_or_insert_with(|| ActiveAssembly {
            message_seq: frame_value.message_seq,
            fragment_count: frame_value.fragment_count,
            message_bytes: frame_value.message_bytes,
            checksum: frame_value.checksum.clone(),
            first_seen_at: now,
            staged_bytes: 0,
            fragments: Vec::new(),
            frame_fingerprints_by_seq: HashMap::new(),
        });
        if active.staged_bytes + decoded.len() as u64 > active.message_bytes {
            return self.frame_fault("remote.rpcFrame.lengthMismatch", &frame_value);
        }
        active.staged_bytes += decoded.len() as u64;
        active.fragments.push(decoded);
        active
            .frame_fingerprints_by_seq
            .insert(frame_value.seq, fingerprint);
        let received_fragments = active.fragments.len() as u64;
        let complete = received_fragments >= active.fragment_count;
        let length_matches = active.staged_bytes == active.message_bytes;
        if frame_value.seq == MAX_SAFE_INTEGER {
            // This message may close at the largest seq, but any later message needs a new
            // bridge generation.
            self.physical_sequence_exhausted = true;
        } else {
            self.expected_physical_seq += 1;
        }

        if !complete {
            return WebRemoteControlRpcTransportAssemblyEvent::Incomplete {
                message_seq: frame_value.message_seq,
                received_fragments,
            };
        }
        if !length_matches {
            return self.frame_fault("remote.rpcFrame.lengthMismatch", &frame_value);
        }
        let Some(completed_assembly) = self.active.take() else {
            return self.frame_fault("remote.rpcFrame.lengthMismatch", &frame_value);
        };
        let completed_bytes: Vec<u8> = completed_assembly.fragments.concat();
        if crc32_wire_bytes(&completed_bytes) != completed_assembly.checksum.value {
            return self.frame_fault("remote.rpcFrame.checksumMismatch", &frame_value);
        }
        let message_seq = completed_assembly.message_seq;
        self.settled_frame_fingerprints_by_seq = completed_assembly.frame_fingerprints_by_seq;
        self.last_completed_message_seq = message_seq;
        if message_seq == MAX_SAFE_INTEGER {
            self.message_sequence_exhausted = true;
        } else {
            self.expected_message_seq += 1;
        }
        WebRemoteControlRpcTransportAssemblyEvent::Complete {
            message_seq,
            bytes: completed_bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn identity() -> WebRemoteControlRpcTransportIdentity {
        WebRemoteControlRpcTransportIdentity {
            bridge_session_id: "bridge-1".to_string(),
            bridge_generation: Some(2),
            recovery_id: None,
        }
    }

    fn assembler(now: i64) -> WebRemoteControlRpcTransportAssembler {
        WebRemoteControlRpcTransportAssembler::new(WebRemoteControlRpcTransportAssemblerOptions {
            identity: identity(),
            initial_physical_seq: None,
            initial_message_seq: None,
            max_physical_frame_bytes: None,
            max_message_bytes: None,
            max_fragments: None,
            timeout_ms: Some(1000),
            now: Some(Box::new(move || now)),
        })
        .expect("valid options")
    }

    fn encode(bytes: &[u8], first: u64, message: u64, max_frame: Option<u64>) -> Vec<Value> {
        encode_web_remote_control_rpc_transport_message(
            bytes,
            &EncodeWebRemoteControlRpcTransportMessageOptions {
                identity: identity(),
                first_physical_seq: first,
                message_seq: message,
                max_physical_frame_bytes: max_frame,
                max_message_bytes: None,
                max_fragments: None,
            },
        )
        .expect("encodes")
        .into_iter()
        .map(|frame| serde_json::to_value(frame).expect("serializes"))
        .collect()
    }

    #[test]
    fn encodes_and_reassembles_fragments() {
        let message: Vec<u8> = (0..2000u32).map(|index| (index % 251) as u8).collect();
        let frames = encode(&message, 1, 1, Some(800));
        assert!(frames.len() > 1);
        for frame in &frames {
            let typed: WebRemoteControlRpcTransportPayload =
                serde_json::from_value(frame.clone()).expect("payload");
            assert!(measure_web_remote_control_rpc_relay_envelope_bytes(&typed, None) <= 800);
        }
        let mut receiver = assembler(0);
        let last = frames.len() - 1;
        for (index, frame) in frames.iter().enumerate() {
            let event = receiver.accept(frame, None);
            if index < last {
                assert_eq!(
                    event,
                    WebRemoteControlRpcTransportAssemblyEvent::Incomplete {
                        message_seq: 1,
                        received_fragments: index as u64 + 1,
                    }
                );
            } else {
                assert_eq!(
                    event,
                    WebRemoteControlRpcTransportAssemblyEvent::Complete {
                        message_seq: 1,
                        bytes: message.clone(),
                    }
                );
            }
        }
        assert_eq!(
            receiver.accept(&frames[0], None),
            WebRemoteControlRpcTransportAssemblyEvent::Duplicate {
                ack_message_seq: Some(1)
            }
        );
    }

    #[test]
    fn faults() {
        let frames = encode(b"hello", 1, 1, None);
        let mut receiver = assembler(0);
        let mut foreign = frames[0].clone();
        foreign["bridgeSessionId"] = json!("other");
        match receiver.accept(&foreign, None) {
            WebRemoteControlRpcTransportAssemblyEvent::Fault { fault } => {
                assert_eq!(fault.reason_code, "remote.rpcFrame.identityMismatch");
                assert!(!fault.terminal);
            }
            other => panic!("unexpected {other:?}"),
        }
        let gap = encode(b"hello", 2, 1, None);
        match receiver.accept(&gap[0], None) {
            WebRemoteControlRpcTransportAssemblyEvent::Fault { fault } => {
                assert_eq!(fault.reason_code, "remote.rpcFrame.physicalGap");
                assert!(fault.terminal);
                assert_eq!(fault.expected_seq, Some(1));
            }
            other => panic!("unexpected {other:?}"),
        }
        match receiver.accept(&frames[0], None) {
            WebRemoteControlRpcTransportAssemblyEvent::Fault { fault } => {
                assert_eq!(fault.reason_code, "remote.rpcFrame.physicalGap");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn envelope_parsing_and_errors() {
        let frames = encode(b"hi", 1, 1, None);
        let raw = zc_json::stringify::to_string(&json!({"type": "data", "payload": frames[0]}));
        match parse_web_remote_control_rpc_relay_envelope_json(&raw, None) {
            ParseWebRemoteControlRpcRelayEnvelopeResult::Accepted { bytes, envelope } => {
                assert_eq!(bytes, raw.len() as u64);
                assert!(matches!(
                    envelope.payload,
                    WebRemoteControlRpcTransportPayload::Frame(_)
                ));
            }
            other => panic!("unexpected {other:?}"),
        }
        let cases = [
            ("{", "remote.rpcFrame.invalidJson"),
            ("{\"type\":\"data\"}", "remote.rpcFrame.invalidEnvelope"),
        ];
        for (raw, reason) in cases {
            match parse_web_remote_control_rpc_relay_envelope_json(raw, None) {
                ParseWebRemoteControlRpcRelayEnvelopeResult::Fault { fault } => {
                    assert_eq!(fault.reason_code, reason);
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        let error = encode_web_remote_control_rpc_transport_message(
            b"",
            &EncodeWebRemoteControlRpcTransportMessageOptions {
                identity: identity(),
                first_physical_seq: 1,
                message_seq: 1,
                max_physical_frame_bytes: None,
                max_message_bytes: None,
                max_fragments: None,
            },
        )
        .expect_err("empty");
        assert_eq!(error.reason_code, "remote.rpcFrame.emptyMessage");
        assert!(
            !web_remote_control_rpc_transport_frame_schema()
                .safe_parse(
                    &json!({"zcode_type": "rpc-frame", "bridgeSessionId": "b", "seq": 1,
                    "messageSeq": 1, "fragmentIndex": 1, "fragmentCount": 1, "messageBytes": 1,
                    "checksum": {"algorithm": "crc32", "value": "00000000"},
                    "dataBase64": "AA=="})
                )
                .success
        );
    }

    #[test]
    fn timeout_expires_the_active_assembly() {
        let message: Vec<u8> = vec![7; 2000];
        let frames = encode(&message, 1, 1, Some(800));
        let mut receiver = assembler(0);
        assert!(matches!(
            receiver.accept(&frames[0], Some(0)),
            WebRemoteControlRpcTransportAssemblyEvent::Incomplete { .. }
        ));
        assert_eq!(receiver.next_expiry_at(), Some(1000));
        assert!(receiver.expire(Some(999)).is_none());
        match receiver.expire(Some(1000)) {
            Some(WebRemoteControlRpcTransportAssemblyEvent::Fault { fault }) => {
                assert_eq!(fault.reason_code, "remote.rpcFrame.assemblyTimeout");
                assert_eq!(fault.message_seq, Some(1));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
