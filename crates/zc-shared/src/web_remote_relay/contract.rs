//! Port of `packages/shared/src/web-remote-relay/contract.ts`: the wire contract of the web
//! remote control relay V2 (WebSocket messages and HTTP operations).
//!
//! Requests and WebSocket messages are validated strictly against V2; HTTP responses may gain
//! fields.
//!
//! Differences from the TypeScript: the schemas the module keeps private are private functions
//! here. The generic `parseWebRemoteControlRelayV2Http{Request,Response}<K>` take a
//! [`WebRemoteControlRelayV2HttpOperation`] and return the parsed JSON (the schema output); the
//! typed shapes of each operation are the structs below, deserialized by the caller that knows
//! the operation.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;
use zc_schema::{
    Schema, array, boolean, discriminated_union, enum_, json, literal, null, number, object,
    strict_object, string, union,
};

use crate::zcode_task_types_core::{literal_tag, tagged_union};

fn unix_seconds() -> Schema {
    number().int().min(0).max(253_402_300_799_i64)
}

fn identifier() -> Schema {
    string().min(1).max(128).refine(
        |value| {
            value
                .as_str()
                .is_some_and(|text| !text.trim_matches(is_js_whitespace).is_empty())
        },
        None,
    )
}

fn device_sid() -> Schema {
    // `new TextEncoder().encode(value).length`: the UTF-8 length; a lone surrogate (U+FFFD in
    // Rust) encodes to the same three bytes.
    identifier().refine(
        |value| value.as_str().is_some_and(|text| text.len() <= 128),
        None,
    )
}

fn meta() -> Schema {
    strict_object(meta_shape())
}

fn meta_shape() -> [(&'static str, Schema); 3] {
    [
        ("name", string().optional()),
        ("platform", string().optional()),
        ("version", string().optional()),
    ]
}

fn role() -> Schema {
    enum_(WebRemoteControlRelayV2Role::VALUES)
}

fn pair_status() -> Schema {
    enum_(WebRemoteControlRelayV2PairStatus::VALUES)
}

fn error_code() -> Schema {
    enum_(WebRemoteControlRelayV2ErrorCode::VALUES)
}

fn auth_init() -> Schema {
    strict_object([
        ("type", literal("auth_init")),
        ("device_sid", device_sid()),
        ("meta", meta().optional()),
        ("client_ts", unix_seconds().optional()),
    ])
}

crate::wire_string_enum! {
    /// The role of a relay token.
    pub enum WebRemoteControlRelayV2Role {
        /// `"device"`
        Device = "device",
        /// `"terminal"`
        Terminal = "terminal",
    }
}

crate::wire_string_enum! {
    /// The pairing status of a device.
    pub enum WebRemoteControlRelayV2PairStatus {
        /// `"waiting"`
        Waiting = "waiting",
        /// `"matched"`
        Matched = "matched",
    }
}

crate::wire_string_enum! {
    /// The error code of a relay error message.
    pub enum WebRemoteControlRelayV2ErrorCode {
        /// `"AUTH_FAILED"`
        AuthFailed = "AUTH_FAILED",
        /// `"WRONG_PARAM"`
        WrongParam = "WRONG_PARAM",
        /// `"KICKED"`
        Kicked = "KICKED",
        /// `"INTERNAL"`
        Internal = "INTERNAL",
        /// `"DEVICE_OFFLINE"`
        DeviceOffline = "DEVICE_OFFLINE",
    }
}

/// The device metadata.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlRelayV2Meta {
    /// The device name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

literal_tag!(
    /// `type: "auth_init"`.
    RelayV2AuthInitType => "auth_init"
);
literal_tag!(
    /// `type: "pair_status_query"`.
    RelayV2PairStatusQueryType => "pair_status_query"
);
literal_tag!(
    /// `type: "data"`.
    RelayV2DataType => "data"
);
literal_tag!(
    /// `type: "auth_ack"`.
    RelayV2AuthAckType => "auth_ack"
);
literal_tag!(
    /// `type: "pair_status_ack"`.
    RelayV2PairStatusAckType => "pair_status_ack"
);
literal_tag!(
    /// `type: "error"`.
    RelayV2ErrorType => "error"
);

/// The `auth_init` message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2AuthInit {
    /// `"auth_init"`.
    #[serde(rename = "type")]
    pub type_: RelayV2AuthInitType,
    /// The device session id.
    pub device_sid: String,
    /// The device metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<WebRemoteControlRelayV2Meta>,
    /// The client time in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ts: Option<i64>,
}

