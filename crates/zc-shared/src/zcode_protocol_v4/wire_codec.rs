//! Port of `packages/shared/src/zcode-protocol-v4/wire-codec.ts`: the V4 physical wire encoder.
//! It meters by the caller's real JSON / RPC envelope; a logical frame above the physical bound
//! is split only at the level of its UTF-8 bytes, without changing seq / apply semantics.
//!
//! Differences from the TypeScript: the limits are `u64` (the TypeScript `hardBound` rejects
//! non-finite and non-positive numbers and floors fractions; here only 0 can be invalid), and
//! JSON is printed by `zc_json::stringify` (the bytes of `JSON.stringify`).

use serde::Serialize;
use serde_json::json;

use super::core::{PROTOCOL_V4_LIMITS, V4_WIRE_PROTOCOL_VERSION};
use super::wire::{
    TopicFrameDeliveryKind, TopicWireChecksum, TopicWireChecksumAlgorithm, TopicWireFrame,
    TopicWireFrameCandidate,
};
use super::wire_binary::{crc32_wire_bytes, encode_wire_bytes_base64};

const CHANNEL_EVENT_RESPONSE_TYPE: u64 = 204;
const SOCKET_PROTOCOL_HEADER_BYTES: u64 = 13;
/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

fn vql_byte_length(value: u64) -> u64 {
    let mut bytes = 1;
    let mut remaining = value >> 7;
    while remaining > 0 {
        bytes += 1;
        remaining >>= 7;
    }
    bytes
}

/// The byte sizes of one topic notification in the three production carriers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopicNotificationEnvelopeBytes {
    /// The NDJSON line of the CLI.
    pub cli_ndjson_bytes: u64,
    /// The channel socket frame.
    pub channel_socket_bytes: u64,
    /// The mobile relay frame.
    pub mobile_relay_bytes: u64,
    /// The largest of the three.
    pub max_bytes: u64,
}

/// Meters a topic notification in the three real production carriers. The mobile relay
/// base64-encodes the channel binary again, so measuring only the CLI's logical JSON is not
/// enough.
pub fn measure_topic_notification_envelope_bytes(
    wire: &TopicWireFrameCandidate,
) -> TopicNotificationEnvelopeBytes {
    let cli_ndjson_bytes = utf8_json_byte_length(&json!({
        "method": "v4/conversation/frame",
        "params": wire,
    })) + 1;

    let wire_json_bytes = utf8_json_byte_length(wire);
    // @zcode/rpc serialization: Array tag + length + [EventFire, id], then Object tag + length +
    // JSON. The id of ChannelClient has no 31-bit wrap; above a signed int, serialize falls back
    // to Object JSON. So the worst header is computed with the 16-byte JSON form of
    // Number.MAX_SAFE_INTEGER.
    let max_event_id_json_bytes = MAX_SAFE_INTEGER.to_string().len() as u64;
    let max_event_id_serialized_bytes =
        1 + vql_byte_length(max_event_id_json_bytes) + max_event_id_json_bytes;
    let channel_header_bytes = 1
        + vql_byte_length(2)
        + 1
        + vql_byte_length(CHANNEL_EVENT_RESPONSE_TYPE)
        + max_event_id_serialized_bytes;
    let channel_payload_bytes =
        channel_header_bytes + 1 + vql_byte_length(wire_json_bytes) + wire_json_bytes;
    // SocketProtocol / PersistentProtocol add a fixed 13-byte frame header around the channel
    // payload.
    let channel_socket_bytes = channel_payload_bytes + SOCKET_PROTOCOL_HEADER_BYTES;
    // The topic encoder keeps the legacy single-fragment outer as a conservative logical budget;
    // production no longer sends that shape, the channel payload is split again independently by
    // the acknowledged raw adapter and metered exactly by the final JSON. The two budgets bound
    // the topic logical frame and the relay physical frame separately and cannot replace each
    // other.
    let data_base64_bytes = 4 * channel_payload_bytes.div_ceil(3);
    let transport_id = "x".repeat(PROTOCOL_V4_LIMITS.transport_envelope_id_max_chars as usize);
    let mobile_relay_fixed_bytes = utf8_json_byte_length(&json!({
        "type": "data",
        "payload": {
            "zcode_type": "rpc-frame",
            "bridgeSessionId": transport_id,
            "bridgeGeneration": MAX_SAFE_INTEGER,
            "recoveryId": transport_id,
            "seq": MAX_SAFE_INTEGER,
            "dataBase64": "",
        },
        "client_ts": MAX_SAFE_INTEGER,
        "server_ts": MAX_SAFE_INTEGER,
    }));
    let mobile_relay_bytes = mobile_relay_fixed_bytes + data_base64_bytes;
    TopicNotificationEnvelopeBytes {
        cli_ndjson_bytes,
        channel_socket_bytes,
        mobile_relay_bytes,
        max_bytes: cli_ndjson_bytes
            .max(channel_socket_bytes)
            .max(mobile_relay_bytes),
    }
}

