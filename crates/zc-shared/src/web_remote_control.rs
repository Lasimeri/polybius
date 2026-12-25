//! Port of `packages/shared/src/web-remote-control.ts`: the shared protocol of web remote
//! control. It keeps both the old `/web-remote` types and the new external relay types (to be
//! split into transport and app payload files later).
//!
//! Differences from the TypeScript:
//! - Interfaces are serde structs. Messages discriminated by `type` or `zcode_type` carry the
//!   literal as the serde tag of their struct (written first, checked on reading); unions of
//!   such messages are untagged enums, so every option keeps its key order. Options that differ
//!   only by `success: true | false` hold the literal booleans [`True`] / [`False`].
//! - The platform method maps (`WebRemoteControlPlatformMethodArgsMap` / `...ResultMap`) are
//!   the enums [`WebRemoteControlPlatformMethodArgs`] / [`WebRemoteControlPlatformMethodResult`];
//!   the mapped request and response payload types (one object type per method in TypeScript)
//!   carry the method as [`WebRemoteControlPlatformMethod`] and `args` / `result` as JSON, read
//!   as the type of that method by the platform layer.
//! - `WebRemoteControlCloseCodes` is the constant [`WEB_REMOTE_CONTROL_CLOSE_CODES`] with snake
//!   case fields; epoch numbers are `f64` milliseconds where the TypeScript says `number`.
//! - `new URLSearchParams(text)` is [`parse_search_params`] (decoded pairs in order).
//! - The URL helpers (`new URL`, `URLSearchParams`) are implemented here on the subset these
//!   functions use, because `zc-shared` does not depend on `zc-net` (request in
//!   lanes/o3/REQUESTS.md): an absolute base URL is split into origin+path, query and
//!   fragment; the query is decoded and serialised as `application/x-www-form-urlencoded`; the
//!   route path of a relative base is its path part. Dot segments are not normalised.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::mcp::{
    LoadCliMcpFromUserDirectoryRequest, LoadCliMcpFromUserDirectoryResult,
    MigrateLegacyCommonMcpRequest, MigrateLegacyCommonMcpResult, SaveCliMcpToUserDirectoryRequest,
};
use crate::web_remote_control_rpc_transport::WebRemoteControlRpcTransportPayload;
use crate::workspace_purpose::WorkspacePurpose;
use crate::zcode_protocol::index::{False, True};
use crate::zcode_protocol_v4::sessions_index_workflow_activity::SessionWorkflowActivity;
use crate::zcode_task_types_core::{ZCodeProvider, literal_tag};

// The `zcode_type` literals of the payloads. A serde struct-level `tag` does not check the tag
// value when deserializing, so every payload carries its literal as a checked field instead
// (the untagged `WebRemoteControlAppPayload` relies on members rejecting foreign literals).
literal_tag!(
    /// `zcode_type: "bootstrap-request"`.
    WrcBootstrapRequestType => "bootstrap-request"
);
literal_tag!(
    /// `zcode_type: "bootstrap-response"`.
    WrcBootstrapResponseType => "bootstrap-response"
);
literal_tag!(
    /// `zcode_type: "workspace-list-request"`.
    WrcWorkspaceListRequestType => "workspace-list-request"
);
literal_tag!(
    /// `zcode_type: "workspace-list-response"`.
    WrcWorkspaceListResponseType => "workspace-list-response"
);
literal_tag!(
    /// `zcode_type: "workspace-list-updated"`.
    WrcWorkspaceListUpdatedType => "workspace-list-updated"
);
literal_tag!(
    /// `zcode_type: "workspace-bridge-open"`.
    WrcWorkspaceBridgeOpenType => "workspace-bridge-open"
);
literal_tag!(
    /// `zcode_type: "workspace-bridge-ready"`.
    WrcWorkspaceBridgeReadyType => "workspace-bridge-ready"
);
literal_tag!(
    /// `zcode_type: "workspace-bridge-error"`.
    WrcWorkspaceBridgeErrorType => "workspace-bridge-error"
);
literal_tag!(
    /// `zcode_type: "workspace-reconnect-request"`.
    WrcWorkspaceReconnectRequestType => "workspace-reconnect-request"
);
literal_tag!(
    /// `zcode_type: "workspace-reconnect-response"`.
    WrcWorkspaceReconnectResponseType => "workspace-reconnect-response"
);
literal_tag!(
    /// `zcode_type: "mobile-view-state-update"`.
    WrcMobileViewStateUpdateType => "mobile-view-state-update"
);
literal_tag!(
    /// `zcode_type: "mobile-task-view-update"`.
    WrcMobileTaskViewUpdateType => "mobile-task-view-update"
);
literal_tag!(
    /// `zcode_type: "mobile-task-view-request"`.
    WrcMobileTaskViewRequestType => "mobile-task-view-request"
);
literal_tag!(
    /// `zcode_type: "platform-request"`.
    WrcPlatformRequestType => "platform-request"
);
literal_tag!(
    /// `zcode_type: "platform-response"`.
    WrcPlatformResponseType => "platform-response"
);
literal_tag!(
    /// `zcode_type: "rpc-frame"`.
    WrcRpcFrameType => "rpc-frame"
);
literal_tag!(
    /// `zcode_type: "bridge-degraded"`.
    WrcBridgeDegradedType => "bridge-degraded"
);
literal_tag!(
    /// `zcode_type: "app-error"`.
    WrcAppErrorType => "app-error"
);
literal_tag!(
    /// `zcode_type: "mobile-diagnostic"`.
    WrcMobileDiagnosticType => "mobile-diagnostic"
);

/// How long a workspace may take to reconnect.
pub const WEB_REMOTE_CONTROL_WORKSPACE_RECONNECT_TIMEOUT_MS: u64 = 120_000;
/// How long outbound payloads are buffered.
pub const WEB_REMOTE_CONTROL_OUTBOUND_PAYLOAD_BUFFER_TIMEOUT_MS: u64 = 5_000;

crate::wire_string_enum! {
    /// The theme a remote page starts with (`WebRemoteControlThemeSeed`).
    pub enum WebRemoteControlThemeSeed {
        /// Light.
        Light = "light",
        /// Dark.
        Dark = "dark",
        /// The Z.ai light theme.
        ZaiLight = "zai-light",
        /// The Z.ai dark theme.
        ZaiDark = "zai-dark",
        /// Follow the system.
        System = "system",
    }
}

/// The workspace context of a web remote control start (`WebRemoteControlContext`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlContext {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The task to open first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_task_id: Option<String>,
    /// The theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<WebRemoteControlThemeSeed>,
}

crate::wire_string_enum! {
    /// The state of web remote control (`WebRemoteControlStatusKind`).
    pub enum WebRemoteControlStatusKind {
        /// Idle.
        Idle = "idle",
        /// Starting.
        Starting = "starting",
        /// Running.
        Running = "running",
        /// Connecting.
        Connecting = "connecting",
        /// A phone is connected.
        Active = "active",
        /// Sign-in is required.
        AuthRequired = "auth-required",
        /// Failed.
        Error = "error",
    }
}

crate::wire_string_enum! {
    /// Why web remote control failed (`WebRemoteControlFailureReason`).
    pub enum WebRemoteControlFailureReason {
        /// The session was not found.
        SessionNotFound = "session-not-found",
        /// The session expired.
        SessionExpired = "session-expired",
        /// Another connection took the session.
        SessionConflict = "session-conflict",
        /// The workspace closed.
        WorkspaceClosed = "workspace-closed",
        /// The desktop disconnected.
        DesktopDisconnected = "desktop-disconnected",
        /// The mobile connection is invalid.
        InvalidMobileConnection = "invalid-mobile-connection",
        /// The desktop bootstrap timed out.
        DesktopBootstrapTimeout = "desktop-bootstrap-timeout",
        /// Recovering the connection timed out.
        ConnectionRecoveryTimeout = "connection-recovery-timeout",
        /// The relay is unavailable.
        RelayUnavailable = "relay-unavailable",
        /// Sign-in is required.
        AuthRequired = "auth-required",
        /// The action is not supported.
        UnsupportedAction = "unsupported-action",
        /// An unexpected error.
        UnexpectedError = "unexpected-error",
    }
}

/// A failure of web remote control (`WebRemoteControlFailure`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlFailure {
    /// Why.
    pub reason: WebRemoteControlFailureReason,
    /// A message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The failure of a connection recovery that timed out.
pub fn create_web_remote_control_connection_recovery_timeout_failure(
    message: &str,
) -> WebRemoteControlFailure {
    WebRemoteControlFailure {
        // Bug fix: when the phone comes back after a long time in the background and recovery
        // times out, the real problem is that the phone connection did not recover; mapping it
        // to desktop-disconnected would make the error page tell the user the computer is
        // offline.
        reason: WebRemoteControlFailureReason::ConnectionRecoveryTimeout,
        message: Some(message.to_string()),
    }
}

/// The device metadata of a relay registration (`WebRemoteControlRelayDeviceMeta`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlRelayDeviceMeta {
    /// The platform.
    pub platform: String,
    /// The version.
    pub version: String,
    /// The device name.
    pub name: String,
}

/// The viewport of a phone (`WebRemoteControlMobileViewportInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlMobileViewportInfo {
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
    /// The device pixel ratio.
    pub device_pixel_ratio: f64,
}

/// The screen of a phone (`WebRemoteControlMobileScreenInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlMobileScreenInfo {
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// The device information of a phone (`WebRemoteControlMobileDeviceInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlMobileDeviceInfo {
    /// The platform.
    pub platform: String,
    /// The version.
    pub version: String,
    /// The device name.
    pub name: String,
    /// The user agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// The language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// The languages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    /// The browser platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_platform: Option<String>,
    /// The viewport.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<WebRemoteControlMobileViewportInfo>,
    /// The screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<WebRemoteControlMobileScreenInfo>,
    /// The time zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    /// Whether the phone is online.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
    /// When it was updated (milliseconds).
    pub updated_at: f64,
}