fn pair_status_query() -> Schema {
    strict_object([
        ("type", literal("pair_status_query")),
        ("client_ts", unix_seconds().optional()),
    ])
}

fn outgoing_data() -> Schema {
    strict_object([
        ("type", literal("data")),
        ("payload", json()),
        ("client_ts", unix_seconds().optional()),
    ])
}

fn outgoing_message() -> Schema {
    discriminated_union(
        "type",
        vec![auth_init(), pair_status_query(), outgoing_data()],
    )
}

/// The `pair_status_query` message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2PairStatusQuery {
    /// `"pair_status_query"`.
    #[serde(rename = "type")]
    pub type_: RelayV2PairStatusQueryType,
    /// The client time in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ts: Option<i64>,
}

/// An outgoing `data` message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2OutgoingData {
    /// `"data"`.
    #[serde(rename = "type")]
    pub type_: RelayV2DataType,
    /// The JSON payload.
    pub payload: Value,
    /// The client time in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ts: Option<i64>,
}

tagged_union! {
    /// A message the client sends to the relay.
    pub enum WebRemoteControlRelayV2OutgoingMessage ("type") {
        /// `auth_init`.
        AuthInit(WebRemoteControlRelayV2AuthInit) = "auth_init",
        /// `pair_status_query`.
        PairStatusQuery(WebRemoteControlRelayV2PairStatusQuery) = "pair_status_query",
        /// `data`.
        Data(WebRemoteControlRelayV2OutgoingData) = "data",
    }
}

/// Parses an outgoing message; `None` when it is not a valid V2 message.
pub fn parse_web_remote_control_relay_v2_outgoing_message(
    value: &Value,
) -> Option<WebRemoteControlRelayV2OutgoingMessage> {
    let parsed = outgoing_message().safe_parse(value);
    if !parsed.success {
        return None;
    }
    zc_schema::typed::from_value(parsed.data?).ok()
}

fn auth_ack() -> Schema {
    strict_object([
        ("type", literal("auth_ack")),
        ("device_sid", device_sid()),
        ("terminal_sid", string().optional()),
        ("pair_status", pair_status()),
        ("server_ts", unix_seconds().optional()),
    ])
}

fn pair_status_ack() -> Schema {
    strict_object([
        ("type", literal("pair_status_ack")),
        ("terminal_sid", string().optional()),
        ("pair_status", pair_status()),
        ("server_ts", unix_seconds().optional()),
    ])
}

fn incoming_data() -> Schema {
    strict_object([
        ("type", literal("data")),
        ("payload", json()),
        ("server_ts", unix_seconds().optional()),
    ])
}

fn relay_error() -> Schema {
    strict_object([
        ("type", literal("error")),
        ("code", error_code()),
        ("message", string().optional()),
        ("server_ts", unix_seconds().optional()),
    ])
}

fn incoming_message() -> Schema {
    discriminated_union(
        "type",
        vec![
            auth_ack(),
            pair_status_ack(),
            incoming_data(),
            relay_error(),
        ],
    )
}

/// The `auth_ack` message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2AuthAck {
    /// `"auth_ack"`.
    #[serde(rename = "type")]
    pub type_: RelayV2AuthAckType,
    /// The device session id.
    pub device_sid: String,
    /// The terminal session id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_sid: Option<String>,
    /// The pairing status.
    pub pair_status: WebRemoteControlRelayV2PairStatus,
    /// The server time in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<i64>,
}

/// The `pair_status_ack` message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2PairStatusAck {
    /// `"pair_status_ack"`.
    #[serde(rename = "type")]
    pub type_: RelayV2PairStatusAckType,
    /// The terminal session id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_sid: Option<String>,
    /// The pairing status.
    pub pair_status: WebRemoteControlRelayV2PairStatus,
    /// The server time in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<i64>,
}

/// An incoming `data` message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2IncomingData {
    /// `"data"`.
    #[serde(rename = "type")]
    pub type_: RelayV2DataType,
    /// The JSON payload.
    pub payload: Value,
    /// The server time in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<i64>,
}

/// The relay `error` message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2Error {
    /// `"error"`.
    #[serde(rename = "type")]
    pub type_: RelayV2ErrorType,
    /// The error code.
    pub code: WebRemoteControlRelayV2ErrorCode,
    /// The error message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The server time in Unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<i64>,
}