/// The UTF-8 size of `JSON.stringify(value)`.
pub fn utf8_json_byte_length<T: Serialize + ?Sized>(value: &T) -> u64 {
    zc_json::stringify::stringify(value).map_or(u64::MAX, |text| text.len() as u64)
}

fn encode_json<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, TopicWireFrameEncodingError> {
    zc_json::stringify::stringify(value)
        .map(String::into_bytes)
        .map_err(|_| TopicWireFrameEncodingError::new("proto.frameEncodingFailed"))
}

/// An encoding error identified by its reason code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicWireFrameEncodingError {
    /// The reason code (also the message).
    pub reason_code: String,
}

impl TopicWireFrameEncodingError {
    /// The error name.
    pub const NAME: &'static str = "TopicWireFrameEncodingError";

    /// An error with a reason code.
    pub fn new(reason_code: impl Into<String>) -> Self {
        TopicWireFrameEncodingError {
            reason_code: reason_code.into(),
        }
    }
}

impl std::fmt::Display for TopicWireFrameEncodingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason_code)
    }
}

impl std::error::Error for TopicWireFrameEncodingError {}

fn hard_bound(
    value: Option<u64>,
    maximum: u64,
    name: &str,
) -> Result<u64, TopicWireFrameEncodingError> {
    let resolved = value.unwrap_or(maximum);
    if resolved == 0 {
        return Err(TopicWireFrameEncodingError::new(format!(
            "proto.invalidLimit.{name}"
        )));
    }
    Ok(resolved.min(maximum))
}

/// The options of [`encode_topic_wire_frames`].
pub struct EncodeTopicWireFramesOptions<'a, F> {
    /// What the frame is for.
    pub delivery_kind: TopicFrameDeliveryKind,
    /// The topic.
    pub topic: String,
    /// The subscription.
    pub subscription_id: String,
    /// The logical frame id.
    pub logical_frame_id: String,
    /// The ordinal of the logical frame.
    pub logical_frame_ordinal: u64,
    /// The physical frame limit.
    pub max_physical_frame_bytes: Option<u64>,
    /// The assembly limit.
    pub max_assembly_bytes: Option<u64>,
    /// Meters a physical frame in the caller's real envelope.
    pub measure_physical_frame_bytes: &'a dyn Fn(&TopicWireFrame<F>) -> u64,
}

struct Fragment<'a> {
    fragment_index: u64,
    fragment_count: u64,
    logical_bytes: u64,
    checksum: &'a TopicWireChecksum,
    data_base64: String,
}

fn make_fragment<F>(
    options: &EncodeTopicWireFramesOptions<'_, F>,
    params: Fragment<'_>,
) -> TopicWireFrame<F> {
    TopicWireFrame::Fragment {
        wire_version: V4_WIRE_PROTOCOL_VERSION,
        delivery_kind: options.delivery_kind,
        logical_frame_id: options.logical_frame_id.clone(),
        logical_frame_ordinal: options.logical_frame_ordinal,
        topic: options.topic.clone(),
        subscription_id: options.subscription_id.clone(),
        fragment_index: params.fragment_index,
        fragment_count: params.fragment_count,
        logical_bytes: params.logical_bytes,
        checksum: params.checksum.clone(),
        data_base64: params.data_base64,
    }
}

fn find_fragment_byte_budget<F>(
    options: &EncodeTopicWireFramesOptions<'_, F>,
    logical_bytes: u64,
    checksum: &TopicWireChecksum,
    max_physical_frame_bytes: u64,
) -> u64 {
    let mut low: u64 = 1;
    let mut high = logical_bytes.min(max_physical_frame_bytes);
    let mut best = 0;
    // Measured with the worst index digits; the envelope of a real fragment can only be smaller.
    let worst_count = logical_bytes;
    while low <= high {
        let candidate = (low + high) / 2;
        let data_base64 = "A".repeat((4 * candidate.div_ceil(3)) as usize);
        let wire = make_fragment(
            options,
            Fragment {
                fragment_index: worst_count.saturating_sub(1),
                fragment_count: worst_count,
                logical_bytes,
                checksum,
                data_base64,
            },
        );
        if (options.measure_physical_frame_bytes)(&wire) <= max_physical_frame_bytes {
            best = candidate;
            low = candidate + 1;
        } else {
            high = candidate - 1;
        }
    }
    best
}