crate::wire_string_enum! {
    /// The role of a relay connection (`WebRemoteControlRelayRole`).
    pub enum WebRemoteControlRelayRole {
        /// The desktop device.
        Device = "device",
        /// The phone terminal.
        Terminal = "terminal",
    }
}

crate::wire_string_enum! {
    /// The pairing state of a relay (`WebRemoteControlRelayPairStatus`). Bug fix:
    /// zcode-remote-hub only reports pairing as waiting/matched; KICKED, WRONG_PARAM and so on
    /// are error codes, not pair_status. The shared type is narrowed so clients never mistake
    /// nonexistent rejected/kicked pairing states for a reason to close the desktop WS.
    pub enum WebRemoteControlRelayPairStatus {
        /// Waiting for the peer.
        Waiting = "waiting",
        /// Paired.
        Matched = "matched",
    }
}

crate::wire_string_enum! {
    /// The error codes of the relay (`WebRemoteControlRelayErrorCode`).
    pub enum WebRemoteControlRelayErrorCode {
        /// Authentication failed.
        AuthFailed = "AUTH_FAILED",
        /// The device is offline.
        DeviceOffline = "DEVICE_OFFLINE",
        /// The connection was kicked.
        Kicked = "KICKED",
        /// A wrong parameter.
        WrongParam = "WRONG_PARAM",
        /// An internal error.
        Internal = "INTERNAL",
    }
}

/// The client clock of an outgoing relay message (`WebRemoteControlRelayOutgoingBase`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct WebRemoteControlRelayOutgoingBase {
    /// The client time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ts: Option<f64>,
}

/// The server clock of an incoming relay message (`WebRemoteControlRelayIncomingBase`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct WebRemoteControlRelayIncomingBase {
    /// The server time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<f64>,
}

/// Registers a desktop device at the relay (`WebRemoteControlRelayDeviceRegisterInit`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "device_register_init")]
pub struct WebRemoteControlRelayDeviceRegisterInit {
    /// The client time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ts: Option<f64>,
    /// The machine id.
    pub device_mid: String,
    /// The pass hash.
    pub pass_hash: String,
    /// The device metadata.
    pub meta: WebRemoteControlRelayDeviceMeta,
}

/// The acknowledgement of a device registration (`WebRemoteControlRelayDeviceRegisterAck`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "device_register_ack")]
pub struct WebRemoteControlRelayDeviceRegisterAck {
    /// The server time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<f64>,
    /// The session id of the device.
    pub device_sid: String,
}

/// Starts authentication at the relay (`WebRemoteControlRelayAuthInit`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "auth_init")]
pub struct WebRemoteControlRelayAuthInit {
    /// The client time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ts: Option<f64>,
    /// The role.
    pub role: WebRemoteControlRelayRole,
    /// The session id of the device.
    pub device_sid: String,
    /// The device metadata.
    pub meta: WebRemoteControlRelayDeviceMeta,
}

/// The challenge of the relay (`WebRemoteControlRelayAuthChallenge`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "auth_challenge")]
pub struct WebRemoteControlRelayAuthChallenge {
    /// The server time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<f64>,
    /// The nonce.
    pub nonce: String,
}

/// The answer to the challenge (`WebRemoteControlRelayAuthResponse`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "auth_response")]
pub struct WebRemoteControlRelayAuthResponse {
    /// The client time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ts: Option<f64>,
    /// The session id of the device.
    pub device_sid: String,
    /// The proof.
    pub proof: String,
}

/// The acknowledgement of authentication (`WebRemoteControlRelayAuthAck`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "auth_ack")]
pub struct WebRemoteControlRelayAuthAck {
    /// The server time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<f64>,
    /// The session id of the device.
    pub device_sid: String,
    /// The session id of the terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_sid: Option<String>,
    /// The pairing state.
    pub pair_status: WebRemoteControlRelayPairStatus,
}

/// Asks for the pairing state (`WebRemoteControlRelayPairStatusQuery`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "pair_status_query")]
pub struct WebRemoteControlRelayPairStatusQuery {
    /// The client time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ts: Option<f64>,
    /// The session id of the device.
    pub device_sid: String,
}

/// The pairing state (`WebRemoteControlRelayPairStatusAck`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "pair_status_ack")]
pub struct WebRemoteControlRelayPairStatusAck {
    /// The server time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<f64>,
    /// The session id of the terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_sid: Option<String>,
    /// The pairing state.
    pub pair_status: WebRemoteControlRelayPairStatus,
}

/// A data message through the relay (`WebRemoteControlRelayDataMessage<TPayload>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "data")]
pub struct WebRemoteControlRelayDataMessage<P = Value> {
    /// The client time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ts: Option<f64>,
    /// The server time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<f64>,
    /// The payload.
    pub payload: P,
}

/// An error of the relay (`WebRemoteControlRelayError`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "error")]
pub struct WebRemoteControlRelayError {
    /// The server time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ts: Option<f64>,
    /// The code.
    pub code: WebRemoteControlRelayErrorCode,
    /// The message.
    pub message: String,
}

/// A message sent to the relay (`WebRemoteControlRelayOutgoingMessage`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlRelayOutgoingMessage {
    /// Device registration.
    DeviceRegisterInit(WebRemoteControlRelayDeviceRegisterInit),
    /// Authentication start.
    AuthInit(WebRemoteControlRelayAuthInit),
    /// Challenge answer.
    AuthResponse(WebRemoteControlRelayAuthResponse),
    /// Pairing state query.
    PairStatusQuery(WebRemoteControlRelayPairStatusQuery),
    /// Data.
    Data(Box<WebRemoteControlRelayDataMessage<WebRemoteControlAppPayload>>),
}

/// A message received from the relay (`WebRemoteControlRelayIncomingMessage`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlRelayIncomingMessage {
    /// Device registration acknowledged.
    DeviceRegisterAck(WebRemoteControlRelayDeviceRegisterAck),
    /// The challenge.
    AuthChallenge(WebRemoteControlRelayAuthChallenge),
    /// Authentication acknowledged.
    AuthAck(WebRemoteControlRelayAuthAck),
    /// The pairing state.
    PairStatusAck(WebRemoteControlRelayPairStatusAck),
    /// Data.
    Data(Box<WebRemoteControlRelayDataMessage<WebRemoteControlAppPayload>>),
    /// An error.
    Error(WebRemoteControlRelayError),
}

/// A known answer of the relay authentication proof (`WebRemoteControlRelayAuthProofVector`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebRemoteControlRelayAuthProofVector {
    /// The pass hash.
    pub pass_hash: &'static str,
    /// The nonce.
    pub nonce: &'static str,
    /// The role.
    pub role: WebRemoteControlRelayRole,
    /// The session id of the device.
    pub device_sid: &'static str,
    /// The expected proof.
    pub proof: &'static str,
}

/// The known answers of the relay authentication proof.
pub const WEB_REMOTE_CONTROL_RELAY_AUTH_PROOF_VECTORS: [WebRemoteControlRelayAuthProofVector; 2] = [
    WebRemoteControlRelayAuthProofVector {
        pass_hash: "dGVzdF9oYXNo",
        nonce: "nonce-1",
        role: WebRemoteControlRelayRole::Device,
        device_sid: "device-1",
        proof: "XK0m7u-26VS88uk7ISAX5Z_9pjzq8jqyP77N-HkCsPE",
    },
    WebRemoteControlRelayAuthProofVector {
        pass_hash: "dGVzdF9oYXNo",
        nonce: "nonce-1",
        role: WebRemoteControlRelayRole::Terminal,
        device_sid: "device-1",
        proof: "YkqkJy-p-iZK1g1AcoGd0Q83REOggX1EygWkcxW4oLU",
    },
];

/// The routing hints of an external relay QR code (`WebRemoteControlExternalQrParams`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlExternalQrParams {
    /// The session id of the device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_sid: Option<String>,
    /// The machine id of the device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_mid: Option<String>,
    /// The device name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    /// The app version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
}

/// The options of [`build_web_remote_control_external_qr_url`]
/// (`BuildWebRemoteControlExternalQrUrlOptions`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildWebRemoteControlExternalQrUrlOptions {
    /// The page URL.
    pub base_url: String,
    /// The routing hints.
    pub params: WebRemoteControlExternalQrParams,
}

/// The first value of `name`, trimmed, when it is not empty.
fn read_non_empty_search_param(params: &[(String, String)], name: &str) -> Option<String> {
    params
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| js_trim(value).to_string())
        .filter(|value| !value.is_empty())
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// Whether `value` is a theme seed.
pub fn is_web_remote_control_theme_seed(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| WebRemoteControlThemeSeed::VALUES.contains(&text))
}

/// Whether `text` starts with a URL scheme followed by `:`.
fn scheme_end(text: &str) -> Option<usize> {
    let colon = text.find(':')?;
    let scheme = &text[..colon];
    let mut chars = scheme.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
    .then_some(colon)
}

/// The path of an absolute URL, or of a reference resolved against `https://zcode.invalid/`.
fn pathname_of(reference: &str) -> String {
    let without_fragment = reference.split('#').next().unwrap_or("");
    let without_query = without_fragment.split('?').next().unwrap_or("");
    let rest = match scheme_end(without_query) {
        Some(colon) => &without_query[colon + 1..],
        None => without_query,
    };
    let path = if let Some(authority) = rest
        .strip_prefix("//")
        .or_else(|| rest.strip_prefix("\\\\"))
    {
        authority
            .find(['/', '\\'])
            .map_or("", |at| &authority[at..])
    } else {
        rest
    };
    let path = path.replace('\\', "/");
    if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    }
}