tagged_union! {
    /// A message the relay sends to the client.
    pub enum WebRemoteControlRelayV2IncomingMessage ("type") {
        /// `auth_ack`.
        AuthAck(WebRemoteControlRelayV2AuthAck) = "auth_ack",
        /// `pair_status_ack`.
        PairStatusAck(WebRemoteControlRelayV2PairStatusAck) = "pair_status_ack",
        /// `data`.
        Data(WebRemoteControlRelayV2IncomingData) = "data",
        /// `error`.
        Error(WebRemoteControlRelayV2Error) = "error",
    }
}

/// Parses an incoming message; `None` when it is not a valid V2 message.
pub fn parse_web_remote_control_relay_v2_incoming_message(
    value: &Value,
) -> Option<WebRemoteControlRelayV2IncomingMessage> {
    let parsed = incoming_message().safe_parse(value);
    if !parsed.success {
        return None;
    }
    zc_schema::typed::from_value(parsed.data?).ok()
}

/// The method and path of one HTTP operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebRemoteControlRelayV2HttpRoute {
    /// The HTTP method.
    pub method: &'static str,
    /// The request path.
    pub path: &'static str,
}

/// The routes of the HTTP operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebRemoteControlRelayV2HttpRoutes {
    /// Register a device.
    pub register: WebRemoteControlRelayV2HttpRoute,
    /// List devices.
    pub list: WebRemoteControlRelayV2HttpRoute,
    /// Delete a device.
    pub delete: WebRemoteControlRelayV2HttpRoute,
    /// Issue a token.
    pub token: WebRemoteControlRelayV2HttpRoute,
}

/// `WEB_REMOTE_CONTROL_RELAY_V2_HTTP`.
pub const WEB_REMOTE_CONTROL_RELAY_V2_HTTP: WebRemoteControlRelayV2HttpRoutes =
    WebRemoteControlRelayV2HttpRoutes {
        register: WebRemoteControlRelayV2HttpRoute {
            method: "POST",
            path: "/api/v1/remote/device",
        },
        list: WebRemoteControlRelayV2HttpRoute {
            method: "GET",
            path: "/api/v1/remote/device",
        },
        delete: WebRemoteControlRelayV2HttpRoute {
            method: "POST",
            path: "/api/v1/remote/device/delete",
        },
        token: WebRemoteControlRelayV2HttpRoute {
            method: "POST",
            path: "/api/v1/remote/token",
        },
    };

/// The WebSocket path of the relay.
pub const WEB_REMOTE_CONTROL_RELAY_V2_WS_PATH: &str = "/api/v1/remote/ws2";

crate::wire_string_enum! {
    /// `keyof typeof WEB_REMOTE_CONTROL_RELAY_V2_HTTP`.
    pub enum WebRemoteControlRelayV2HttpOperation {
        /// `"register"`
        Register = "register",
        /// `"list"`
        List = "list",
        /// `"delete"`
        Delete = "delete",
        /// `"token"`
        Token = "token",
    }
}

impl WebRemoteControlRelayV2HttpOperation {
    /// The route of this operation.
    pub const fn route(self) -> WebRemoteControlRelayV2HttpRoute {
        match self {
            WebRemoteControlRelayV2HttpOperation::Register => {
                WEB_REMOTE_CONTROL_RELAY_V2_HTTP.register
            }
            WebRemoteControlRelayV2HttpOperation::List => WEB_REMOTE_CONTROL_RELAY_V2_HTTP.list,
            WebRemoteControlRelayV2HttpOperation::Delete => WEB_REMOTE_CONTROL_RELAY_V2_HTTP.delete,
            WebRemoteControlRelayV2HttpOperation::Token => WEB_REMOTE_CONTROL_RELAY_V2_HTTP.token,
        }
    }
}

fn http_request(operation: WebRemoteControlRelayV2HttpOperation) -> Schema {
    match operation {
        WebRemoteControlRelayV2HttpOperation::Register => {
            strict_object([("device_mid", identifier())])
        }
        WebRemoteControlRelayV2HttpOperation::List => strict_object(Vec::<(&str, Schema)>::new()),
        WebRemoteControlRelayV2HttpOperation::Delete => {
            strict_object([("device_sid", identifier())])
        }
        WebRemoteControlRelayV2HttpOperation::Token => strict_object([("role", role())]),
    }
}