/// `encodeTopicWireFrames`: one complete wire frame, or the fragments of the logical frame.
pub fn encode_topic_wire_frames<F: Serialize + Clone>(
    frame: &F,
    options: &EncodeTopicWireFramesOptions<'_, F>,
) -> Result<Vec<TopicWireFrame<F>>, TopicWireFrameEncodingError> {
    let max_physical_frame_bytes = hard_bound(
        options.max_physical_frame_bytes,
        PROTOCOL_V4_LIMITS.max_frame_bytes,
        "maxPhysicalFrameBytes",
    )?;
    let max_assembly_bytes = hard_bound(
        options.max_assembly_bytes,
        PROTOCOL_V4_LIMITS.logical_frame_assembly_max_bytes,
        "maxAssemblyBytes",
    )?;
    let logical = encode_json(frame)?;
    if logical.len() as u64 > max_assembly_bytes {
        return Err(TopicWireFrameEncodingError::new(
            "proto.frameAssemblyTooLarge",
        ));
    }

    let complete = TopicWireFrame::Complete {
        wire_version: V4_WIRE_PROTOCOL_VERSION,
        delivery_kind: options.delivery_kind,
        logical_frame_id: options.logical_frame_id.clone(),
        logical_frame_ordinal: options.logical_frame_ordinal,
        topic: options.topic.clone(),
        subscription_id: options.subscription_id.clone(),
        frame: frame.clone(),
    };
    if (options.measure_physical_frame_bytes)(&complete) <= max_physical_frame_bytes {
        return Ok(vec![complete]);
    }

    let checksum = TopicWireChecksum {
        algorithm: TopicWireChecksumAlgorithm::Crc32,
        value: crc32_wire_bytes(&logical),
    };
    let logical_bytes = logical.len() as u64;
    let chunk_bytes =
        find_fragment_byte_budget(options, logical_bytes, &checksum, max_physical_frame_bytes);
    if chunk_bytes < 1 {
        return Err(TopicWireFrameEncodingError::new(
            "proto.frameEnvelopeTooLarge",
        ));
    }
    let fragment_count = logical_bytes.div_ceil(chunk_bytes);
    if fragment_count > PROTOCOL_V4_LIMITS.logical_frame_assembly_max_fragments {
        return Err(TopicWireFrameEncodingError::new(
            "proto.frameFragmentCountExceeded",
        ));
    }

    let mut frames = Vec::new();
    for fragment_index in 0..fragment_count {
        let start = (fragment_index * chunk_bytes) as usize;
        let end = (start + chunk_bytes as usize).min(logical.len());
        let wire = make_fragment(
            options,
            Fragment {
                fragment_index,
                fragment_count,
                logical_bytes,
                checksum: &checksum,
                data_base64: encode_wire_bytes_base64(&logical[start..end]),
            },
        );
        if (options.measure_physical_frame_bytes)(&wire) > max_physical_frame_bytes {
            // The physical bound includes the caller's real envelope; any estimation drift must
            // fail closed and must not hand an oversized frame downstream to be silently
            // truncated.
            return Err(TopicWireFrameEncodingError::new(
                "proto.frameEnvelopeTooLarge",
            ));
        }
        frames.push(wire);
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::zcode_protocol_v4::wire_reassembly::{
        ReassembleTopicWireFramesResult, reassemble_topic_wire_frames,
    };

    #[test]
    fn splits_large_frames_and_round_trips() {
        let frame = json!({"topic": "t", "subscriptionId": "s", "body": "\u{4e2d}".repeat(400)});
        let measure = |wire: &TopicWireFrame<Value>| utf8_json_byte_length(wire);
        let options = EncodeTopicWireFramesOptions {
            delivery_kind: TopicFrameDeliveryKind::Recovery,
            topic: "t".to_string(),
            subscription_id: "s".to_string(),
            logical_frame_id: "f".to_string(),
            logical_frame_ordinal: 3,
            max_physical_frame_bytes: Some(600),
            max_assembly_bytes: None,
            measure_physical_frame_bytes: &measure,
        };
        let wires = encode_topic_wire_frames(&frame, &options).expect("encodes");
        assert!(wires.len() > 1);
        assert!(wires.iter().all(|wire| measure(wire) <= 600));
        let schema = zc_schema::object([
            ("topic", zc_schema::string()),
            ("subscriptionId", zc_schema::string()),
            ("body", zc_schema::string()),
        ]);
        let result: ReassembleTopicWireFramesResult<Value> =
            reassemble_topic_wire_frames(&wires, &schema, None);
        assert!(matches!(
            result,
            ReassembleTopicWireFramesResult::Complete { frame: ref out, .. } if out == &frame
        ));
        let small = json!({"topic": "t", "subscriptionId": "s", "body": "b"});
        let single = encode_topic_wire_frames(&small, &options).expect("encodes");
        assert!(matches!(
            single.as_slice(),
            [TopicWireFrame::Complete { .. }]
        ));
        assert_eq!(vql_byte_length(127), 1);
        assert_eq!(vql_byte_length(128), 2);
    }
}