/// The route path of the remote page served under `base_url`: `/remote` for the root base.
pub fn resolve_web_remote_control_route_path_from_base_url(base_url: &str) -> String {
    let trimmed = js_trim(base_url);
    let raw_base_url = if trimmed.is_empty() { "/" } else { trimmed };
    let pathname = pathname_of(raw_base_url);
    let normalized_pathname = pathname.trim_end_matches('/');
    if normalized_pathname.is_empty() {
        return "/remote".to_string();
    }
    normalized_pathname.to_string()
}

/// Whether `pathname` is the app route `route_path`, with or without a trailing slash.
pub fn matches_web_remote_control_route_path(pathname: &str, route_path: &str) -> bool {
    // Bug fix: dev / production entries may carry a /remote/ trailing slash; the route check
    // accepts /remote and /remote/ but must not take /remote/favicon.ico as the app entry.
    let normalize = |value: &str| {
        let trimmed = value.trim_end_matches('/');
        if trimmed.is_empty() {
            "/".to_string()
        } else {
            trimmed.to_string()
        }
    };
    normalize(pathname) == normalize(route_path)
}

/// The error of an invalid base URL (`new URL` throws `TypeError: Invalid URL`).
///
/// RECORDED DEVIATION: the error names the address without its user name, its password and the
/// content of its query (`zc_net::url::address_for_message`); the original holds it whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidUrlError {
    /// The rejected input, cut for a message.
    pub input: String,
}

impl std::fmt::Display for InvalidUrlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Invalid URL: {}", self.input)
    }
}

impl std::error::Error for InvalidUrlError {}

/// `application/x-www-form-urlencoded` serialisation of one component (what `URLSearchParams`
/// writes).
pub(crate) fn form_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// `application/x-www-form-urlencoded` parsing of one component.
fn form_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => out.push(b' '),
            b'%' if bytes.get(index + 1).is_some_and(u8::is_ascii_hexdigit)
                && bytes.get(index + 2).is_some_and(u8::is_ascii_hexdigit) =>
            {
                let hex = &text[index + 1..index + 3];
                out.push(u8::from_str_radix(hex, 16).unwrap_or(b'%'));
                index += 2;
            }
            other => out.push(other),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parses a query string (without `?`) into decoded pairs, like `new URLSearchParams(query)`.
pub fn parse_search_params(query: &str) -> Vec<(String, String)> {
    query
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (form_decode(key), form_decode(value)),
            None => (form_decode(pair), String::new()),
        })
        .collect()
}

/// `URLSearchParams.set`: replaces the first pair of `name`, removes the others, or appends.
fn set_param(params: &mut Vec<(String, String)>, name: &str, value: &str) {
    match params.iter().position(|(key, _)| key == name) {
        Some(first) => {
            params[first].1 = value.to_string();
            let mut index = 0;
            params.retain(|(key, _)| {
                let keep = index <= first || key != name;
                index += 1;
                keep
            });
        }
        None => params.push((name.to_string(), value.to_string())),
    }
}

/// Builds the QR URL of the external relay page: the routing hints as query parameters,
/// old credentials (`hash`, `t`) removed.
pub fn build_web_remote_control_external_qr_url(
    options: &BuildWebRemoteControlExternalQrUrlOptions,
) -> Result<String, InvalidUrlError> {
    let base = &options.base_url;
    // Cut where it is built: the field only names the address, in the text and in the debug text.
    let invalid = || InvalidUrlError {
        input: zc_net::url::address_for_message(base),
    };
    let colon = scheme_end(base).ok_or_else(invalid)?;
    let (before_fragment, fragment) = match base.split_once('#') {
        Some((head, tail)) => (head, Some(tail)),
        None => (base.as_str(), None),
    };
    let (mut prefix, query) = match before_fragment.split_once('?') {
        Some((head, tail)) => (head.to_string(), tail),
        None => (before_fragment.to_string(), ""),
    };
    let rest = &prefix[colon + 1..];
    if let Some(authority) = rest.strip_prefix("//") {
        if authority.is_empty() {
            return Err(invalid());
        }
        if !authority.contains('/') {
            prefix.push('/');
        }
    }
    let mut params = parse_search_params(query);
    let hints = &options.params;
    if let Some(device_sid) = &hints.device_sid {
        set_param(&mut params, "sid", device_sid);
    }
    // Old credentials may only be cleared, never carried into a new QR code from the base URL.
    params.retain(|(key, _)| key != "hash" && key != "t");
    let filled = |value: &Option<String>| {
        value
            .as_deref()
            .filter(|text| !js_trim(text).is_empty())
            .map(str::to_string)
    };
    if let Some(device_mid) = filled(&hints.device_mid) {
        set_param(&mut params, "mid", &device_mid);
    }
    if let Some(device_name) = filled(&hints.device_name) {
        set_param(&mut params, "name", &device_name);
    }
    if let Some(app_version) = filled(&hints.app_version) {
        set_param(&mut params, "app_version", &app_version);
    }
    let mut url = prefix;
    if !params.is_empty() {
        url.push('?');
        let encoded: Vec<String> = params
            .iter()
            .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
            .collect();
        url.push_str(&encoded.join("&"));
    }
    if let Some(fragment) = fragment {
        url.push('#');
        url.push_str(fragment);
    }
    Ok(url)
}

/// Reads the routing hints of an external relay QR code; `None` when the URL still carries old
/// credentials (`hash` or `t`).
pub fn parse_web_remote_control_external_qr_params(
    params: &[(String, String)],
) -> Option<WebRemoteControlExternalQrParams> {
    if params.iter().any(|(key, _)| key == "hash" || key == "t") {
        return None;
    }
    Some(WebRemoteControlExternalQrParams {
        device_sid: read_non_empty_search_param(params, "sid"),
        device_mid: read_non_empty_search_param(params, "mid"),
        device_name: read_non_empty_search_param(params, "name"),
        app_version: read_non_empty_search_param(params, "app_version"),
    })
}

crate::wire_string_enum! {
    /// The kind of a remote control token (`WebRemoteControlTokenKind`).
    pub enum WebRemoteControlTokenKind {
        /// A window pairing token.
        WindowPairing = "window-pairing",
    }
}

/// The failure reason of a window (`WebRemoteControlWindowFailureReason`).
pub type WebRemoteControlWindowFailureReason = WebRemoteControlFailureReason;

/// The websocket close codes of web remote control (the type of `WebRemoteControlCloseCodes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebRemoteControlCloseCodes {
    /// The session was not found (`SessionNotFound`).
    pub session_not_found: u16,
    /// Another connection took the session (`SessionConflict`).
    pub session_conflict: u16,
    /// The desktop disconnected (`DesktopDisconnected`).
    pub desktop_disconnected: u16,
    /// The session expired (`SessionExpired`).
    pub session_expired: u16,
    /// The workspace closed (`WorkspaceClosed`).
    pub workspace_closed: u16,
    /// The mobile connection is invalid (`InvalidMobileConnection`).
    pub invalid_mobile_connection: u16,
}

/// The websocket close codes of web remote control (`WebRemoteControlCloseCodes`).
pub const WEB_REMOTE_CONTROL_CLOSE_CODES: WebRemoteControlCloseCodes = WebRemoteControlCloseCodes {
    session_not_found: 4004,
    session_conflict: 4009,
    desktop_disconnected: 4010,
    session_expired: 4011,
    workspace_closed: 4012,
    invalid_mobile_connection: 4013,
};

/// The failure reason a websocket close code stands for.
pub fn resolve_web_remote_control_failure_reason_from_close_code(
    code: u16,
) -> Option<WebRemoteControlFailureReason> {
    let codes = WEB_REMOTE_CONTROL_CLOSE_CODES;
    let table = [
        (
            codes.session_not_found,
            WebRemoteControlFailureReason::SessionNotFound,
        ),
        (
            codes.session_conflict,
            WebRemoteControlFailureReason::SessionConflict,
        ),
        (
            codes.desktop_disconnected,
            WebRemoteControlFailureReason::DesktopDisconnected,
        ),
        (
            codes.session_expired,
            WebRemoteControlFailureReason::SessionExpired,
        ),
        (
            codes.workspace_closed,
            WebRemoteControlFailureReason::WorkspaceClosed,
        ),
        (
            codes.invalid_mobile_connection,
            WebRemoteControlFailureReason::InvalidMobileConnection,
        ),
    ];
    table
        .iter()
        .find(|(candidate, _)| *candidate == code)
        .map(|(_, reason)| *reason)
}

crate::wire_string_enum! {
    /// The state of a successful start (`running`, `connecting` or `active`).
    pub enum WebRemoteControlStartStatus {
        /// Running.
        Running = "running",
        /// Connecting.
        Connecting = "connecting",
        /// A phone is connected.
        Active = "active",
    }
}

/// The result of starting web remote control (`WebRemoteControlStartResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlStartResult {
    /// The state.
    pub status: WebRemoteControlStartStatus,
    /// The session.
    pub session_id: String,
    /// The window control session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_control_session_id: Option<String>,
    /// The device token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_token: Option<String>,
    /// The kind of token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_kind: Option<WebRemoteControlTokenKind>,
    /// When it expires (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<f64>,
    /// The QR URL.
    pub qr_url: String,
    /// The connect URL.
    pub connect_url: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The task to open first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_task_id: Option<String>,
}