// New server response fields must stay backward compatible; z.object validates the declared
// fields and strips unknown ones, nested objects likewise.
fn device() -> Schema {
    object([
        ("device_sid", device_sid()),
        ("device_mid", identifier()),
        ("online", boolean()),
        ("created_at", unix_seconds()),
        ("meta", object(meta_shape())),
    ])
}

fn token() -> Schema {
    object([
        (
            "token",
            // The last character of 16 bytes of unpadded Base64URL can only use the top two
            // bits.
            string().regex(
                JsRegex::new("^[A-Za-z0-9_-]{21}[AQgw]$", "")
                    .expect("the token pattern is a valid JavaScript expression"),
            ),
        ),
        ("expires_in", number().int().positive()),
    ])
}

fn http_error() -> Schema {
    object([
        (
            "code",
            number()
                .int()
                .refine(|value| value.as_f64() != Some(0.0), None),
        ),
        ("msg", string()),
        ("data", null().optional()),
    ])
}

fn response(data: Schema) -> Schema {
    union(vec![
        object([("code", literal(0)), ("msg", string()), ("data", data)]),
        http_error(),
    ])
}

fn http_response(operation: WebRemoteControlRelayV2HttpOperation) -> Schema {
    match operation {
        WebRemoteControlRelayV2HttpOperation::Register => response(device()),
        WebRemoteControlRelayV2HttpOperation::List => response(array(device())),
        // Go Response.Data has omitempty: a successful or failed delete may omit data.
        WebRemoteControlRelayV2HttpOperation::Delete => response(null().optional()),
        WebRemoteControlRelayV2HttpOperation::Token => response(token()),
    }
}

/// A registered device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2Device {
    /// The device session id.
    pub device_sid: String,
    /// The device machine id.
    pub device_mid: String,
    /// Whether the device is online.
    pub online: bool,
    /// When it was created (Unix seconds).
    pub created_at: i64,
    /// The device metadata.
    pub meta: WebRemoteControlRelayV2Meta,
}

/// An issued token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2Token {
    /// The token.
    pub token: String,
    /// Its lifetime in seconds.
    pub expires_in: i64,
}

/// An HTTP error response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2HttpError {
    /// The non-zero error code.
    pub code: i64,
    /// The message.
    pub msg: String,
    /// Always `null` when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<()>,
}

/// The request of `register`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2RegisterRequest {
    /// The device machine id.
    pub device_mid: String,
}

/// The request of `list` (an empty object).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2ListRequest {}

/// The request of `delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2DeleteRequest {
    /// The device session id.
    pub device_sid: String,
}

/// The request of `token`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2TokenRequest {
    /// The token role.
    pub role: WebRemoteControlRelayV2Role,
}

/// A successful HTTP response carrying `data`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayV2HttpSuccess<T> {
    /// Always `0`.
    pub code: i64,
    /// The message.
    pub msg: String,
    /// The data.
    pub data: T,
}

/// `WebRemoteControlRelayV2HttpResponse<K>`: the success shape or an error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlRelayV2HttpResponse<T> {
    /// `code: 0` with data.
    Success(WebRemoteControlRelayV2HttpSuccess<T>),
    /// A non-zero code.
    Error(WebRemoteControlRelayV2HttpError),
}

/// Parses an HTTP request of an operation; `None` when it is invalid. Returns the schema
/// output (deserialize it into the request struct of the operation).
pub fn parse_web_remote_control_relay_v2_http_request(
    operation: WebRemoteControlRelayV2HttpOperation,
    value: &Value,
) -> Option<Value> {
    let parsed = http_request(operation).safe_parse(value);
    if parsed.success { parsed.data } else { None }
}

/// Parses an HTTP response of an operation; `None` when it is invalid. Returns the schema
/// output (unknown fields stripped).
pub fn parse_web_remote_control_relay_v2_http_response(
    operation: WebRemoteControlRelayV2HttpOperation,
    value: &Value,
) -> Option<Value> {
    let parsed = http_response(operation).safe_parse(value);
    if parsed.success { parsed.data } else { None }
}

/// The classification of a connection failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WebRemoteControlV2ConnectionErrorReason {
    /// `"auth-required"`
    AuthRequired,
    /// `"relay-unavailable"`
    RelayUnavailable,
}

impl WebRemoteControlV2ConnectionErrorReason {
    /// The string value of the TypeScript.
    pub const fn as_str(self) -> &'static str {
        match self {
            WebRemoteControlV2ConnectionErrorReason::AuthRequired => "auth-required",
            WebRemoteControlV2ConnectionErrorReason::RelayUnavailable => "relay-unavailable",
        }
    }
}