/// A cancelled start (`WebRemoteControlStartCancelledResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "status", rename = "cancelled")]
pub struct WebRemoteControlStartCancelledResult {}

/// Kept for platform implementations that may still return the cancelled end state; the
/// current desktop start and refresh paths never produce it
/// (`WebRemoteControlStartOperationResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlStartOperationResult {
    /// Started.
    Started(Box<WebRemoteControlStartResult>),
    /// Cancelled.
    Cancelled(WebRemoteControlStartCancelledResult),
}

/// The task a phone is looking at, with its remote session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlMobileTaskViewWithSession {
    /// The task view.
    #[serde(flatten)]
    pub view: WebRemoteControlMobileTaskView,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
}

/// The state of web remote control (`WebRemoteControlStatus`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlStatus {
    /// The task view of the current bridge generation, verified by Main; not the last
    /// navigation position.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub mobile_task_view: zc_json::Maybe<WebRemoteControlMobileTaskViewWithSession>,
    /// The state.
    pub status: WebRemoteControlStatusKind,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The window control session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_control_session_id: Option<String>,
    /// The device token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_token: Option<String>,
    /// The kind of token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_kind: Option<WebRemoteControlTokenKind>,
    /// When it expires (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<f64>,
    /// Whether a phone is connected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_connected: Option<bool>,
    /// The view state of the phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_view_state: Option<WebRemoteControlMobileViewState>,
    /// The device information of the phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_device_info: Option<WebRemoteControlMobileDeviceInfo>,
    /// The QR URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qr_url: Option<String>,
    /// The connect URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_url: Option<String>,
    /// The workspace path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The task to open first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_task_id: Option<String>,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<WebRemoteControlFailure>,
}

/// A request to create a remote control session (`WebRemoteControlSessionCreateRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlSessionCreateRequest {
    /// The tunnel.
    pub tunnel_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The task to open first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_task_id: Option<String>,
}

/// The created remote control session (`WebRemoteControlSessionCreateResponse`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlSessionCreateResponse {
    /// The start result.
    #[serde(flatten)]
    pub start: WebRemoteControlStartResult,
    /// The token.
    pub token: String,
}

crate::wire_string_enum! {
    /// The state of a window session.
    pub enum WebRemoteControlWindowSessionStatus {
        /// Idle.
        Idle = "idle",
        /// Starting.
        Starting = "starting",
        /// Running.
        Running = "running",
        /// A phone is connected.
        Active = "active",
        /// Failed.
        Error = "error",
    }
}

/// A window control session (`WebRemoteControlWindowSession`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWindowSession {
    /// The window control session.
    pub window_control_session_id: String,
    /// The device token.
    pub device_token: String,
    /// The kind of token.
    pub token_kind: WebRemoteControlTokenKind,
    /// The connect URL.
    pub connect_url: String,
    /// The QR URL.
    pub qr_url: String,
    /// When it expires (milliseconds).
    pub expires_at: f64,
    /// The state.
    pub status: WebRemoteControlWindowSessionStatus,
}

/// The bootstrap result of the old web remote page (`WebRemoteControlBootstrapResult`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlBootstrapResult {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The task to open first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_task_id: Option<String>,
    /// The websocket URL.
    pub ws_url: String,
}

/// A bootstrap error (`WebRemoteControlBootstrapErrorResponse`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlBootstrapErrorResponse {
    /// The error text.
    pub error: String,
    /// Why.
    pub reason: WebRemoteControlFailureReason,
}

/// The arguments of every platform method (`WebRemoteControlPlatformMethodArgsMap`).
#[derive(Debug, Clone, PartialEq)]
pub enum WebRemoteControlPlatformMethodArgs {
    /// `isDockerAvailable` takes nothing.
    IsDockerAvailable,
    /// `listWSLDistros` takes nothing.
    ListWslDistros,
    /// `listDockerContainers` takes nothing.
    ListDockerContainers,
    /// `listSSHConfigAliases` takes nothing.
    ListSshConfigAliases,
    /// `createTempTextAttachment`.
    CreateTempTextAttachment(crate::platform::CreateTempTextAttachmentRequest),
    /// `loadMcpFromUserDirectory`.
    LoadMcpFromUserDirectory(Option<LoadCliMcpFromUserDirectoryRequest>),
    /// `saveMcpToUserDirectory`.
    SaveMcpToUserDirectory(Box<SaveCliMcpToUserDirectoryRequest>),
    /// `migrateLegacyCommonMcp`.
    MigrateLegacyCommonMcp(Option<MigrateLegacyCommonMcpRequest>),
}

/// The result of `saveMcpToUserDirectory`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlSaveMcpResult {
    /// Whether it was saved.
    pub success: bool,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The results of every platform method (`WebRemoteControlPlatformMethodResultMap`).
#[derive(Debug, Clone, PartialEq)]
pub enum WebRemoteControlPlatformMethodResult {
    /// `isDockerAvailable`.
    IsDockerAvailable(bool),
    /// `listWSLDistros`.
    ListWslDistros(Vec<crate::platform::WSLDistro>),
    /// `listDockerContainers`.
    ListDockerContainers(Vec<crate::platform::DockerContainerInfo>),
    /// `listSSHConfigAliases`.
    ListSshConfigAliases(Vec<crate::platform::SSHConfigAliasOption>),
    /// `createTempTextAttachment`.
    CreateTempTextAttachment(crate::platform::CreateTempTextAttachmentResult),
    /// `loadMcpFromUserDirectory`.
    LoadMcpFromUserDirectory(LoadCliMcpFromUserDirectoryResult),
    /// `saveMcpToUserDirectory`.
    SaveMcpToUserDirectory(WebRemoteControlSaveMcpResult),
    /// `migrateLegacyCommonMcp`.
    MigrateLegacyCommonMcp(MigrateLegacyCommonMcpResult),
}

crate::wire_string_enum! {
    /// A platform method callable through remote control (`WebRemoteControlPlatformMethod`).
    pub enum WebRemoteControlPlatformMethod {
        /// Whether Docker is available.
        IsDockerAvailable = "isDockerAvailable",
        /// List WSL distributions.
        ListWslDistros = "listWSLDistros",
        /// List Docker containers.
        ListDockerContainers = "listDockerContainers",
        /// List SSH config aliases.
        ListSshConfigAliases = "listSSHConfigAliases",
        /// Create a temporary text attachment.
        CreateTempTextAttachment = "createTempTextAttachment",
        /// Load MCP servers from the user directory.
        LoadMcpFromUserDirectory = "loadMcpFromUserDirectory",
        /// Save an MCP server to the user directory.
        SaveMcpToUserDirectory = "saveMcpToUserDirectory",
        /// Migrate the legacy common MCP servers.
        MigrateLegacyCommonMcp = "migrateLegacyCommonMcp",
    }
}

/// A platform request of the old relay (`WebRemoteControlPlatformRequest`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "platform-request", rename_all = "camelCase")]
pub struct WebRemoteControlPlatformRequest {
    /// The request.
    pub request_id: String,
    /// The method.
    pub method: WebRemoteControlPlatformMethod,
    /// The arguments of the method.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
}

/// A successful platform response of the old relay (`WebRemoteControlPlatformSuccessResponse`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "platform-response", rename_all = "camelCase")]
pub struct WebRemoteControlPlatformSuccessResponse {
    /// The request.
    pub request_id: String,
    /// The method.
    pub method: WebRemoteControlPlatformMethod,
    /// Always true.
    pub success: True,
    /// The result of the method.
    pub result: Value,
}

/// A failed platform response of the old relay (`WebRemoteControlPlatformErrorResponse`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "platform-response", rename_all = "camelCase")]
pub struct WebRemoteControlPlatformErrorResponse {
    /// The request.
    pub request_id: String,
    /// The method.
    pub method: WebRemoteControlPlatformMethod,
    /// Always false.
    pub success: False,
    /// The error text.
    pub error: String,
}

/// A platform response of the old relay (`WebRemoteControlPlatformResponse`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlPlatformResponse {
    /// Success.
    Success(WebRemoteControlPlatformSuccessResponse),
    /// Failure.
    Error(WebRemoteControlPlatformErrorResponse),
}

/// A local workspace bridge of the external relay
/// (`WebRemoteControlExternalLocalWorkspaceBridge`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlExternalLocalWorkspaceBridge {
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    /// Always `local`.
    pub kind: WebRemoteControlLocalKind,
    /// The workspace key.
    pub workspace_key: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The task to open first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_task_id: Option<String>,
}

crate::wire_string_enum! {
    /// The `local` kind literal.
    pub enum WebRemoteControlLocalKind {
        /// A local workspace.
        Local = "local",
    }
}

crate::wire_string_enum! {
    /// The `remote` kind literal.
    pub enum WebRemoteControlRemoteKind {
        /// A remote workspace.
        Remote = "remote",
    }
}

/// The capabilities of a remote bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlRemoteBridgeCapabilities {
    /// The window project directory is supported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_project_directory: Option<True>,
}

/// A remote workspace bridge of the external relay
/// (`WebRemoteControlExternalRemoteWorkspaceBridge`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlExternalRemoteWorkspaceBridge {
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    /// Always `remote`.
    pub kind: WebRemoteControlRemoteKind,
    /// The workspace key.
    pub workspace_key: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The remote session.
    pub remote_session_id: String,
    /// The task to open first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_task_id: Option<String>,
    /// The capabilities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<WebRemoteControlRemoteBridgeCapabilities>,
}

/// A workspace bridge of the external relay (`WebRemoteControlExternalWorkspaceBridge`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlExternalWorkspaceBridge {
    /// A local workspace.
    Local(WebRemoteControlExternalLocalWorkspaceBridge),
    /// A remote workspace.
    Remote(WebRemoteControlExternalRemoteWorkspaceBridge),
}

/// Asks the desktop for the bootstrap (`WebRemoteControlBootstrapRequestPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlBootstrapRequestPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcBootstrapRequestType,
    /// The request.
    pub request_id: String,
}

/// The bootstrap of the desktop (`WebRemoteControlBootstrapResponsePayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlBootstrapResponsePayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcBootstrapResponseType,
    /// The request.
    pub request_id: String,
    /// Always true.
    pub success: True,
    /// The bootstrap.
    pub result: WebRemoteControlWindowBootstrapResult,
}

/// Asks for the workspace list (`WebRemoteControlWorkspaceListRequestPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceListRequestPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcWorkspaceListRequestType,
    /// The request.
    pub request_id: String,
}

/// The workspace list (`WebRemoteControlWorkspaceListResponsePayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceListResponsePayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcWorkspaceListResponseType,
    /// The request.
    pub request_id: String,
    /// Always true.
    pub success: True,
    /// The list.
    pub result: WebRemoteControlWorkspaceListResult,
}

/// A pushed workspace list (`WebRemoteControlWorkspaceListUpdatedPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRemoteControlWorkspaceListUpdatedPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcWorkspaceListUpdatedType,
    /// The list.
    pub result: WebRemoteControlWorkspaceListResult,
}

/// The project intent of a bridge open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlBridgeProjectIntent {
    /// The project; `null` for a new draft.
    pub project_id: Option<String>,
    /// The host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    /// The draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_id: Option<String>,
    /// Whether the draft is reused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reuse_draft: Option<bool>,
}

/// Opens a workspace bridge (`WebRemoteControlWorkspaceBridgeOpenPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceBridgeOpenPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcWorkspaceBridgeOpenType,
    /// The request.
    pub request_id: String,
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    /// The workspace key.
    pub workspace_key: String,
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// The host of the task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_host_id: Option<String>,
    /// The task of the file tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_tree_task_id: Option<String>,
    /// Directory and attachment preparation are done only by the Host admission of the target
    /// window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<WebRemoteControlBridgeProjectIntent>,
}

/// A ready workspace bridge (`WebRemoteControlWorkspaceBridgeReadyPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceBridgeReadyPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcWorkspaceBridgeReadyType,
    /// The request.
    pub request_id: String,
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    /// The bridge.
    pub bridge: WebRemoteControlExternalWorkspaceBridge,
}

/// A failed workspace bridge (`WebRemoteControlWorkspaceBridgeErrorPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceBridgeErrorPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcWorkspaceBridgeErrorType,
    /// The request.
    pub request_id: String,
    /// The bridge session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_session_id: Option<String>,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    /// Why.
    pub reason: WebRemoteControlFailureReason,
    /// The error text.
    pub error: String,
}

/// Asks the desktop to reconnect a workspace (`WebRemoteControlWorkspaceReconnectRequestPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceReconnectRequestPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcWorkspaceReconnectRequestType,
    /// The request.
    pub request_id: String,
    /// The workspace key.
    pub workspace_key: String,
}

/// A successful workspace reconnect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceReconnected {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcWorkspaceReconnectResponseType,
    /// The request.
    pub request_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// Always true.
    pub success: True,
}

/// A failed workspace reconnect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceReconnectFailed {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcWorkspaceReconnectResponseType,
    /// The request.
    pub request_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// Always false.
    pub success: False,
    /// The error text.
    pub error: String,
}

/// The answer to a workspace reconnect (`WebRemoteControlWorkspaceReconnectResponsePayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlWorkspaceReconnectResponsePayload {
    /// Reconnected.
    Reconnected(WebRemoteControlWorkspaceReconnected),
    /// Failed.
    Failed(WebRemoteControlWorkspaceReconnectFailed),
}

/// The view state of the phone (`WebRemoteControlMobileViewStatePayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlMobileViewStatePayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcMobileViewStateUpdateType,
    /// The view state.
    pub view_state: WebRemoteControlMobileViewState,
    /// The device information.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_info: Option<WebRemoteControlMobileDeviceInfo>,
}

/// The task a phone looks at (`WebRemoteControlMobileTaskView`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlMobileTaskView {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The task.
    pub task_id: String,
}

/// The task view of the phone changed (`WebRemoteControlMobileTaskViewUpdatePayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlMobileTaskViewUpdatePayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcMobileTaskViewUpdateType,
    /// The epoch of the view stream.
    pub epoch: String,
    /// The sequence number.
    pub seq: u64,
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The view; `null` when no task is shown.
    pub view: Option<WebRemoteControlMobileTaskView>,
}

/// Asks for the task view of the phone (`WebRemoteControlMobileTaskViewRequestPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlMobileTaskViewRequestPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcMobileTaskViewRequestType,
    /// The epoch of the view stream.
    pub epoch: String,
}

/// A platform request through the relay (`WebRemoteControlPlatformRequestPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlPlatformRequestPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcPlatformRequestType,
    /// The request.
    pub request_id: String,
    /// The method.
    pub method: WebRemoteControlPlatformMethod,
    /// The arguments of the method.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
}

/// A successful platform response through the relay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlPlatformSuccessPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcPlatformResponseType,
    /// The request.
    pub request_id: String,
    /// The method.
    pub method: WebRemoteControlPlatformMethod,
    /// Always true.
    pub success: True,
    /// The result of the method.
    pub result: Value,
}

/// A failed platform response through the relay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlPlatformErrorPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcPlatformResponseType,
    /// The request.
    pub request_id: String,
    /// The method.
    pub method: WebRemoteControlPlatformMethod,
    /// Always false.
    pub success: False,
    /// The error text.
    pub error: String,
}

/// A platform response through the relay (`WebRemoteControlPlatformResponsePayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlPlatformResponsePayload {
    /// Success.
    Success(WebRemoteControlPlatformSuccessPayload),
    /// Failure.
    Error(WebRemoteControlPlatformErrorPayload),
}

/// Deprecated: only for legacy adapter unit tests and migration; the production parser rejects
/// it since 04D-3 (`WebRemoteControlRpcFramePayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlRpcFramePayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcRpcFrameType,
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    /// The sequence number.
    pub seq: u64,
    /// The frame in base64.
    pub data_base64: String,
}

crate::wire_string_enum! {
    /// Why a bridge degraded.
    pub enum WebRemoteControlBridgeDegradedReason {
        /// The RPC transport faulted.
        RpcTransportFault = "rpc-transport-fault",
        /// An RPC frame is missing.
        RpcFrameGap = "rpc-frame-gap",
        /// The buffer overflowed.
        BufferOverflow = "buffer-overflow",
        /// The buffer timed out.
        BufferTimeout = "buffer-timeout",
        /// The source session was replaced.
        SourceSessionReplaced = "source-session-replaced",
    }
}

/// A degraded bridge (`WebRemoteControlBridgeDegradedPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlBridgeDegradedPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcBridgeDegradedType,
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_generation: Option<u64>,
    /// The recovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_id: Option<String>,
    /// Why.
    pub reason: WebRemoteControlBridgeDegradedReason,
    /// The sequence number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    /// The expected sequence number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_seq: Option<u64>,
    /// Frames dropped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped_count: Option<u64>,
}

/// An application error (`WebRemoteControlAppErrorPayload`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlAppErrorPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcAppErrorType,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The bridge session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_session_id: Option<String>,
    /// Why.
    pub reason: WebRemoteControlFailureReason,
    /// The error text.
    pub error: String,
}

crate::wire_string_enum! {
    /// The event of a mobile diagnostic (`WebRemoteControlMobileDiagnosticEvent`).
    pub enum WebRemoteControlMobileDiagnosticEvent {
        /// A state transition.
        StateTransition = "state-transition",
        /// The socket closed.
        SocketClose = "socket-close",
        /// The socket failed.
        SocketError = "socket-error",
        /// Recovery started.
        RecoverStart = "recover-start",
        /// Recovery was scheduled.
        RecoverScheduled = "recover-scheduled",
        /// The pairing state.
        PairStatus = "pair-status",
        /// A failure.
        Failure = "failure",
    }
}

/// A low-frequency diagnostic of the phone (`WebRemoteControlMobileDiagnosticPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlMobileDiagnosticPayload {
    /// `zcode_type`.
    #[serde(rename = "zcode_type")]
    pub zcode_type: WrcMobileDiagnosticType,
    /// The event.
    pub event: WebRemoteControlMobileDiagnosticEvent,
    /// When it happened (milliseconds).
    pub timestamp: f64,
    /// The state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The previous state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_state: Option<String>,
    /// The pairing state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_status: Option<WebRemoteControlRelayPairStatus>,
    /// The close code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_code: Option<u16>,
    /// The close reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_reason: Option<String>,
    /// Whether the close was clean.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was_clean: Option<bool>,
    /// Whether the phone was paired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was_paired: Option<bool>,
    /// The failure reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<WebRemoteControlFailureReason>,
    /// The failure message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_message: Option<String>,
    /// The page visibility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility_state: Option<String>,
    /// Whether the phone is online.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
    /// How long the page was hidden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_duration_ms: Option<f64>,
}