/// An HTTP error keeps only its classification, so a JWT, a token URL or a server body never
/// reaches the logs and the renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebRemoteControlV2ConnectionError {
    /// The classification.
    pub reason: WebRemoteControlV2ConnectionErrorReason,
    /// Whether a retry may help (default false).
    pub retryable: bool,
}

impl WebRemoteControlV2ConnectionError {
    /// The error name.
    pub const NAME: &'static str = "WebRemoteControlV2ConnectionError";

    /// A connection error; `retryable` defaults to false.
    pub fn new(reason: WebRemoteControlV2ConnectionErrorReason, retryable: Option<bool>) -> Self {
        WebRemoteControlV2ConnectionError {
            reason,
            retryable: retryable.unwrap_or(false),
        }
    }
}

impl std::fmt::Display for WebRemoteControlV2ConnectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason.as_str())
    }
}

impl std::error::Error for WebRemoteControlV2ConnectionError {}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // From src/web-remote-relay/contract.test.ts ("relay public boundary").
    #[test]
    fn rejects_legacy_auth_and_accepts_additive_http_fields() {
        assert!(
            parse_web_remote_control_relay_v2_incoming_message(&json!({
                "type": "auth_ack", "sid": "legacy", "pair_status": "matched"
            }))
            .is_none()
        );
        assert_eq!(
            parse_web_remote_control_relay_v2_http_response(
                WebRemoteControlRelayV2HttpOperation::Delete,
                &json!({"code": 0, "msg": "ok", "future": true})
            ),
            Some(json!({"code": 0, "msg": "ok"}))
        );
    }

    #[test]
    fn messages_round_trip() {
        let ack = json!({"type": "auth_ack", "device_sid": "d", "pair_status": "matched",
            "server_ts": 1});
        let parsed = parse_web_remote_control_relay_v2_incoming_message(&ack).expect("valid");
        assert!(matches!(
            parsed,
            WebRemoteControlRelayV2IncomingMessage::AuthAck(_)
        ));
        assert_eq!(serde_json::to_value(&parsed).expect("serializes"), ack);
        let init = json!({"type": "auth_init", "device_sid": "d", "meta": {"name": "n"}});
        assert!(parse_web_remote_control_relay_v2_outgoing_message(&init).is_some());
        let blank = json!({"type": "auth_init", "device_sid": "   "});
        assert!(parse_web_remote_control_relay_v2_outgoing_message(&blank).is_none());
        let long = json!({"type": "auth_init", "device_sid": "\u{00e9}".repeat(65)});
        assert!(parse_web_remote_control_relay_v2_outgoing_message(&long).is_none());
    }

    #[test]
    fn http_shapes() {
        let token = json!({"code": 0, "msg": "ok",
            "data": {"token": "AAAAAAAAAAAAAAAAAAAAAg", "expires_in": 60}});
        let parsed = parse_web_remote_control_relay_v2_http_response(
            WebRemoteControlRelayV2HttpOperation::Token,
            &token,
        )
        .expect("valid");
        let typed: WebRemoteControlRelayV2HttpResponse<WebRemoteControlRelayV2Token> =
            serde_json::from_value(parsed).expect("deserializes");
        assert!(matches!(
            typed,
            WebRemoteControlRelayV2HttpResponse::Success(_)
        ));
        let bad_token = json!({"code": 0, "msg": "ok",
            "data": {"token": "AAAAAAAAAAAAAAAAAAAAAB", "expires_in": 60}});
        assert!(
            parse_web_remote_control_relay_v2_http_response(
                WebRemoteControlRelayV2HttpOperation::Token,
                &bad_token
            )
            .is_none()
        );
        let error = json!({"code": 401, "msg": "no"});
        assert_eq!(
            parse_web_remote_control_relay_v2_http_response(
                WebRemoteControlRelayV2HttpOperation::List,
                &error
            ),
            Some(error)
        );
        assert!(
            parse_web_remote_control_relay_v2_http_request(
                WebRemoteControlRelayV2HttpOperation::List,
                &json!({"x": 1})
            )
            .is_none()
        );
        assert_eq!(
            WebRemoteControlV2ConnectionError::new(
                WebRemoteControlV2ConnectionErrorReason::AuthRequired,
                None
            )
            .to_string(),
            "auth-required"
        );
    }
}