/// A payload of the remote control application protocol (`WebRemoteControlAppPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlAppPayload {
    /// Bootstrap request.
    BootstrapRequest(WebRemoteControlBootstrapRequestPayload),
    /// Bootstrap response.
    BootstrapResponse(Box<WebRemoteControlBootstrapResponsePayload>),
    /// Workspace list request.
    WorkspaceListRequest(WebRemoteControlWorkspaceListRequestPayload),
    /// Workspace list response.
    WorkspaceListResponse(Box<WebRemoteControlWorkspaceListResponsePayload>),
    /// Pushed workspace list.
    WorkspaceListUpdated(Box<WebRemoteControlWorkspaceListUpdatedPayload>),
    /// Bridge open.
    WorkspaceBridgeOpen(WebRemoteControlWorkspaceBridgeOpenPayload),
    /// Bridge ready.
    WorkspaceBridgeReady(WebRemoteControlWorkspaceBridgeReadyPayload),
    /// Bridge error.
    WorkspaceBridgeError(WebRemoteControlWorkspaceBridgeErrorPayload),
    /// Reconnect request.
    WorkspaceReconnectRequest(WebRemoteControlWorkspaceReconnectRequestPayload),
    /// Reconnect response.
    WorkspaceReconnectResponse(WebRemoteControlWorkspaceReconnectResponsePayload),
    /// Mobile view state.
    MobileViewState(Box<WebRemoteControlMobileViewStatePayload>),
    /// Mobile task view update.
    MobileTaskViewUpdate(WebRemoteControlMobileTaskViewUpdatePayload),
    /// Mobile task view request.
    MobileTaskViewRequest(WebRemoteControlMobileTaskViewRequestPayload),
    /// Platform request.
    PlatformRequest(WebRemoteControlPlatformRequestPayload),
    /// Platform response.
    PlatformResponse(WebRemoteControlPlatformResponsePayload),
    /// RPC transport.
    RpcTransport(WebRemoteControlRpcTransportPayload),
    /// Bridge degraded.
    BridgeDegraded(WebRemoteControlBridgeDegradedPayload),
    /// Application error.
    AppError(WebRemoteControlAppErrorPayload),
    /// Mobile diagnostic.
    MobileDiagnostic(Box<WebRemoteControlMobileDiagnosticPayload>),
}

crate::wire_string_enum! {
    /// The kind of a workspace.
    pub enum WebRemoteControlWorkspaceKind {
        /// Local.
        Local = "local",
        /// Remote.
        Remote = "remote",
    }
}

crate::wire_string_enum! {
    /// The connection state of a remote workspace.
    pub enum WebRemoteControlWorkspaceConnectionState {
        /// Connected.
        Connected = "connected",
        /// Disconnected.
        Disconnected = "disconnected",
        /// Reconnecting.
        Reconnecting = "reconnecting",
    }
}

/// A workspace a phone can open (`WebRemoteControlWorkspaceTarget`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceTarget {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The label.
    pub label: String,
    /// The purpose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_purpose: Option<WorkspacePurpose>,
    /// Local or remote.
    pub kind: WebRemoteControlWorkspaceKind,
    /// The connection state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_state: Option<WebRemoteControlWorkspaceConnectionState>,
    /// The last connection error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connection_error: Option<String>,
}

/// A workspace reconnect request (`WebRemoteControlReconnectWorkspaceRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlReconnectWorkspaceRequest {
    /// The request.
    pub request_id: String,
    /// The workspace key.
    pub workspace_key: String,
}

/// A successful workspace reconnect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlReconnectWorkspaceSuccess {
    /// The request.
    pub request_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// Always true.
    pub success: True,
}

/// A failed workspace reconnect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlReconnectWorkspaceFailure {
    /// The request.
    pub request_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// Always false.
    pub success: False,
    /// The error text.
    pub error: String,
}

/// The result of a workspace reconnect (`WebRemoteControlReconnectWorkspaceResult`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlReconnectWorkspaceResult {
    /// Reconnected.
    Success(WebRemoteControlReconnectWorkspaceSuccess),
    /// Failed.
    Failure(WebRemoteControlReconnectWorkspaceFailure),
}

crate::wire_string_enum! {
    /// The display state of a task (`WebRemoteControlTaskDisplayStatus`).
    pub enum WebRemoteControlTaskDisplayStatus {
        /// Idle.
        Idle = "idle",
        /// Running.
        Running = "running",
        /// Completed.
        Completed = "completed",
        /// Failed.
        Error = "error",
    }
}

/// A task a phone can open (`WebRemoteControlTaskTarget`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlTaskTarget {
    /// The authoritative Host address provided by the project directory; when a legacy list
    /// lacks it the original navigation admission stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    /// The task.
    pub task_id: String,
    /// The title.
    pub title: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The workspace label.
    pub workspace_label: String,
    /// Local or remote.
    pub workspace_kind: WebRemoteControlWorkspaceKind,
    /// When it was created (milliseconds).
    pub created_at: f64,
    /// When it changed (milliseconds).
    pub updated_at: f64,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ZCodeProvider>,
    /// When it became unread (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread_at: Option<f64>,
    /// The display state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_status: Option<WebRemoteControlTaskDisplayStatus>,
    /// The session holds background work (dynamic workflow run / background bash / detached
    /// subagent). Only used for the running tier of list sorting, never the displayStatus
    /// icon; absent means false and old desktop snapshots still parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_background_work: Option<bool>,
    /// The workflow run summary (docs/dynamic-workflow/presentation.md "The sidebar run
    /// line"): the phone row draws the same run line under the title as the desktop. Drawing
    /// only, no sorting or state pill; absent without runs, and old desktop snapshots still
    /// parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_activity: Option<SessionWorkflowActivity>,
    /// Whether it is pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// Whether it is archived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
}

/// The workspace list of a phone (`WebRemoteControlWorkspaceListResult`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceListResult {
    /// The workspaces.
    pub workspaces: Vec<WebRemoteControlWorkspaceTarget>,
    /// The tasks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Vec<WebRemoteControlTaskTarget>>,
    /// The active workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_workspace_key: Option<String>,
    /// The active task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_task_id: Option<String>,
}

crate::wire_string_enum! {
    /// Where a phone navigates after a switch (`WebRemoteControlMobileNavigationIntent`).
    pub enum WebRemoteControlMobileNavigationIntent {
        /// The chat.
        Chat = "chat",
    }
}

/// The options of a workspace switch (`WebRemoteControlWorkspaceSwitchOptions`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWorkspaceSwitchOptions {
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// The host of the task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_host_id: Option<String>,
    /// The task of the file tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_tree_task_id: Option<String>,
    /// Whether the file manager opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_file_manager: Option<bool>,
    /// Where the phone navigates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_navigation_intent: Option<WebRemoteControlMobileNavigationIntent>,
    /// Only used by the phone task home: once the target bridge is up, only the unread mark of
    /// this snapshot is cleared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark_task_read_expected_unread_at: Option<f64>,
}

/// The result of a workspace switch (`WebRemoteControlWorkspaceSwitchResult`).
pub type WebRemoteControlWorkspaceSwitchResult = WebRemoteControlSessionCreateResponse;

/// The view state of a phone (`WebRemoteControlMobileViewState`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlMobileViewState {
    /// The active workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_workspace_key: Option<String>,
    /// The active task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_task_id: Option<String>,
    /// When it changed (milliseconds).
    pub updated_at: f64,
}

/// A local workspace bridge of the old relay (`WebRemoteControlLocalWorkspaceBridge`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlLocalWorkspaceBridge {
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge token.
    pub bridge_token: String,
    /// Always `local`.
    pub kind: WebRemoteControlLocalKind,
    /// The workspace key.
    pub workspace_key: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The task to open first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_task_id: Option<String>,
    /// The websocket URL.
    pub ws_url: String,
}

/// A remote workspace bridge of the old relay (`WebRemoteControlRemoteWorkspaceBridge`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlRemoteWorkspaceBridge {
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge token.
    pub bridge_token: String,
    /// Always `remote`.
    pub kind: WebRemoteControlRemoteKind,
    /// The workspace key.
    pub workspace_key: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The remote session.
    pub remote_session_id: String,
    /// The task to open first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_task_id: Option<String>,
    /// The websocket URL.
    pub ws_url: String,
}

/// A workspace bridge of the old relay (`WebRemoteControlWorkspaceBridge`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlWorkspaceBridge {
    /// A local workspace.
    Local(WebRemoteControlLocalWorkspaceBridge),
    /// A remote workspace.
    Remote(WebRemoteControlRemoteWorkspaceBridge),
}

/// The bootstrap of a window control session (`WebRemoteControlWindowBootstrapResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlWindowBootstrapResult {
    /// The epoch of the mobile task view stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_task_view_epoch: Option<String>,
    /// The window control session.
    pub window_control_session_id: String,
    /// The actual version of the connected desktop; an older desktop leaves it out and the
    /// phone keeps its original URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_app_version: Option<String>,
    /// The workspaces.
    pub workspaces: Vec<WebRemoteControlWorkspaceTarget>,
    /// The legacy bootstrap may carry tasks; the new project UI reads them from the Host
    /// directory and makes no task copy on the Main side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Vec<WebRemoteControlTaskTarget>>,
    /// The initial view state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_view_state: Option<WebRemoteControlMobileViewState>,
    /// The view state of the phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_view_state: Option<WebRemoteControlMobileViewState>,
}

/// A window control session became ready (`WebRemoteControlWindowControlReadyEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "window-control-ready",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWindowControlReadyEvent {
    /// The window control session.
    pub window_control_session_id: String,
    /// The mobile connection.
    pub mobile_connection_id: String,
    /// When it expires (milliseconds).
    pub expires_at: f64,
}

/// The isolation key of a workspace: the identity when it is not blank, else the path.
pub fn resolve_web_remote_control_workspace_key(
    workspace_path: &str,
    workspace_identity: Option<&str>,
) -> String {
    match workspace_identity.map(js_trim) {
        Some(identity) if !identity.is_empty() => identity.to_string(),
        _ => workspace_path.to_string(),
    }
}

fn workspace_key(workspace: &WebRemoteControlWorkspaceTarget) -> String {
    resolve_web_remote_control_workspace_key(
        &workspace.workspace_path,
        workspace.workspace_identity.as_deref(),
    )
}

fn is_web_remote_control_bridgeable_workspace_target(
    workspace: &WebRemoteControlWorkspaceTarget,
) -> bool {
    let filled = |value: &Option<String>| value.as_deref().is_some_and(|text| !text.is_empty());
    workspace.kind != WebRemoteControlWorkspaceKind::Remote
        || (filled(&workspace.workspace_identity) && filled(&workspace.remote_session_id))
}

/// The input of [`resolve_web_remote_control_initial_workspace_selection`].
#[derive(Debug, Clone, Copy)]
pub struct WebRemoteControlInitialWorkspaceSelectionInput<'a> {
    /// The workspaces.
    pub workspaces: &'a [WebRemoteControlWorkspaceTarget],
    /// The view state of the phone.
    pub mobile_view_state: Option<&'a WebRemoteControlMobileViewState>,
    /// The initial view state of the desktop.
    pub initial_view_state: Option<&'a WebRemoteControlMobileViewState>,
}

/// The workspace a phone opens first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebRemoteControlInitialWorkspaceSelection {
    /// The workspace key.
    pub workspace_key: String,
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// Whether a bridge can be opened to it.
    pub can_bridge: bool,
}

/// Chooses the workspace a phone opens first: the selected view state when its workspace can
/// be bridged, else the first bridgeable workspace, else (home-only reconnect) the selected or
/// first disconnected workspace.
pub fn resolve_web_remote_control_initial_workspace_selection(
    input: WebRemoteControlInitialWorkspaceSelectionInput<'_>,
) -> Option<WebRemoteControlInitialWorkspaceSelection> {
    let bridgeable: Vec<&WebRemoteControlWorkspaceTarget> = input
        .workspaces
        .iter()
        .filter(|workspace| is_web_remote_control_bridgeable_workspace_target(workspace))
        .collect();
    let workspace_keys: Vec<String> = bridgeable.iter().map(|w| workspace_key(w)).collect();
    let all_workspace_keys: Vec<String> = input.workspaces.iter().map(workspace_key).collect();
    let selected_view_state = input.mobile_view_state.or(input.initial_view_state);
    let selected_workspace_key = selected_view_state
        .and_then(|state| state.active_workspace_key.as_deref())
        .filter(|key| !key.is_empty());
    let selected_task_id = selected_view_state
        .and_then(|state| state.active_task_id.clone())
        .filter(|id| !id.is_empty());

    if let Some(key) = selected_workspace_key
        && workspace_keys.iter().any(|candidate| candidate == key)
    {
        return Some(WebRemoteControlInitialWorkspaceSelection {
            workspace_key: key.to_string(),
            task_id: selected_task_id,
            can_bridge: true,
        });
    }

    // Bug fix: the phone list shows disconnected SSH workspaces, but they have no
    // remoteSessionId and cannot be the initial bridge target. Otherwise, before the reconnect
    // state syncs, the phone keeps entering the "not connected yet" error page.
    let Some(first_workspace) = bridgeable.first() else {
        if let Some(key) = selected_workspace_key
            && all_workspace_keys.iter().any(|candidate| candidate == key)
        {
            return Some(WebRemoteControlInitialWorkspaceSelection {
                workspace_key: key.to_string(),
                task_id: selected_task_id,
                can_bridge: false,
            });
        }
        let first_disconnected_workspace = input.workspaces.first()?;
        return Some(WebRemoteControlInitialWorkspaceSelection {
            workspace_key: workspace_key(first_disconnected_workspace),
            task_id: None,
            can_bridge: false,
        });
    };

    Some(WebRemoteControlInitialWorkspaceSelection {
        workspace_key: workspace_key(first_workspace),
        task_id: None,
        can_bridge: true,
    })
}

/// Asks for the workspace list (`WebRemoteControlWorkspaceListRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "workspace-list-request",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWorkspaceListRequest {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
}

/// Asks to switch the workspace (`WebRemoteControlWorkspaceSwitchRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "workspace-switch-request",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWorkspaceSwitchRequest {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

/// The workspace list (`WebRemoteControlWorkspaceListSuccessResponse`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "workspace-list-response",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWorkspaceListSuccessResponse {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// Always true.
    pub success: True,
    /// The list.
    pub result: WebRemoteControlWorkspaceListResult,
}

/// The switched workspace (`WebRemoteControlWorkspaceSwitchSuccessResponse`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "workspace-switch-response",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWorkspaceSwitchSuccessResponse {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// Always true.
    pub success: True,
    /// The new session.
    pub result: WebRemoteControlWorkspaceSwitchResult,
}

/// A failed workspace list (`WebRemoteControlWorkspaceListErrorResponse`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "workspace-list-response",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWorkspaceListErrorResponse {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// Always false.
    pub success: False,
    /// The error text.
    pub error: String,
}

/// A failed workspace switch (`WebRemoteControlWorkspaceSwitchErrorResponse`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "workspace-switch-response",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWorkspaceSwitchErrorResponse {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// Always false.
    pub success: False,
    /// The error text.
    pub error: String,
}

/// A workspace control request (`WebRemoteControlWorkspaceControlRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlWorkspaceControlRequest {
    /// List.
    List(WebRemoteControlWorkspaceListRequest),
    /// Switch.
    Switch(WebRemoteControlWorkspaceSwitchRequest),
}

/// A workspace control response (`WebRemoteControlWorkspaceControlResponse`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlWorkspaceControlResponse {
    /// The list.
    ListSuccess(WebRemoteControlWorkspaceListSuccessResponse),
    /// The switch.
    SwitchSuccess(Box<WebRemoteControlWorkspaceSwitchSuccessResponse>),
    /// A failed list.
    ListError(WebRemoteControlWorkspaceListErrorResponse),
    /// A failed switch.
    SwitchError(WebRemoteControlWorkspaceSwitchErrorResponse),
}

/// Asks for the bootstrap of a window (`WebRemoteControlWindowBootstrapRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "window-bootstrap-request",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWindowBootstrapRequest {
    /// The request.
    pub request_id: String,
    /// The window control session.
    pub window_control_session_id: String,
}

/// The bootstrap of a window (`WebRemoteControlWindowBootstrapSuccessResponse`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "window-bootstrap-response",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWindowBootstrapSuccessResponse {
    /// The request.
    pub request_id: String,
    /// The window control session.
    pub window_control_session_id: String,
    /// Always true.
    pub success: True,
    /// The bootstrap.
    pub result: WebRemoteControlWindowBootstrapResult,
}

/// A failed window bootstrap (`WebRemoteControlWindowBootstrapErrorResponse`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "window-bootstrap-response",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWindowBootstrapErrorResponse {
    /// The request.
    pub request_id: String,
    /// The window control session.
    pub window_control_session_id: String,
    /// Always false.
    pub success: False,
    /// The error text.
    pub error: String,
}

/// Asks for a workspace bridge (`WebRemoteControlWorkspaceBridgeRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "workspace-bridge-request",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWorkspaceBridgeRequest {
    /// The request.
    pub request_id: String,
    /// The window control session.
    pub window_control_session_id: String,
    /// The bridge session.
    pub bridge_session_id: String,
    /// The bridge token.
    pub bridge_token: String,
    /// The workspace key.
    pub workspace_key: String,
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

/// The workspace bridge (`WebRemoteControlWorkspaceBridgeSuccessResponse`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "workspace-bridge-response",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWorkspaceBridgeSuccessResponse {
    /// The request.
    pub request_id: String,
    /// The window control session.
    pub window_control_session_id: String,
    /// Always true.
    pub success: True,
    /// The bridge.
    pub bridge: WebRemoteControlWorkspaceBridge,
}

/// A failed workspace bridge (`WebRemoteControlWorkspaceBridgeErrorResponse`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "workspace-bridge-response",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlWorkspaceBridgeErrorResponse {
    /// The request.
    pub request_id: String,
    /// The window control session.
    pub window_control_session_id: String,
    /// Always false.
    pub success: False,
    /// The error text.
    pub error: String,
}

/// The view state of the phone changed (`WebRemoteControlMobileViewStateUpdate`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "mobile-view-state-update",
    rename_all = "camelCase"
)]
pub struct WebRemoteControlMobileViewStateUpdate {
    /// The window control session.
    pub window_control_session_id: String,
    /// The view state.
    pub view_state: WebRemoteControlMobileViewState,
    /// The device information.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_info: Option<WebRemoteControlMobileDeviceInfo>,
}

/// A window control request (`WebRemoteControlWindowControlRequest`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlWindowControlRequest {
    /// Bootstrap.
    Bootstrap(WebRemoteControlWindowBootstrapRequest),
    /// Bridge.
    WorkspaceBridge(WebRemoteControlWorkspaceBridgeRequest),
    /// View state.
    MobileViewState(Box<WebRemoteControlMobileViewStateUpdate>),
}

/// A window control response (`WebRemoteControlWindowControlResponse`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebRemoteControlWindowControlResponse {
    /// The bootstrap.
    BootstrapSuccess(Box<WebRemoteControlWindowBootstrapSuccessResponse>),
    /// A failed bootstrap.
    BootstrapError(WebRemoteControlWindowBootstrapErrorResponse),
    /// The bridge.
    WorkspaceBridgeSuccess(WebRemoteControlWorkspaceBridgeSuccessResponse),
    /// A failed bridge.
    WorkspaceBridgeError(WebRemoteControlWorkspaceBridgeErrorResponse),
}

/// A tunnel event of the desktop relay control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum RelayDesktopTunnelEvent {
    /// The tunnel registered.
    #[serde(rename = "tunnel-registered")]
    TunnelRegistered {
        /// The tunnel.
        tunnel_id: String,
    },
    /// The window control registered.
    #[serde(rename = "window-control-registered")]
    WindowControlRegistered {
        /// The tunnel.
        tunnel_id: String,
    },
    /// A remote control session was requested.
    #[serde(rename = "web-remote-control-session-request")]
    WebRemoteControlSessionRequest {
        /// The session.
        session_id: String,
    },
    /// A phone connected.
    #[serde(rename = "mobile-connected")]
    MobileConnected {
        /// The window control session.
        window_control_session_id: String,
    },
    /// A phone disconnected.
    #[serde(rename = "mobile-disconnected")]
    MobileDisconnected {
        /// The window control session.
        window_control_session_id: String,
    },
}

/// An event of the desktop relay control channel (`RelayDesktopControlEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RelayDesktopControlEvent {
    /// A tunnel event.
    Tunnel(RelayDesktopTunnelEvent),
    /// A platform request.
    PlatformRequest(WebRemoteControlPlatformRequest),
    /// A platform response.
    PlatformResponse(WebRemoteControlPlatformResponse),
    /// A workspace control request.
    WorkspaceControlRequest(WebRemoteControlWorkspaceControlRequest),
    /// A workspace control response.
    WorkspaceControlResponse(Box<WebRemoteControlWorkspaceControlResponse>),
    /// A window control request.
    WindowControlRequest(Box<WebRemoteControlWindowControlRequest>),
    /// A window control response.
    WindowControlResponse(Box<WebRemoteControlWindowControlResponse>),
}

crate::wire_string_enum! {
    /// The sign-in state.
    pub enum WebRemoteControlAuthState {
        /// Signed in.
        SignedIn = "signed-in",
        /// Signed out.
        SignedOut = "signed-out",
    }
}

/// Renderer to Main: a change of the OAuth session, without credentials
/// (`WebRemoteControlAuthStateChange`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRemoteControlAuthStateChange {
    /// The new state.
    pub state: WebRemoteControlAuthState,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn local(path: &str) -> WebRemoteControlWorkspaceTarget {
        WebRemoteControlWorkspaceTarget {
            workspace_path: path.to_string(),
            workspace_identity: None,
            remote_session_id: None,
            label: path.to_string(),
            workspace_purpose: None,
            kind: WebRemoteControlWorkspaceKind::Local,
            connection_state: None,
            last_connection_error: None,
        }
    }

    fn disconnected_remote() -> WebRemoteControlWorkspaceTarget {
        WebRemoteControlWorkspaceTarget {
            workspace_identity: Some("ssh://dev/remote/app".to_string()),
            kind: WebRemoteControlWorkspaceKind::Remote,
            connection_state: Some(WebRemoteControlWorkspaceConnectionState::Disconnected),
            ..local("/remote/app")
        }
    }

    fn view(key: &str, task: &str, at: f64) -> WebRemoteControlMobileViewState {
        WebRemoteControlMobileViewState {
            active_workspace_key: Some(key.to_string()),
            active_task_id: Some(task.to_string()),
            updated_at: at,
        }
    }

    fn select(
        workspaces: &[WebRemoteControlWorkspaceTarget],
        mobile: Option<&WebRemoteControlMobileViewState>,
        initial: Option<&WebRemoteControlMobileViewState>,
    ) -> Value {
        serde_json::to_value(resolve_web_remote_control_initial_workspace_selection(
            WebRemoteControlInitialWorkspaceSelectionInput {
                workspaces,
                mobile_view_state: mobile,
                initial_view_state: initial,
            },
        ))
        .expect("serialises")
    }

    #[test]
    fn workspace_keys_prefer_the_identity() {
        assert_eq!(
            resolve_web_remote_control_workspace_key(
                "/workspace/app",
                Some("ssh://dev.example.com/workspace/app")
            ),
            "ssh://dev.example.com/workspace/app"
        );
        assert_eq!(
            resolve_web_remote_control_workspace_key("/workspace/app", Some("   ")),
            "/workspace/app"
        );
    }

    /// The refusal of a base URL names it without a password and without the content of its query,
    /// in its text and in its debug text. The failure says what leaked, never the text.
    #[test]
    fn the_refusal_of_a_base_url_names_no_password_and_no_query() {
        let refused =
            build_web_remote_control_external_qr_url(&BuildWebRemoteControlExternalQrUrlOptions {
                // Without a scheme: what this builder refuses.
                base_url: "//someone:hidden-word@relay.test/remote?key=hidden-query".to_string(),
                params: WebRemoteControlExternalQrParams {
                    device_sid: None,
                    device_mid: None,
                    device_name: None,
                    app_version: None,
                },
            })
            .err();
        let Some(error) = refused else {
            panic!("the address is refused");
        };
        let mut leaks = Vec::new();
        for (kind, text) in [
            ("text", error.to_string()),
            ("debug text", format!("{error:?}")),
        ] {
            for (what, secret) in [
                ("the user name", "someone"),
                ("the password", "hidden-word"),
                ("the query", "hidden-query"),
            ] {
                if text.contains(secret) {
                    leaks.push(format!("the {kind} holds {what}"));
                }
            }
        }
        assert!(leaks.is_empty(), "{}", leaks.join("; "));
    }

    #[test]
    fn qr_urls_follow_the_reference() {
        let url =
            build_web_remote_control_external_qr_url(&BuildWebRemoteControlExternalQrUrlOptions {
                base_url: "https://zcode.z.ai/remote".to_string(),
                params: WebRemoteControlExternalQrParams {
                    device_sid: Some("sid-1".to_string()),
                    device_mid: Some("mid-1".to_string()),
                    device_name: Some("MacBook".to_string()),
                    app_version: Some("1.5.0".to_string()),
                },
            });
        assert_eq!(
            url.as_deref().ok(),
            Some("https://zcode.z.ai/remote?sid=sid-1&mid=mid-1&name=MacBook&app_version=1.5.0")
        );
        let params = parse_search_params("sid=sid-1&mid=mid-1&theme=light");
        assert_eq!(
            parse_web_remote_control_external_qr_params(&params),
            Some(WebRemoteControlExternalQrParams {
                device_sid: Some("sid-1".to_string()),
                device_mid: Some("mid-1".to_string()),
                device_name: None,
                app_version: None,
            })
        );
        assert_eq!(
            parse_web_remote_control_external_qr_params(&parse_search_params("sid=a&t=1")),
            None
        );
    }

    #[test]
    fn route_paths_follow_the_reference() {
        assert_eq!(
            resolve_web_remote_control_route_path_from_base_url("/remote/v4/"),
            "/remote/v4"
        );
        assert_eq!(
            resolve_web_remote_control_route_path_from_base_url("/"),
            "/remote"
        );
        assert!(matches_web_remote_control_route_path("/remote", "/remote"));
        assert!(matches_web_remote_control_route_path("/remote/", "/remote"));
        assert!(!matches_web_remote_control_route_path(
            "/remote/favicon.ico",
            "/remote"
        ));
        assert_eq!(
            resolve_web_remote_control_failure_reason_from_close_code(
                WEB_REMOTE_CONTROL_CLOSE_CODES.invalid_mobile_connection
            ),
            Some(WebRemoteControlFailureReason::InvalidMobileConnection)
        );
        assert_eq!(
            resolve_web_remote_control_failure_reason_from_close_code(1000),
            None
        );
    }

    #[test]
    fn initial_selection_follows_the_reference() {
        let workspaces = [local("/tmp/first"), local("/tmp/second")];
        let mobile = view("/tmp/second", "mobile-task", 2.0);
        let initial = view("/tmp/first", "desktop-task", 1.0);
        assert_eq!(
            select(&workspaces, Some(&mobile), Some(&initial)),
            json!({"workspaceKey": "/tmp/second", "taskId": "mobile-task", "canBridge": true})
        );
        assert_eq!(
            select(&workspaces, None, Some(&initial)),
            json!({"workspaceKey": "/tmp/first", "taskId": "desktop-task", "canBridge": true})
        );
        let missing = view("/tmp/missing", "missing-task", 1.0);
        assert_eq!(
            select(&workspaces, None, Some(&missing)),
            json!({"workspaceKey": "/tmp/first", "canBridge": true})
        );
        let remote_view = view("ssh://dev/remote/app", "remote-task", 2.0);
        assert_eq!(
            select(
                &[disconnected_remote(), local("/local/app")],
                Some(&remote_view),
                None
            ),
            json!({"workspaceKey": "/local/app", "canBridge": true})
        );
        assert_eq!(
            select(&[disconnected_remote()], Some(&remote_view), None),
            json!({"workspaceKey": "ssh://dev/remote/app", "taskId": "remote-task", "canBridge": false})
        );
        assert_eq!(select(&[], None, None), Value::Null);
    }

    #[test]
    fn tagged_messages_check_their_literals() {
        let request: WebRemoteControlWorkspaceReconnectResponsePayload =
            serde_json::from_value(json!({
                "zcode_type": "workspace-reconnect-response", "requestId": "r",
                "workspaceKey": "k", "success": false, "error": "e"
            }))
            .expect("a failed reconnect");
        assert!(matches!(
            request,
            WebRemoteControlWorkspaceReconnectResponsePayload::Failed(_)
        ));
        assert!(
            serde_json::from_value::<WebRemoteControlBootstrapRequestPayload>(json!({
                "zcode_type": "workspace-list-request", "requestId": "r"
            }))
            .is_err()
        );
        assert!(is_web_remote_control_theme_seed(&json!("zai-dark")));
        assert!(!is_web_remote_control_theme_seed(&json!("blue")));
    }
}
