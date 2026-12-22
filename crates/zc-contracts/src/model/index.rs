//! Port of `apps/zcode-cli/packages/contracts/src/model/index.ts`: the provider-neutral model
//! protocol (ids, request and result shapes, stream events, network status events, usage
//! arithmetic, admission and status sink ports) and the JSON Schemas of serialized requests.
//!
//! Differences from the TypeScript:
//! - `ModelProviderId` and `ModelId` are `String` aliases (lanes/o4/API.md section 1).
//! - `ModelToolSideEffectScope` is an alias of `crate::tools::contract::ToolSideEffectScope`: the
//!   two TS unions have the same members.
//! - Content block structs do not hold their `type`; it is the tag of `ModelMessageContentBlock`.
//! - Each network status event is one struct with the shared fields flattened in
//!   (`ModelNetworkStatusBase`); `ModelNetworkStatusEvent` is tagged by `type` and is written
//!   with the keys in the order of the original's construction sites (reading accepts any).
//! - Runtime-only request fields (status sink, admission port, abort signal, trace context) are
//!   `#[serde(skip)]`, as the TS comments say they are never serialized.
//! - `AbortSignal` fields are `zc_rt::CancelToken`.
//! - The JSON Schema constants are functions.

use std::fmt;
use std::sync::Arc;

use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value, json};
use zc_json::number::is_js_whitespace;
use zc_rt::CancelToken;

use crate::events::session_events::js_number_opt;
use crate::interfaces::session_port::PortError;
use crate::interfaces::shared::{QueryId, SessionId, TraceId, TurnId};
use crate::telemetry::index::{
    ModelApiCallObservation, ModelApiErrorPhase, ResolvedModelApiCallObservation,
};
use crate::tools::contract::{
    ProviderNativeToolSpec, ToolExecutionMode, ToolPermissionSpec, ToolResultBudget,
};
use crate::tools::tool_search::ModelToolReferenceContentBlock;
use crate::tracing::tracer::TraceContext;

#[allow(unused_imports)] // empty until model/content_protection.rs is ported (no lane yet)
pub use super::content_protection::*;
pub use super::image_media::*;
pub use super::invocation_context::*;
pub use super::model::*;

/// A JSON Schema object (`JsonSchema`).
pub type JsonSchema = Map<String, Value>;

/// A model provider id (`ModelProviderId`, a branded string in TS).
pub type ModelProviderId = String;
/// A model id (`ModelId`, a branded string in TS).
pub type ModelId = String;

/// The coarse host session class of a model request (`ModelRequestSessionType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelRequestSessionType {
    /// The main session.
    #[serde(rename = "main")]
    Main,
    /// Anything else.
    #[serde(rename = "other")]
    Other,
    /// A selection side chat.
    #[serde(rename = "side_chat")]
    SideChat,
    /// A subagent.
    #[serde(rename = "subagent")]
    Subagent,
}

/// The retry budget class of a model request (runtime only, `ModelRetryBudget`).
/// - `default`: the maxAttempts the adapter resolved at construction (10 retries by default).
/// - `unbounded`: **transient** failures retry without limit (same backoff curve, capped at 60 s,
///   then probing forever); permanent failures still throw at once. Used by workflow actors
///   (taskType workflow_child / nested_workflow_child): a model error is never a workflow error,
///   and the only exit is a user cancel.
/// - `single-attempt`: maxAttempts is 1 for this request; transient failures are not retried and
///   the first failure is thrown. Used by execution-scoped selections that declare a
///   selectionFallback (such as a Highspeed card): core falls back to the session model and
///   continues the turn, and ten adapter retries would only delay the downgrade by minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelRetryBudget {
    /// The adapter's default.
    #[serde(rename = "default")]
    Default,
    /// Unbounded transient retries.
    #[serde(rename = "unbounded")]
    Unbounded,
    /// One attempt.
    #[serde(rename = "single-attempt")]
    SingleAttempt,
}

/// The admission ticket of one request attempt (runtime only, `ModelRequestAdmissionTicket`).
///
/// It is also the status sink of **this attempt**: the runner forwards the attempt's network
/// status events (`model_request_started` / `completed` / `failed` / `model_retry_scheduled`)
/// to it unchanged, and the governor judges the outcome (success, rate limited, transient
/// failure, final) from them, without the runner writing the result again in every failure
/// branch. `release()` is the backstop: however the attempt ends (success, throw, the consumer
/// abandoning the stream) the runner calls it once in a finally; without a final event it counts
/// as final. **Idempotent.**
pub trait ModelRequestAdmissionTicket: ModelStatusSink {
    /// Releases the ticket.
    fn release(&self);
}

/// The admission port of model requests (runtime only, `ModelRequestAdmission`). Before **every
/// attempt** the runner first tries the synchronous fast path `try_acquire`, and on a miss queues
/// with `acquire`; it sends the request only with a ticket, and releases it when the attempt ends;
/// no ticket is held while sleeping between retries, so the process-wide concurrency cap bounds
/// the requests the provider really sees in flight. When `cancel` fires, `acquire` returns the
/// cancellation.
///
/// A miss of `try_acquire` is the only basis on which the runner emits `model_request_queued` /
/// `model_request_admitted`; with an implementation that has no fast path the runner cannot tell
/// "queued" from "admitted at once" and emits neither.
///
/// The port is bound to the runtime's model factory: every model handle the runtime hands out
/// (turn steps, model calls inside tools, compaction, the title sidecar) carries it; when absent
/// there is no gate (the runner behaves exactly as before). The main agent gets the governor's
/// observer implementation: `try_acquire` always hits and only feeds signals.
pub trait ModelRequestAdmission: Send + Sync {
    /// Synchronous fast path: a ticket when the gate is open and nobody is queued; otherwise
    /// `None`, and the runner falls back to `acquire` and reports the queueing. `None` from the
    /// default body also means "no fast path".
    fn try_acquire(
        &self,
        model: &ModelRequestTarget,
    ) -> Option<Box<dyn ModelRequestAdmissionTicket>> {
        let _ = model;
        None
    }
    /// Whether `try_acquire` is implemented (the TS method is optional).
    fn has_try_acquire(&self) -> bool {
        false
    }
    /// Waits for a ticket.
    fn acquire(
        &self,
        model: &ModelRequestTarget,
        cancel: &CancelToken,
    ) -> Result<Box<dyn ModelRequestAdmissionTicket>, PortError>;
}

/// The model identity the admission port sees: the minimal fact of a quota key
/// (`ModelRequestTarget`). Neither a selection (an execution intent) nor an active model (with
/// its whole configuration): the treaty only needs provider and model.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRequestTarget {
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model_id: String,
}

/// The error codes of the model protocol (`ModelErrorCode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelErrorCode {
    /// `invalid_model_selection`.
    #[serde(rename = "invalid_model_selection")]
    InvalidModelSelection,
    /// `model_config_missing`.
    #[serde(rename = "model_config_missing")]
    ModelConfigMissing,
    /// `provider_not_found`.
    #[serde(rename = "provider_not_found")]
    ProviderNotFound,
    /// `provider_not_configured`.
    #[serde(rename = "provider_not_configured")]
    ProviderNotConfigured,
    /// `model_not_found`.
    #[serde(rename = "model_not_found")]
    ModelNotFound,
    /// `invalid_model_request`.
    #[serde(rename = "invalid_model_request")]
    InvalidModelRequest,
    /// `invalid_model_response`.
    #[serde(rename = "invalid_model_response")]
    InvalidModelResponse,
    /// `model_request_failed`.
    #[serde(rename = "model_request_failed")]
    ModelRequestFailed,
    /// `model_request_auth_missing`.
    #[serde(rename = "model_request_auth_missing")]
    ModelRequestAuthMissing,
    /// `model_request_cancelled`.
    #[serde(rename = "model_request_cancelled")]
    ModelRequestCancelled,
    /// `model_request_timeout`.
    #[serde(rename = "model_request_timeout")]
    ModelRequestTimeout,
    /// `model_rate_limited`.
    #[serde(rename = "model_rate_limited")]
    ModelRateLimited,
    /// `model_context_exceeded`.
    #[serde(rename = "model_context_exceeded")]
    ModelContextExceeded,
}

impl ModelErrorCode {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            ModelErrorCode::InvalidModelSelection => "invalid_model_selection",
            ModelErrorCode::ModelConfigMissing => "model_config_missing",
            ModelErrorCode::ProviderNotFound => "provider_not_found",
            ModelErrorCode::ProviderNotConfigured => "provider_not_configured",
            ModelErrorCode::ModelNotFound => "model_not_found",
            ModelErrorCode::InvalidModelRequest => "invalid_model_request",
            ModelErrorCode::InvalidModelResponse => "invalid_model_response",
            ModelErrorCode::ModelRequestFailed => "model_request_failed",
            ModelErrorCode::ModelRequestAuthMissing => "model_request_auth_missing",
            ModelErrorCode::ModelRequestCancelled => "model_request_cancelled",
            ModelErrorCode::ModelRequestTimeout => "model_request_timeout",
            ModelErrorCode::ModelRateLimited => "model_rate_limited",
            ModelErrorCode::ModelContextExceeded => "model_context_exceeded",
        }
    }
}

/// The transport of a model request (`ModelTransportKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelTransportKind {
    /// Plain HTTP.
    #[serde(rename = "http")]
    Http,
    /// Server-sent events.
    #[serde(rename = "sse")]
    Sse,
    /// WebSocket.
    #[serde(rename = "websocket")]
    WebSocket,
}

impl ModelTransportKind {
    /// Every value in declaration order (`Object.values(ModelTransportKind)`).
    pub const ALL: [ModelTransportKind; 3] = [
        ModelTransportKind::Http,
        ModelTransportKind::Sse,
        ModelTransportKind::WebSocket,
    ];

    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            ModelTransportKind::Http => "http",
            ModelTransportKind::Sse => "sse",
            ModelTransportKind::WebSocket => "websocket",
        }
    }
}

/// Why a request is retried (`ModelRetryReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelRetryReason {
    /// Rate limited.
    #[serde(rename = "rate_limited")]
    RateLimited,
    /// The provider is overloaded.
    #[serde(rename = "provider_overloaded")]
    ProviderOverloaded,
    /// A server error.
    #[serde(rename = "server_error")]
    ServerError,
    /// A network error.
    #[serde(rename = "network_error")]
    NetworkError,
    /// A timeout.
    #[serde(rename = "timeout")]
    Timeout,
    /// The stream went idle.
    #[serde(rename = "stream_idle_timeout")]
    StreamIdleTimeout,
    /// A stale connection.
    #[serde(rename = "stale_connection")]
    StaleConnection,
    /// The credentials are refreshed.
    #[serde(rename = "auth_refresh")]
    AuthRefresh,
    /// After Anthropic explicitly rejected a historical thinking signature, the request copy is
    /// cleaned and retried once at once.
    #[serde(rename = "reasoning_signature_repair")]
    ReasoningSignatureRepair,
    /// Off-peak queueing (429/3105 + Retry-After): exempt from the retry budget, probing forever
    /// (idle plan providers only).
    #[serde(rename = "offpeak_queued")]
    OffpeakQueued,
}

impl ModelRetryReason {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        ModelFailureReason::from(self).as_str()
    }
}

/// Why a request failed (`ModelFailureReason`): every retry reason plus the final ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelFailureReason {
    /// Rate limited.
    #[serde(rename = "rate_limited")]
    RateLimited,
    /// The provider is overloaded.
    #[serde(rename = "provider_overloaded")]
    ProviderOverloaded,
    /// A server error.
    #[serde(rename = "server_error")]
    ServerError,
    /// A network error.
    #[serde(rename = "network_error")]
    NetworkError,
    /// A timeout.
    #[serde(rename = "timeout")]
    Timeout,
    /// The stream went idle.
    #[serde(rename = "stream_idle_timeout")]
    StreamIdleTimeout,
    /// A stale connection.
    #[serde(rename = "stale_connection")]
    StaleConnection,
    /// The credentials are refreshed.
    #[serde(rename = "auth_refresh")]
    AuthRefresh,
    /// A rejected reasoning signature.
    #[serde(rename = "reasoning_signature_repair")]
    ReasoningSignatureRepair,
    /// Off-peak queueing.
    #[serde(rename = "offpeak_queued")]
    OffpeakQueued,
    /// Authentication failed.
    #[serde(rename = "auth_failed")]
    AuthFailed,
    /// Cancelled.
    #[serde(rename = "cancelled")]
    Cancelled,
    /// The context window was exceeded.
    #[serde(rename = "context_exceeded")]
    ContextExceeded,
    /// The request was invalid.
    #[serde(rename = "invalid_request")]
    InvalidRequest,
    /// The provider is not configured.
    #[serde(rename = "provider_not_configured")]
    ProviderNotConfigured,
    /// A proxy error.
    #[serde(rename = "proxy_error")]
    ProxyError,
    /// A TLS error.
    #[serde(rename = "tls_error")]
    TlsError,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

impl ModelFailureReason {
    /// Every value in declaration order (`Object.values(ModelFailureReason)`).
    pub const ALL: [ModelFailureReason; 18] = [
        ModelFailureReason::RateLimited,
        ModelFailureReason::ProviderOverloaded,
        ModelFailureReason::ServerError,
        ModelFailureReason::NetworkError,
        ModelFailureReason::Timeout,
        ModelFailureReason::StreamIdleTimeout,
        ModelFailureReason::StaleConnection,
        ModelFailureReason::AuthRefresh,
        ModelFailureReason::ReasoningSignatureRepair,
        ModelFailureReason::OffpeakQueued,
        ModelFailureReason::AuthFailed,
        ModelFailureReason::Cancelled,
        ModelFailureReason::ContextExceeded,
        ModelFailureReason::InvalidRequest,
        ModelFailureReason::ProviderNotConfigured,
        ModelFailureReason::ProxyError,
        ModelFailureReason::TlsError,
        ModelFailureReason::Unknown,
    ];

    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            ModelFailureReason::RateLimited => "rate_limited",
            ModelFailureReason::ProviderOverloaded => "provider_overloaded",
            ModelFailureReason::ServerError => "server_error",
            ModelFailureReason::NetworkError => "network_error",
            ModelFailureReason::Timeout => "timeout",
            ModelFailureReason::StreamIdleTimeout => "stream_idle_timeout",
            ModelFailureReason::StaleConnection => "stale_connection",
            ModelFailureReason::AuthRefresh => "auth_refresh",
            ModelFailureReason::ReasoningSignatureRepair => "reasoning_signature_repair",
            ModelFailureReason::OffpeakQueued => "offpeak_queued",
            ModelFailureReason::AuthFailed => "auth_failed",
            ModelFailureReason::Cancelled => "cancelled",
            ModelFailureReason::ContextExceeded => "context_exceeded",
            ModelFailureReason::InvalidRequest => "invalid_request",
            ModelFailureReason::ProviderNotConfigured => "provider_not_configured",
            ModelFailureReason::ProxyError => "proxy_error",
            ModelFailureReason::TlsError => "tls_error",
            ModelFailureReason::Unknown => "unknown",
        }
    }
}

impl From<ModelRetryReason> for ModelFailureReason {
    fn from(reason: ModelRetryReason) -> Self {
        match reason {
            ModelRetryReason::RateLimited => ModelFailureReason::RateLimited,
            ModelRetryReason::ProviderOverloaded => ModelFailureReason::ProviderOverloaded,
            ModelRetryReason::ServerError => ModelFailureReason::ServerError,
            ModelRetryReason::NetworkError => ModelFailureReason::NetworkError,
            ModelRetryReason::Timeout => ModelFailureReason::Timeout,
            ModelRetryReason::StreamIdleTimeout => ModelFailureReason::StreamIdleTimeout,
            ModelRetryReason::StaleConnection => ModelFailureReason::StaleConnection,
            ModelRetryReason::AuthRefresh => ModelFailureReason::AuthRefresh,
            ModelRetryReason::ReasoningSignatureRepair => {
                ModelFailureReason::ReasoningSignatureRepair
            }
            ModelRetryReason::OffpeakQueued => ModelFailureReason::OffpeakQueued,
        }
    }
}

/// The fields every network status event carries (`ModelNetworkStatusBase`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelNetworkStatusBase {
    /// ISO time of the event.
    pub timestamp: String,
    /// The trace.
    pub trace_id: TraceId,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<QueryId>,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    /// The parent session (subagents).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<SessionId>,
    /// The tool call that made the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    /// The parent span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_span_id: Option<String>,
    /// The query source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_source: Option<String>,
    /// The request.
    pub request_id: String,
    /// The provider.
    pub provider_id: ModelProviderId,
    /// The model.
    pub model_id: ModelId,
    /// The host session class of the request. The TS interface does not declare it, but the
    /// adapter spreads its status context into every event, so it is on the wire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_request_session_type: Option<ModelRequestSessionType>,
    /// The base URL.
    #[serde(rename = "baseURL", default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// The provider kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_kind: Option<String>,
    /// The transport.
    pub transport: ModelTransportKind,
    /// The attempt (1-based).
    pub attempt: i64,
    /// The total attempts of this request's retry budget (first included). **`0` = unbounded**
    /// (`ModelRetryBudget::Unbounded`): `Infinity` cannot be serialized and 0 takes no legal
    /// value. Consumers rendering "attempt n/N" or deriving maxRetries must special-case 0.
    pub max_attempts: i64,
    /// The stream recovery attribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_recovery: Option<ModelStreamRecoveryStatus>,
    /// Request headers (sanitized).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_headers: Option<Map<String, Value>>,
    /// Response headers (sanitized).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_headers: Option<Map<String, Value>>,
    /// The number of request headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_header_count: Option<i64>,
    /// The number of response headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_header_count: Option<i64>,
    /// The resolved call classification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_call: Option<ResolvedModelApiCallObservation>,
}

/// The stream recovery attribution of a request (`ModelStreamRecoveryStatus`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStreamRecoveryStatus {
    /// The recovery attempt.
    pub attempt_id: String,
    /// The retry number.
    pub retry_number: i64,
    /// The retry limit.
    pub max_retries: i64,
    /// The request this one recovers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovered_from_request_id: Option<String>,
    /// The anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_id: Option<String>,
}

/// `model_request_started`, `model_request_queued` (`ModelRequestStartedStatusEvent`,
/// `ModelRequestQueuedStatusEvent`): only the shared fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRequestBaseStatusEvent {
    /// The shared fields.
    #[serde(flatten)]
    pub base: ModelNetworkStatusBase,
}

/// The two ends of admission waiting: the runner emits `queued` on a `try_acquire` miss and
/// `admitted` (with the queueing time) when it gets a ticket (`ModelRequestAdmittedStatusEvent`).
/// They are runtime observations (the driver reports "waiting for a slot", the tool executor
/// pauses tool timeouts), never part of a provider request; protocol consumers that enumerate
/// status types ignore them explicitly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRequestAdmittedStatusEvent {
    /// The shared fields.
    #[serde(flatten)]
    pub base: ModelNetworkStatusBase,
    /// Time spent queued.
    pub queued_ms: i64,
}

/// `model_request_completed` (`ModelRequestCompletedStatusEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRequestCompletedStatusEvent {
    /// The shared fields.
    #[serde(flatten)]
    pub base: ModelNetworkStatusBase,
    /// The duration.
    pub duration_ms: i64,
    /// The finish reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    /// The usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ModelUsage>,
    /// The provider's request id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_request_id: Option<String>,
    /// Time to the first provider event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_to_first_provider_event_ms: Option<i64>,
    /// Time to the first content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_to_first_content_ms: Option<i64>,
    /// Time to the first text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_to_first_text_ms: Option<i64>,
    /// The longest idle gap of the stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_max_idle_ms: Option<i64>,
    /// How often the stream stalled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_stall_count: Option<i64>,
    /// Whether output was committed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_output_committed: Option<bool>,
}

/// `model_request_failed` (`ModelRequestFailedStatusEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRequestFailedStatusEvent {
    /// The shared fields.
    #[serde(flatten)]
    pub base: ModelNetworkStatusBase,
    /// The usage the provider reported for the failed request; a failed response is never
    /// dressed up as a completed one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ModelUsage>,
    /// The duration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    /// Why it failed.
    pub reason: ModelFailureReason,
    /// Whether it may be retried.
    pub retryable: bool,
    /// The message.
    pub message: String,
    /// The HTTP status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_code: Option<i64>,
    /// The protocol error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<ModelErrorCode>,
    /// The provider's error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_error_code: Option<String>,
    /// The provider's error message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_error_message: Option<String>,
    /// The provider's request id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_request_id: Option<String>,
    /// The Retry-After delay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<i64>,
    /// The failing phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_phase: Option<ModelApiErrorPhase>,
    /// The exception class.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception_type: Option<String>,
    /// Whether output was committed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_output_committed: Option<bool>,
}

/// `model_retry_scheduled` (`ModelRetryScheduledStatusEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRetryScheduledStatusEvent {
    /// The shared fields.
    #[serde(flatten)]
    pub base: ModelNetworkStatusBase,
    /// The delay before the retry.
    pub delay_ms: i64,
    /// The next attempt.
    pub next_attempt: i64,
    /// Why it is retried.
    pub reason: ModelRetryReason,
    /// The message.
    pub message: String,
    /// The HTTP status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_code: Option<i64>,
    /// The protocol error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<ModelErrorCode>,
    /// The provider's error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_error_code: Option<String>,
    /// The provider's error message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_error_message: Option<String>,
    /// The provider's request id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_request_id: Option<String>,
    /// The Retry-After delay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<i64>,
}

/// `model_stream_stalled` (`ModelStreamStalledStatusEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStreamStalledStatusEvent {
    /// The shared fields.
    #[serde(flatten)]
    pub base: ModelNetworkStatusBase,
    /// How long the stream has been idle.
    pub idle_ms: i64,
    /// The idle timeout.
    pub timeout_ms: i64,
    /// The message.
    pub message: String,
}

/// Provider milestones only for real-time observation sinks
/// (`ModelTelemetryMilestoneStatusEvent`). They never enter SessionEvents or the replay protocol,
/// so trace events do not widen the product state surface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTelemetryMilestoneStatusEvent {
    /// The shared fields.
    #[serde(flatten)]
    pub base: ModelNetworkStatusBase,
    /// Time since the request started.
    pub elapsed_ms: i64,
}

/// Delivered only to the in-process telemetry status sink, never to request UI events; its
/// fields must not carry credentials or user content (`ModelRequestObservation`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRequestObservation {
    /// The observation kind.
    pub kind: String,
    /// Scalar fields (strings, numbers, booleans).
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}

/// `model_request_observation` (`ModelRequestObservationStatusEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRequestObservationStatusEvent {
    /// The shared fields.
    #[serde(flatten)]
    pub base: ModelNetworkStatusBase,
    /// The observation.
    pub observation: ModelRequestObservation,
    /// The other fields of the terminal event it was published for: the original spreads that
    /// whole event and replaces only its `type`.
    #[serde(flatten)]
    pub terminal: Map<String, Value>,
}

impl ModelRequestObservationStatusEvent {
    /// `{ ...event, observation, type: "model_request_observation" }`.
    pub fn of(event: &ModelNetworkStatusEvent, observation: ModelRequestObservation) -> Self {
        let object = |value: serde_json::Result<Value>| match value {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        };
        let shared = object(serde_json::to_value(event.base()));
        let mut terminal = object(serde_json::to_value(event));
        terminal.retain(|key, _| key != "type" && !shared.contains_key(key));
        Self {
            base: event.base().clone(),
            observation,
            terminal,
        }
    }
}

/// The keys of the adapter's status context and the attempt, first in every event.
const STATUS_CONTEXT_KEYS: [&str; 20] = [
    "baseURL",
    "maxAttempts",
    "providerId",
    "modelId",
    "modelRequestSessionType",
    "requestId",
    "sessionId",
    "spanId",
    "parentSpanId",
    "querySource",
    "queryId",
    "traceId",
    "providerKind",
    "streamRecovery",
    "transport",
    "turnId",
    "parentSessionId",
    "toolCallId",
    "modelCall",
    "attempt",
];

/// The message of the failure and of the retry that `scheduleEmptyCompletionRetry` publishes; no
/// other site writes it.
const EMPTY_COMPLETION_MESSAGE: &str =
    "Model returned no text, no tool calls, and no usage before completing the turn.";

/// The message of the failure published when the consumer of a stream stops reading; no other
/// site writes it.
const CONSUMER_CLOSED_MESSAGE: &str = "Model stream consumer closed before natural EOF.";

/// The keys of a completed request after [`STATUS_CONTEXT_KEYS`]. Only the stream runner writes
/// `streamOutputCommitted`, and it always does.
fn completed_wire_keys(streamed: bool) -> &'static [&'static str] {
    if streamed {
        &[
            "durationMs",
            "requestHeaderCount",
            "requestHeaders",
            "responseHeaderCount",
            "responseHeaders",
            "providerRequestId",
            "finishReason",
            "usage",
            "timeToFirstProviderEventMs",
            "timeToFirstContentMs",
            "timeToFirstTextMs",
            "streamMaxIdleMs",
            "streamStallCount",
            "streamOutputCommitted",
            "timestamp",
            "type",
        ]
    } else {
        &[
            "durationMs",
            "finishReason",
            "requestHeaderCount",
            "requestHeaders",
            "responseHeaderCount",
            "responseHeaders",
            "providerRequestId",
            "timestamp",
            "type",
            "usage",
        ]
    }
}

/// The keys of a failed request after [`STATUS_CONTEXT_KEYS`]; two sites are known by their
/// message.
fn failed_wire_keys(message: &str) -> &'static [&'static str] {
    match message {
        EMPTY_COMPLETION_MESSAGE => &[
            "durationMs",
            "errorCode",
            "errorPhase",
            "message",
            "reason",
            "requestHeaderCount",
            "requestHeaders",
            "responseHeaderCount",
            "responseHeaders",
            "retryable",
            "streamOutputCommitted",
            "timestamp",
            "type",
        ],
        CONSUMER_CLOSED_MESSAGE => &[
            "durationMs",
            "message",
            "reason",
            "requestHeaderCount",
            "requestHeaders",
            "retryable",
            "errorCode",
            "errorPhase",
            "exceptionType",
            "streamOutputCommitted",
            "timestamp",
            "type",
        ],
        _ => &[
            "durationMs",
            "message",
            "reason",
            "requestHeaderCount",
            "requestHeaders",
            "responseHeaderCount",
            "responseHeaders",
            "retryable",
            "statusCode",
            "streamOutputCommitted",
            "errorCode",
            "errorPhase",
            "exceptionType",
            "retryAfterMs",
            "providerErrorCode",
            "providerErrorMessage",
            "providerRequestId",
            "timestamp",
            "type",
            "usage",
        ],
    }
}

impl ModelNetworkStatusEvent {
    /// The keys after [`STATUS_CONTEXT_KEYS`], in the order of the original's construction site,
    /// as recorded (lanes/t23/status_events_probe.out and wire_orders_probe.out).
    fn wire_keys(&self) -> &'static [&'static str] {
        match self {
            Self::ModelRequestCompleted(event) => {
                completed_wire_keys(event.stream_output_committed.is_some())
            }
            Self::ModelRequestFailed(event) => failed_wire_keys(&event.message),
            // The copied terminal event's own order; `observation`, in no table, comes last.
            Self::ModelRequestObservation(event) => {
                match event.terminal.get("message").and_then(Value::as_str) {
                    Some(message) => failed_wire_keys(message),
                    None => {
                        completed_wire_keys(event.terminal.contains_key("streamOutputCommitted"))
                    }
                }
            }
            Self::ModelRetryScheduled(event) if event.message == EMPTY_COMPLETION_MESSAGE => &[
                "delayMs",
                "errorCode",
                "message",
                "nextAttempt",
                "reason",
                "requestHeaderCount",
                "requestHeaders",
                "responseHeaderCount",
                "responseHeaders",
                "retryAfterMs",
                "timestamp",
                "type",
            ],
            Self::ModelRetryScheduled(_) => &[
                "delayMs",
                "message",
                "nextAttempt",
                "reason",
                "requestHeaderCount",
                "requestHeaders",
                "responseHeaderCount",
                "responseHeaders",
                "statusCode",
                "errorCode",
                "retryAfterMs",
                "timestamp",
                "type",
            ],
            Self::ModelStreamStalled(_) => &[
                "idleMs",
                "message",
                "requestHeaderCount",
                "requestHeaders",
                "timeoutMs",
                "timestamp",
                "type",
            ],
            Self::ModelRequestAdmitted(_) => &["queuedMs", "timestamp", "type"],
            Self::ModelFirstProviderEvent(_)
            | Self::ModelFirstContent(_)
            | Self::ModelFirstText(_) => &["elapsedMs", "timestamp", "type"],
            Self::ModelRequestQueued(_) | Self::ModelRequestStarted(_) => &[
                "requestHeaderCount",
                "requestHeaders",
                "responseHeaderCount",
                "responseHeaders",
                "timestamp",
                "type",
            ],
        }
    }
}

impl Serialize for ModelNetworkStatusEvent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let fields = match self {
            Self::ModelRequestQueued(event) | Self::ModelRequestStarted(event) => {
                serde_json::to_value(event)
            }
            Self::ModelRequestAdmitted(event) => serde_json::to_value(event),
            Self::ModelRequestObservation(event) => serde_json::to_value(event),
            Self::ModelRequestCompleted(event) => serde_json::to_value(event),
            Self::ModelRequestFailed(event) => serde_json::to_value(event),
            Self::ModelRetryScheduled(event) => serde_json::to_value(event),
            Self::ModelStreamStalled(event) => serde_json::to_value(event),
            Self::ModelFirstProviderEvent(event)
            | Self::ModelFirstContent(event)
            | Self::ModelFirstText(event) => serde_json::to_value(event),
        }
        .map_err(serde::ser::Error::custom)?;
        let mut map = serializer.serialize_map(None)?;
        let site_keys = self.wire_keys();
        for key in STATUS_CONTEXT_KEYS.iter().chain(site_keys) {
            if *key == "type" {
                map.serialize_entry(key, self.type_str())?;
            } else if let Some(value) = fields.get(key) {
                map.serialize_entry(key, value)?;
            }
        }
        // A field its site never writes in the original keeps its place at the end.
        for (key, value) in fields.as_object().into_iter().flatten() {
            if !STATUS_CONTEXT_KEYS.contains(&key.as_str()) && !site_keys.contains(&key.as_str()) {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}

/// A network status event of a model request (`ModelNetworkStatusEvent`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type")]
pub enum ModelNetworkStatusEvent {
    /// The request waits for admission.
    #[serde(rename = "model_request_queued")]
    ModelRequestQueued(ModelRequestBaseStatusEvent),
    /// The request was admitted.
    #[serde(rename = "model_request_admitted")]
    ModelRequestAdmitted(ModelRequestAdmittedStatusEvent),
    /// An in-process observation.
    #[serde(rename = "model_request_observation")]
    ModelRequestObservation(ModelRequestObservationStatusEvent),
    /// The request started.
    #[serde(rename = "model_request_started")]
    ModelRequestStarted(ModelRequestBaseStatusEvent),
    /// The request completed.
    #[serde(rename = "model_request_completed")]
    ModelRequestCompleted(ModelRequestCompletedStatusEvent),
    /// The request failed.
    #[serde(rename = "model_request_failed")]
    ModelRequestFailed(ModelRequestFailedStatusEvent),
    /// A retry is scheduled.
    #[serde(rename = "model_retry_scheduled")]
    ModelRetryScheduled(ModelRetryScheduledStatusEvent),
    /// The stream stalled.
    #[serde(rename = "model_stream_stalled")]
    ModelStreamStalled(ModelStreamStalledStatusEvent),
    /// The first provider event arrived.
    #[serde(rename = "model_first_provider_event")]
    ModelFirstProviderEvent(ModelTelemetryMilestoneStatusEvent),
    /// The first content arrived.
    #[serde(rename = "model_first_content")]
    ModelFirstContent(ModelTelemetryMilestoneStatusEvent),
    /// The first text arrived.
    #[serde(rename = "model_first_text")]
    ModelFirstText(ModelTelemetryMilestoneStatusEvent),
}

impl ModelNetworkStatusEvent {
    /// The shared fields.
    pub fn base(&self) -> &ModelNetworkStatusBase {
        match self {
            ModelNetworkStatusEvent::ModelRequestQueued(event)
            | ModelNetworkStatusEvent::ModelRequestStarted(event) => &event.base,
            ModelNetworkStatusEvent::ModelRequestAdmitted(event) => &event.base,
            ModelNetworkStatusEvent::ModelRequestObservation(event) => &event.base,
            ModelNetworkStatusEvent::ModelRequestCompleted(event) => &event.base,
            ModelNetworkStatusEvent::ModelRequestFailed(event) => &event.base,
            ModelNetworkStatusEvent::ModelRetryScheduled(event) => &event.base,
            ModelNetworkStatusEvent::ModelStreamStalled(event) => &event.base,
            ModelNetworkStatusEvent::ModelFirstProviderEvent(event)
            | ModelNetworkStatusEvent::ModelFirstContent(event)
            | ModelNetworkStatusEvent::ModelFirstText(event) => &event.base,
        }
    }

    /// The `type` string.
    pub fn type_str(&self) -> &'static str {
        match self {
            ModelNetworkStatusEvent::ModelRequestQueued(_) => "model_request_queued",
            ModelNetworkStatusEvent::ModelRequestAdmitted(_) => "model_request_admitted",
            ModelNetworkStatusEvent::ModelRequestObservation(_) => "model_request_observation",
            ModelNetworkStatusEvent::ModelRequestStarted(_) => "model_request_started",
            ModelNetworkStatusEvent::ModelRequestCompleted(_) => "model_request_completed",
            ModelNetworkStatusEvent::ModelRequestFailed(_) => "model_request_failed",
            ModelNetworkStatusEvent::ModelRetryScheduled(_) => "model_retry_scheduled",
            ModelNetworkStatusEvent::ModelStreamStalled(_) => "model_stream_stalled",
            ModelNetworkStatusEvent::ModelFirstProviderEvent(_) => "model_first_provider_event",
            ModelNetworkStatusEvent::ModelFirstContent(_) => "model_first_content",
            ModelNetworkStatusEvent::ModelFirstText(_) => "model_first_text",
        }
    }
}

/// Receives the network status events of model requests (`ModelStatusSink`).
pub trait ModelStatusSink: Send + Sync {
    /// Publishes one event.
    fn publish(&self, event: &ModelNetworkStatusEvent);
    /// A transport that caught a failure may hand the raw error straight to the process-level
    /// observation sink. Product SessionEvents and logs still consume only `publish(event)`, so
    /// raw error objects and message bodies never enter persisted domain state. The default does
    /// nothing (the TS method is optional).
    fn publish_failure(
        &self,
        event: &ModelRequestFailedStatusEvent,
        error: &(dyn std::error::Error + Send + Sync),
    ) {
        let _ = (event, error);
    }
}

/// An error of the model protocol (`ModelProtocolError`).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelProtocolError {
    /// The error code.
    pub code: ModelErrorCode,
    /// The message.
    pub message: String,
    /// Extra context.
    pub context: Option<Map<String, Value>>,
    /// `cause`: the JSON record of the underlying error. Boxed: a bare `Value` beside the map
    /// makes the error larger than clippy accepts for an `Err`.
    pub cause: Option<Box<Value>>,
}

impl ModelProtocolError {
    /// The class name of the TS error.
    pub const NAME: &'static str = "ModelProtocolError";

    /// A new error.
    pub fn new(
        code: ModelErrorCode,
        message: impl Into<String>,
        context: Option<Map<String, Value>>,
    ) -> Self {
        ModelProtocolError {
            code,
            message: message.into(),
            context,
            cause: None,
        }
    }
}

impl fmt::Display for ModelProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModelProtocolError {}

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// A trimmed, non-empty provider id (`createModelProviderId`).
pub fn create_model_provider_id(provider_id: &str) -> Result<ModelProviderId, ModelProtocolError> {
    let normalized = js_trim(provider_id);
    if normalized.is_empty() {
        return Err(ModelProtocolError::new(
            ModelErrorCode::InvalidModelSelection,
            "Model provider id is empty",
            None,
        ));
    }
    Ok(normalized.to_string())
}

/// A trimmed, non-empty model id (`createModelId`).
pub fn create_model_id(model_id: &str) -> Result<ModelId, ModelProtocolError> {
    let normalized = js_trim(model_id);
    if normalized.is_empty() {
        return Err(ModelProtocolError::new(
            ModelErrorCode::InvalidModelSelection,
            "Model id is empty",
            None,
        ));
    }
    Ok(normalized.to_string())
}

/// The role of a model message (`ModelMessageRole`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelMessageRole {
    /// System.
    #[serde(rename = "system")]
    System,
    /// User.
    #[serde(rename = "user")]
    User,
    /// Assistant.
    #[serde(rename = "assistant")]
    Assistant,
    /// Tool result.
    #[serde(rename = "tool")]
    Tool,
}

/// A tool call of the model (`ModelToolCall`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelToolCall {
    /// The call id.
    pub id: String,
    /// The tool.
    pub name: String,
    /// The input.
    pub input: Value,
    /// Whether the provider executed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_executed: Option<bool>,
}

/// `ToolCall`: the re-exported name of [`ModelToolCall`].
pub use ModelToolCall as ToolCall;

/// Where an attachment lives (`AttachmentKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AttachmentKind {
    /// A local file.
    #[serde(rename = "local_file")]
    LocalFile,
    /// A resource.
    #[serde(rename = "resource")]
    Resource,
    /// Inline data.
    #[serde(rename = "inline")]
    Inline,
}

/// A reference to an attachment (`AttachmentRef`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentRef {
    /// The attachment.
    pub id: String,
    /// Where it lives.
    pub kind: AttachmentKind,
    /// The URI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// The path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
    /// The SHA-256.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// The placeholder name shown instead of the content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
}

/// `{type: "text", text}` (`ModelTextContentBlock`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelTextContentBlock {
    /// The text.
    pub text: String,
}

/// `{type: "reasoning", text, providerOptions?}` (`ModelReasoningContentBlock`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelReasoningContentBlock {
    /// The reasoning text.
    pub text: String,
    /// Provider-specific options (signatures, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<Map<String, Value>>,
}

/// The detail level of an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelImageDetail {
    /// Auto.
    #[serde(rename = "auto")]
    Auto,
    /// Low.
    #[serde(rename = "low")]
    Low,
    /// High.
    #[serde(rename = "high")]
    High,
    /// Original.
    #[serde(rename = "original")]
    Original,
}

/// `{type: "image", ...}` (`ModelImageContentBlock`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelImageContentBlock {
    /// The media type.
    pub media_type: String,
    /// The data URL.
    pub data_url: String,
    /// The detail level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<ModelImageDetail>,
    /// The attachment it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<AttachmentRef>,
}

/// `{type: "file", ...}` (`ModelFileContentBlock`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFileContentBlock {
    /// The media type.
    pub media_type: String,
    /// The file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The URI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// The data URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
    /// The text content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The attachment it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<AttachmentRef>,
}

/// A video input block, provider-neutral like an image, carrying only a base64 data URL
/// (`ModelVideoContentBlock`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelVideoContentBlock {
    /// The media type.
    pub media_type: String,
    /// The data URL.
    pub data_url: String,
    /// The attachment it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<AttachmentRef>,
}

/// `{type: "resource_link", ...}` (`ModelResourceLinkContentBlock`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelResourceLinkContentBlock {
    /// The URI.
    pub uri: String,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// One block of message content (`ModelMessageContentBlock`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ModelMessageContentBlock {
    /// A deferred tool reference.
    #[serde(rename = "tool_reference")]
    ToolReference(ModelToolReferenceContentBlock),
    /// Text.
    #[serde(rename = "text")]
    Text(ModelTextContentBlock),
    /// Reasoning.
    #[serde(rename = "reasoning")]
    Reasoning(ModelReasoningContentBlock),
    /// An image.
    #[serde(rename = "image")]
    Image(ModelImageContentBlock),
    /// A video.
    #[serde(rename = "video")]
    Video(ModelVideoContentBlock),
    /// A file.
    #[serde(rename = "file")]
    File(ModelFileContentBlock),
    /// A resource link.
    #[serde(rename = "resource_link")]
    ResourceLink(ModelResourceLinkContentBlock),
}

/// Message content: a string or blocks (`ModelMessageContent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ModelMessageContent {
    /// Plain text.
    Text(String),
    /// Content blocks.
    Blocks(Vec<ModelMessageContentBlock>),
}

/// The `type` of a cache control: only `"ephemeral"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelCacheControlType {
    /// Ephemeral.
    #[serde(rename = "ephemeral")]
    Ephemeral,
}

/// The lifetime of a cache entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelCacheTtl {
    /// Five minutes.
    #[serde(rename = "5m")]
    FiveMinutes,
    /// One hour.
    #[serde(rename = "1h")]
    OneHour,
}

/// The scope of a cache entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelCacheScope {
    /// Global.
    #[serde(rename = "global")]
    Global,
    /// Organization.
    #[serde(rename = "org")]
    Org,
}

/// Prompt cache control of a message (`ModelCacheControl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCacheControl {
    /// Always `ephemeral`.
    #[serde(rename = "type")]
    pub type_: ModelCacheControlType,
    /// The lifetime.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl: Option<ModelCacheTtl>,
    /// The scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ModelCacheScope>,
}

/// One input message of a model request (`ModelInputMessage`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInputMessage {
    /// The role.
    pub role: ModelMessageRole,
    /// The content.
    pub content: ModelMessageContent,
    /// Prompt cache control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_control: Option<ModelCacheControl>,
    /// The assistant's tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ModelToolCall>>,
    /// The tool call a tool message answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The tool a tool message answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// Whether a tool message is an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    /// The provider that produced an assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<ModelProviderId>,
    /// The model that produced an assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<ModelId>,
}

/// The text of message content (`modelMessageContentToText`): blocks become text, empty texts
/// are dropped, the rest joined by a blank line.
pub fn model_message_content_to_text(content: &ModelMessageContent) -> String {
    match content {
        ModelMessageContent::Text(text) => text.clone(),
        ModelMessageContent::Blocks(blocks) => blocks
            .iter()
            .map(model_message_content_block_to_text)
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
    }
}

/// The text of one content block (`modelMessageContentBlockToText`).
pub fn model_message_content_block_to_text(block: &ModelMessageContentBlock) -> String {
    match block {
        ModelMessageContentBlock::Text(block) => block.text.clone(),
        ModelMessageContentBlock::Reasoning(_) => String::new(),
        ModelMessageContentBlock::ToolReference(block) => block.tool_name.clone(),
        ModelMessageContentBlock::Image(block) => attachment_placeholder(
            "Attached",
            &block.media_type,
            block
                .source
                .as_ref()
                .and_then(|source| source.placeholder.as_deref()),
        ),
        ModelMessageContentBlock::Video(block) => attachment_placeholder(
            "Attached",
            &block.media_type,
            block
                .source
                .as_ref()
                .and_then(|source| source.placeholder.as_deref()),
        ),
        ModelMessageContentBlock::File(block) => {
            if let Some(text) = block.text.as_deref().filter(|text| !text.is_empty()) {
                return text.to_string();
            }
            attachment_placeholder(
                "Attached",
                &block.media_type,
                block.name.as_deref().or_else(|| {
                    block
                        .source
                        .as_ref()
                        .and_then(|source| source.placeholder.as_deref())
                }),
            )
        }
        ModelMessageContentBlock::ResourceLink(block) => format!(
            "[Resource: {}]",
            block
                .title
                .as_deref()
                .or(block.name.as_deref())
                .unwrap_or(&block.uri)
        ),
    }
}

fn attachment_placeholder(prefix: &str, media_type: &str, name: Option<&str>) -> String {
    match name.filter(|name| !name.is_empty()) {
        Some(name) => format!("[{prefix} {media_type}: {name}]"),
        None => format!("[{prefix} {media_type}]"),
    }
}

/// What a tool's `execute` sees (`ModelToolExecutionContext`).
#[derive(Debug, Clone, Default)]
pub struct ModelToolExecutionContext {
    /// The tool call.
    pub tool_call_id: String,
    /// Stops the tool (`abortSignal`).
    pub cancel: Option<CancelToken>,
    /// The trace.
    pub trace_id: Option<String>,
    /// Extra metadata.
    pub metadata: Option<Map<String, Value>>,
}

/// What a model-visible tool may touch (`ModelToolSideEffectScope`; the same members as
/// `ToolSideEffectScope`).
pub type ModelToolSideEffectScope = crate::tools::contract::ToolSideEffectScope;

/// The local executor of a model tool (`ModelToolContract.execute`).
pub type ModelToolExecute =
    Arc<dyn Fn(Value, &ModelToolExecutionContext) -> Result<Value, PortError> + Send + Sync>;

/// A tool as the model protocol sees it (`ModelToolContract`).
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelToolContract {
    /// Whether the tool's schema is loaded lazily (tool search).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defer_loading: Option<bool>,
    /// The tool name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The capability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability: Option<String>,
    /// Where the tool runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_mode: Option<ToolExecutionMode>,
    /// The provider-native spec.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_native: Option<ProviderNativeToolSpec>,
    /// The input JSON Schema.
    pub input_schema: JsonSchema,
    /// The output JSON Schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<JsonSchema>,
    /// See `ToolContractDeclaration::strict`: a strict-mode qualification the adapter applies per
    /// provider and model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strict: Option<bool>,
    /// Whether the tool is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// Whether the tool is destructive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
    /// Whether the tool may run concurrently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrent_safe: Option<bool>,
    /// Whether the tool needs the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_user_interaction: Option<bool>,
    /// The output byte limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_bytes: Option<i64>,
    /// The timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
    /// Whether the tool asks by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_approval: Option<bool>,
    /// What the tool may touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ModelToolSideEffectScope>,
    /// The permission gate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<ToolPermissionSpec>,
    /// The result budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_budget: Option<ToolResultBudget>,
    /// The local executor (runtime only).
    #[serde(skip)]
    pub execute: Option<ModelToolExecute>,
}

impl fmt::Debug for ModelToolContract {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelToolContract")
            .field("name", &self.name)
            .field("description", &self.description)
            .field("input_schema", &self.input_schema)
            .field("side_effect_scope", &self.side_effect_scope)
            .field("execute", &self.execute.is_some())
            .finish_non_exhaustive()
    }
}

/// The string choices of `ModelToolChoice`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelToolChoiceMode {
    /// The model decides.
    #[serde(rename = "auto")]
    Auto,
    /// No tools.
    #[serde(rename = "none")]
    None,
    /// Some tool must be called.
    #[serde(rename = "required")]
    Required,
}

/// The `type` of a specific tool choice: only `"tool"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelToolChoiceToolType {
    /// `"tool"`.
    #[serde(rename = "tool")]
    Tool,
}

/// Which tool the model must use (`ModelToolChoice`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ModelToolChoice {
    /// `"auto"`, `"none"` or `"required"`.
    Mode(ModelToolChoiceMode),
    /// `{type: "tool", toolName}`.
    Tool {
        /// Always `tool`.
        #[serde(rename = "type")]
        type_: ModelToolChoiceToolType,
        /// The tool.
        #[serde(rename = "toolName")]
        tool_name: String,
    },
}

/// Server-side tool use counted by the provider (`ModelServerToolUsage`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelServerToolUsage {
    /// Web search requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_search_requests: Option<i64>,
    /// Web fetch requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_fetch_requests: Option<i64>,
}

/// Token usage of one request (`ModelUsage`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUsage {
    /// Input tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<i64>,
    /// Output tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<i64>,
    /// Total tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<i64>,
    /// Cache read tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<i64>,
    /// Cache write tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<i64>,
    /// Reasoning tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<i64>,
    /// Server-side tool use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_tool_use: Option<ModelServerToolUsage>,
}

/// The `source` of a usage summary: only `"provider"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelUsageSummarySource {
    /// Reported by the provider.
    #[serde(rename = "provider")]
    Provider,
}

/// Usage summed over several requests (`ModelUsageSummary`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUsageSummary {
    /// Always `provider`.
    pub source: ModelUsageSummarySource,
    /// Requests counted.
    pub model_request_count: i64,
    /// Input tokens.
    pub input_tokens: i64,
    /// Output tokens.
    pub output_tokens: i64,
    /// Total tokens.
    pub total_tokens: i64,
    /// Cache read tokens.
    pub cache_read_tokens: i64,
    /// Cache write tokens.
    pub cache_write_tokens: i64,
    /// Reasoning tokens.
    pub reasoning_tokens: i64,
    /// Web fetch requests (before `webSearchRequests`: the key order `createModelUsageSummary`
    /// produces, which differs from the interface declaration).
    pub web_fetch_requests: i64,
    /// Web search requests.
    pub web_search_requests: i64,
}

/// The total tokens of a usage (`getModelUsageTotalTokens`): `totalTokens`, else input (or cache
/// read + write) plus output; 0 without usage.
pub fn get_model_usage_total_tokens(usage: Option<&ModelUsage>) -> i64 {
    let Some(usage) = usage else {
        return 0;
    };
    let input_tokens = usage.input_tokens.unwrap_or_else(|| {
        usage.cache_read_tokens.unwrap_or(0) + usage.cache_write_tokens.unwrap_or(0)
    });
    usage
        .total_tokens
        .unwrap_or_else(|| input_tokens + usage.output_tokens.unwrap_or(0))
}

/// The context tokens a usage implies (`getModelUsageContextTokens`).
pub fn get_model_usage_context_tokens(usage: Option<&ModelUsage>) -> Option<i64> {
    let usage = usage?;

    let input_tokens = get_model_usage_input_window_tokens(Some(usage));
    let output_tokens = non_negative_integer(usage.output_tokens).unwrap_or(0);
    let context_tokens = input_tokens.unwrap_or(0) + output_tokens;
    if context_tokens > 0 {
        return Some(context_tokens);
    }

    positive_integer(usage.total_tokens)
}

/// The input window tokens of a usage (`getModelUsageInputWindowTokens`).
pub fn get_model_usage_input_window_tokens(usage: Option<&ModelUsage>) -> Option<i64> {
    let usage = usage?;

    if let Some(input_tokens) = positive_integer(usage.input_tokens) {
        // AI SDK v6 Anthropic inputTokens is already the total input (plain input + cache read
        // and write). Adding cacheReadTokens again would inflate the context meter and the
        // compaction threshold.
        return Some(input_tokens);
    }

    if let Some(total_tokens) = positive_integer(usage.total_tokens) {
        let output_tokens = non_negative_integer(usage.output_tokens).unwrap_or(0);
        return Some((total_tokens - output_tokens).max(0));
    }

    let cache_tokens = non_negative_integer(usage.cache_read_tokens).unwrap_or(0)
        + non_negative_integer(usage.cache_write_tokens).unwrap_or(0);
    (cache_tokens > 0).then_some(cache_tokens)
}

/// Whether a usage reports anything (`hasModelUsage`).
pub fn has_model_usage(usage: Option<&ModelUsage>) -> bool {
    let Some(usage) = usage else {
        return false;
    };
    usage.input_tokens.is_some()
        || usage.output_tokens.is_some()
        || usage.total_tokens.is_some()
        || usage.cache_read_tokens.is_some()
        || usage.cache_write_tokens.is_some()
        || usage.reasoning_tokens.is_some()
        || usage
            .server_tool_use
            .is_some_and(|tools| tools.web_search_requests.is_some())
        || usage
            .server_tool_use
            .is_some_and(|tools| tools.web_fetch_requests.is_some())
}

fn positive_integer(value: Option<i64>) -> Option<i64> {
    value.filter(|integer| *integer > 0)
}

fn non_negative_integer(value: Option<i64>) -> Option<i64> {
    value.filter(|integer| *integer >= 0)
}

/// Sums the usages that report anything (`createModelUsageSummary`); `None` when none does.
pub fn create_model_usage_summary(usages: &[ModelUsage]) -> Option<ModelUsageSummary> {
    let real_usages: Vec<&ModelUsage> = usages
        .iter()
        .filter(|usage| has_model_usage(Some(usage)))
        .collect();
    if real_usages.is_empty() {
        return None;
    }

    let initial = ModelUsageSummary {
        source: ModelUsageSummarySource::Provider,
        model_request_count: 0,
        input_tokens: 0,
        output_tokens: 0,
        total_tokens: 0,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        reasoning_tokens: 0,
        web_search_requests: 0,
        web_fetch_requests: 0,
    };
    Some(real_usages.into_iter().fold(initial, |summary, usage| {
        ModelUsageSummary {
            source: ModelUsageSummarySource::Provider,
            model_request_count: summary.model_request_count + 1,
            input_tokens: summary.input_tokens + usage.input_tokens.unwrap_or(0),
            output_tokens: summary.output_tokens + usage.output_tokens.unwrap_or(0),
            total_tokens: summary.total_tokens + get_model_usage_total_tokens(Some(usage)),
            cache_read_tokens: summary.cache_read_tokens + usage.cache_read_tokens.unwrap_or(0),
            cache_write_tokens: summary.cache_write_tokens + usage.cache_write_tokens.unwrap_or(0),
            reasoning_tokens: summary.reasoning_tokens + usage.reasoning_tokens.unwrap_or(0),
            web_search_requests: summary.web_search_requests
                + usage
                    .server_tool_use
                    .and_then(|tools| tools.web_search_requests)
                    .unwrap_or(0),
            web_fetch_requests: summary.web_fetch_requests
                + usage
                    .server_tool_use
                    .and_then(|tools| tools.web_fetch_requests)
                    .unwrap_or(0),
        }
    }))
}

/// Sampling settings of a request (`ModelRequestSettings`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRequestSettings {
    /// Temperature.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub temperature: Option<f64>,
    /// Output token limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<i64>,
    /// Top-p.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub top_p: Option<f64>,
    /// Top-k.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_k: Option<i64>,
    /// Presence penalty.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub presence_penalty: Option<f64>,
    /// Frequency penalty.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub frequency_penalty: Option<f64>,
    /// Stop sequences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_sequences: Option<Vec<String>>,
    /// Seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<i64>,
}

/// A text generation request (`ModelTextRequest`).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTextRequest {
    /// Sampling settings (the TS interface extends `ModelRequestSettings`).
    #[serde(flatten)]
    pub settings: ModelRequestSettings,
    /// Whether tool search is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_search_enabled: Option<bool>,
    /// The messages.
    pub messages: Vec<ModelInputMessage>,
    /// The tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ModelToolContract>>,
    /// The tool choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ModelToolChoice>,
    /// The response JSON Schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_json_schema: Option<JsonSchema>,
    /// Provider-specific options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<Map<String, Value>>,
    /// Metadata (serialized requests pass trace ids here).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
    /// Stops the request (`abortSignal`, runtime only).
    #[serde(skip)]
    pub cancel: Option<CancelToken>,
    /// Runtime-only hook propagating transport status to UI and session layers; deliberately
    /// absent from the JSON Schema because it is not serializable.
    #[serde(skip)]
    pub status_sink: Option<Arc<dyn ModelStatusSink>>,
    /// Runtime-only trace context; serialized requests pass trace ids through metadata.
    #[serde(skip)]
    pub trace_context: Option<TraceContext>,
    /// Runtime-only, strongly typed model API call classification; never sent to the provider.
    #[serde(skip)]
    pub model_call: Option<ModelApiCallObservation>,
    /// Runtime-only coarse host session class. The adapter writes it into a controlled
    /// attribution header; callers may not override it through static provider headers.
    #[serde(skip)]
    pub model_request_session_type: Option<ModelRequestSessionType>,
    /// Runtime-only retry budget class (see [`ModelRetryBudget`]); absent means `default`.
    #[serde(skip)]
    pub model_retry_budget: Option<ModelRetryBudget>,
    /// Runtime-only admission port (see [`ModelRequestAdmission`]): when present the runner
    /// acquires before every attempt and releases after it.
    #[serde(skip)]
    pub model_request_admission: Option<Arc<dyn ModelRequestAdmission>>,
    /// Runtime-only SSE idle timeout escalation number. 0 or absent is the first request; each
    /// retry adds 30000 ms to the adapter's base timeout.
    #[serde(skip)]
    pub stream_idle_timeout_retry_number: Option<i64>,
    /// Runtime-only recovery attribution; only for status and telemetry, never sent to the
    /// provider.
    #[serde(skip)]
    pub stream_recovery: Option<ModelStreamRecoveryStatus>,
    /// Runtime-only provider stream boundary switch. The hidden compaction stream uses it to keep
    /// the first real provider event and content block provenance; tool input commits are not
    /// affected, every request waits for the AI SDK end.
    #[serde(skip)]
    pub preserve_provider_stream_boundaries: Option<bool>,
}

impl fmt::Debug for ModelTextRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelTextRequest")
            .field("settings", &self.settings)
            .field("messages", &self.messages)
            .field("tools", &self.tools)
            .field("tool_choice", &self.tool_choice)
            .field("metadata", &self.metadata)
            .field("status_sink", &self.status_sink.is_some())
            .field("model_retry_budget", &self.model_retry_budget)
            .finish_non_exhaustive()
    }
}

/// The type of a source: only `"source"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelSourceType {
    /// `"source"`.
    #[serde(rename = "source")]
    Source,
}

/// What a source is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelSourceKind {
    /// A URL.
    #[serde(rename = "url")]
    Url,
    /// A document.
    #[serde(rename = "document")]
    Document,
}

/// A citation source (`ModelSource`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSource {
    /// Always `source`.
    #[serde(rename = "type")]
    pub type_: ModelSourceType,
    /// URL or document.
    pub source_type: ModelSourceKind,
    /// The source id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The media type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// The file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// Provider metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_metadata: Option<Map<String, Value>>,
}

/// A tool result in a text result (`ModelToolResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelToolResult {
    /// The call id.
    pub id: String,
    /// The tool.
    pub name: String,
    /// The input.
    pub input: Value,
    /// The output.
    pub output: Value,
    /// Whether the provider executed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_executed: Option<bool>,
    /// Provider metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_metadata: Option<Map<String, Value>>,
}

/// The result of a non-streaming request (`ModelTextResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTextResult {
    /// The text.
    pub text: String,
    /// The finish reason.
    pub finish_reason: String,
    /// The usage.
    pub usage: ModelUsage,
    /// Reasoning blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<Vec<ModelReasoningContentBlock>>,
    /// Tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ModelToolCall>>,
    /// Tool results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_results: Option<Vec<ModelToolResult>>,
    /// Citation sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<ModelSource>>,
    /// Provider metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_metadata: Option<Map<String, Value>>,
}

/// A compaction-only replay boundary (`ModelStreamEvent` with `type: "compact_stream_boundary"`).
/// The adapter derives real boundaries from the raw provider stream; a direct tool-call
/// validation failure without raw provenance may add one inferred commit. The event carries no
/// provider content and never enters session or UI streaming.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "boundary")]
pub enum CompactStreamBoundary {
    /// The provider response started.
    #[serde(rename = "provider_response_start")]
    ProviderResponseStart,
    /// An inferred content block stop.
    #[serde(rename = "inferred_content_block_stop")]
    InferredContentBlockStop,
    /// A provider content block started.
    #[serde(rename = "provider_content_block_start", rename_all = "camelCase")]
    ProviderContentBlockStart {
        /// The block type.
        block_type: Option<String>,
        /// The block index.
        index: Option<i64>,
    },
    /// A raw delta carries only its provenance type, never content.
    #[serde(rename = "provider_content_block_delta", rename_all = "camelCase")]
    ProviderContentBlockDelta {
        /// The delta type.
        delta_type: Option<String>,
        /// The block index.
        index: Option<i64>,
    },
    /// A provider content block stopped.
    #[serde(rename = "provider_content_block_stop")]
    ProviderContentBlockStop {
        /// The block index.
        index: Option<i64>,
    },
    /// Every provider message_delta overwrites the current stop reason state; a later null
    /// clears an earlier value.
    #[serde(rename = "provider_stop_reason")]
    ProviderStopReason {
        /// Whether a stop reason is present.
        present: bool,
    },
}

/// One event of a streaming request (`ModelStreamEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ModelStreamEvent {
    /// The stream started.
    #[serde(rename = "start")]
    Start,
    /// A compaction replay boundary.
    #[serde(rename = "compact_stream_boundary")]
    CompactStreamBoundary(CompactStreamBoundary),
    /// A text block started.
    #[serde(rename = "text_start")]
    TextStart {
        /// The block.
        id: String,
    },
    /// Text.
    #[serde(rename = "text_delta")]
    TextDelta {
        /// The block.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// The text.
        text: String,
    },
    /// A text block ended.
    #[serde(rename = "text_end")]
    TextEnd {
        /// The block.
        id: String,
    },
    /// A reasoning block started.
    #[serde(rename = "reasoning_start", rename_all = "camelCase")]
    ReasoningStart {
        /// The block.
        id: String,
        /// Provider metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_metadata: Option<Map<String, Value>>,
    },
    /// Reasoning text.
    #[serde(rename = "reasoning_delta", rename_all = "camelCase")]
    ReasoningDelta {
        /// The block.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// The text.
        text: String,
        /// Provider metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_metadata: Option<Map<String, Value>>,
    },
    /// A reasoning block ended.
    #[serde(rename = "reasoning_end", rename_all = "camelCase")]
    ReasoningEnd {
        /// The block.
        id: String,
        /// Provider metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_metadata: Option<Map<String, Value>>,
    },
    /// A tool input started.
    #[serde(rename = "tool_input_start", rename_all = "camelCase")]
    ToolInputStart {
        /// The call.
        id: String,
        /// The tool.
        tool_name: String,
        /// Whether the provider executes it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_executed: Option<bool>,
    },
    /// Tool input JSON text.
    #[serde(rename = "tool_input_delta")]
    ToolInputDelta {
        /// The call.
        id: String,
        /// The JSON text.
        delta: String,
    },
    /// A tool input ended.
    #[serde(rename = "tool_input_end")]
    ToolInputEnd {
        /// The call.
        id: String,
    },
    /// A complete tool call.
    #[serde(rename = "tool_call", rename_all = "camelCase")]
    ToolCall {
        /// The call.
        tool_call: ModelToolCall,
    },
    /// The stream finished.
    #[serde(rename = "finish", rename_all = "camelCase")]
    Finish {
        /// The finish reason.
        finish_reason: String,
        /// Provider metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_metadata: Option<Map<String, Value>>,
        /// The usage.
        usage: ModelUsage,
    },
    /// The stream failed. The TS `error` is an arbitrary thrown value; here it is its JSON form
    /// (`{"name", "message", ...}` for an `Error`).
    #[serde(rename = "error")]
    Error {
        /// The error.
        error: Value,
    },
}

/// `modelSelectionJsonSchema`.
pub fn model_selection_json_schema() -> Value {
    json!({
        "type": "object",
        "required": ["providerId", "modelId"],
        "additionalProperties": false,
        "properties": {
            "providerId": {"type": "string", "minLength": 1},
            "modelId": {"type": "string", "minLength": 1},
            "options": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "reasoningLevel": {"type": "string", "minLength": 1},
                    "maxOutputTokens": {"type": "number", "minimum": 1},
                },
            },
        },
    })
}

fn attachment_ref_json_schema() -> Value {
    json!({
        "type": "object",
        "required": ["id", "kind"],
        "additionalProperties": false,
        "properties": {
            "id": {"type": "string", "minLength": 1},
            "kind": {"enum": ["local_file", "resource", "inline"]},
            "uri": {"type": "string"},
            "path": {"type": "string"},
            "mimeType": {"type": "string"},
            "sizeBytes": {"type": "number"},
            "sha256": {"type": "string"},
            "placeholder": {"type": "string"},
        },
    })
}

fn model_message_content_block_json_schema() -> Value {
    json!({
        "oneOf": [
            {
                "type": "object",
                "required": ["type", "toolName"],
                "additionalProperties": false,
                "properties": {
                    "type": {"enum": ["tool_reference"]},
                    "toolName": {"type": "string", "minLength": 1},
                },
            },
            {
                "type": "object",
                "required": ["type", "text"],
                "additionalProperties": false,
                "properties": {
                    "type": {"enum": ["text"]},
                    "text": {"type": "string"},
                },
            },
            {
                "type": "object",
                "required": ["type", "text"],
                "additionalProperties": false,
                "properties": {
                    "type": {"enum": ["reasoning"]},
                    "text": {"type": "string"},
                    "providerOptions": {"type": "object"},
                },
            },
            {
                "type": "object",
                "required": ["type", "mediaType", "dataUrl"],
                "additionalProperties": false,
                "properties": {
                    "type": {"enum": ["image"]},
                    "mediaType": {"type": "string", "minLength": 1},
                    "dataUrl": {"type": "string", "minLength": 1},
                    "detail": {"enum": ["auto", "low", "high", "original"]},
                    "source": attachment_ref_json_schema(),
                },
            },
            {
                "type": "object",
                "required": ["type", "mediaType", "dataUrl"],
                "additionalProperties": false,
                "properties": {
                    "type": {"enum": ["video"]},
                    "mediaType": {"type": "string", "minLength": 1},
                    "dataUrl": {"type": "string", "minLength": 1},
                    "source": attachment_ref_json_schema(),
                },
            },
            {
                "type": "object",
                "required": ["type", "mediaType"],
                "additionalProperties": false,
                "properties": {
                    "type": {"enum": ["file"]},
                    "mediaType": {"type": "string", "minLength": 1},
                    "name": {"type": "string"},
                    "uri": {"type": "string"},
                    "dataUrl": {"type": "string"},
                    "text": {"type": "string"},
                    "source": attachment_ref_json_schema(),
                },
            },
            {
                "type": "object",
                "required": ["type", "uri"],
                "additionalProperties": false,
                "properties": {
                    "type": {"enum": ["resource_link"]},
                    "uri": {"type": "string", "minLength": 1},
                    "name": {"type": "string"},
                    "title": {"type": "string"},
                },
            },
        ],
    })
}

fn model_message_content_json_schema() -> Value {
    json!({
        "oneOf": [
            {"type": "string"},
            {"type": "array", "items": model_message_content_block_json_schema()},
        ],
    })
}

/// `modelInputMessageJsonSchema`.
pub fn model_input_message_json_schema() -> Value {
    json!({
        "type": "object",
        "required": ["role", "content"],
        "additionalProperties": false,
        "properties": {
            "role": {"enum": ["system", "user", "assistant", "tool"]},
            "content": model_message_content_json_schema(),
            "cacheControl": {
                "type": "object",
                "required": ["type"],
                "additionalProperties": false,
                "properties": {
                    "type": {"enum": ["ephemeral"]},
                    "ttl": {"enum": ["5m", "1h"]},
                    "scope": {"enum": ["global", "org"]},
                },
            },
            "toolCalls": {"type": "array"},
            "toolCallId": {"type": "string"},
            "toolName": {"type": "string"},
            "isError": {"type": "boolean"},
            "providerId": {"type": "string", "minLength": 1},
            "modelId": {"type": "string", "minLength": 1},
        },
    })
}

fn model_tool_choice_json_schema() -> Value {
    json!({
        "oneOf": [
            {"enum": ["auto", "none", "required"]},
            {
                "type": "object",
                "required": ["type", "toolName"],
                "additionalProperties": false,
                "properties": {
                    "type": {"enum": ["tool"]},
                    "toolName": {"type": "string", "minLength": 1},
                },
            },
        ],
    })
}

/// `modelTextRequestJsonSchema`.
pub fn model_text_request_json_schema() -> Value {
    json!({
        "type": "object",
        "required": ["messages"],
        "additionalProperties": false,
        "properties": {
            "messages": {"type": "array", "items": model_input_message_json_schema()},
            "tools": {"type": "array"},
            "toolChoice": model_tool_choice_json_schema(),
            "temperature": {"type": "number"},
            "maxOutputTokens": {"type": "number"},
            "topP": {"type": "number"},
            "topK": {"type": "number"},
            "presencePenalty": {"type": "number"},
            "frequencyPenalty": {"type": "number"},
            "stopSequences": {"type": "array", "items": {"type": "string"}},
            "seed": {"type": "number"},
            "responseJsonSchema": {"type": "object"},
            "providerOptions": {"type": "object"},
            "metadata": {"type": "object"},
        },
    })
}

/// `modelNetworkStatusEventJsonSchema`.
pub fn model_network_status_event_json_schema() -> Value {
    let transports: Vec<&str> = ModelTransportKind::ALL.iter().map(|t| t.as_str()).collect();
    let reasons: Vec<&str> = ModelFailureReason::ALL.iter().map(|r| r.as_str()).collect();
    json!({
        "type": "object",
        "required": [
            "type",
            "timestamp",
            "traceId",
            "requestId",
            "model",
            "transport",
            "attempt",
            "maxAttempts",
        ],
        "additionalProperties": true,
        "properties": {
            "type": {
                "enum": [
                    "model_request_started",
                    "model_request_completed",
                    "model_request_failed",
                    "model_retry_scheduled",
                    "model_stream_stalled",
                ],
            },
            "timestamp": {"type": "string", "minLength": 1},
            "traceId": {"type": "string", "minLength": 1},
            "sessionId": {"type": "string", "minLength": 1},
            "turnId": {"type": "string", "minLength": 1},
            "querySource": {"type": "string", "minLength": 1},
            "requestId": {"type": "string", "minLength": 1},
            "model": model_selection_json_schema(),
            "transport": {"enum": transports},
            "attempt": {"type": "number", "minimum": 1},
            // 0 = an unbounded retry budget, so the lower bound is 0, not 1.
            "maxAttempts": {"type": "number", "minimum": 0},
            "delayMs": {"type": "number", "minimum": 0},
            "durationMs": {"type": "number", "minimum": 0},
            "idleMs": {"type": "number", "minimum": 0},
            "nextAttempt": {"type": "number", "minimum": 1},
            "reason": {"enum": reasons},
            "retryable": {"type": "boolean"},
            "message": {"type": "string"},
            "statusCode": {"type": "number"},
            "requestHeaders": {
                "type": "object",
                "additionalProperties": {"type": "string"},
            },
            "responseHeaders": {
                "type": "object",
                "additionalProperties": {"type": "string"},
            },
            "requestHeaderCount": {"type": "number", "minimum": 0},
            "responseHeaderCount": {"type": "number", "minimum": 0},
            "streamRecovery": {
                "type": "object",
                "required": ["attemptId", "retryNumber", "maxRetries"],
                "additionalProperties": false,
                "properties": {
                    "attemptId": {"type": "string", "minLength": 1},
                    "retryNumber": {"type": "number", "minimum": 1},
                    "maxRetries": {"type": "number", "minimum": 0},
                    "recoveredFromRequestId": {"type": "string", "minLength": 1},
                    "anchorId": {"type": "string", "minLength": 1},
                },
            },
            "timeoutMs": {"type": "number", "minimum": 0},
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(value: Value) -> ModelUsage {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn ids_are_trimmed_and_non_empty() {
        assert_eq!(
            create_model_provider_id("  anthropic ").unwrap(),
            "anthropic"
        );
        let error = create_model_id(" \u{feff} ").unwrap_err();
        assert_eq!(error.code, ModelErrorCode::InvalidModelSelection);
        assert_eq!(error.message, "Model id is empty");
        assert_eq!(
            create_model_provider_id("").unwrap_err().message,
            "Model provider id is empty"
        );
    }

    #[test]
    fn content_to_text_matches_block_rules() {
        let content: ModelMessageContent = serde_json::from_value(json!([
            {"type": "text", "text": "hello"},
            {"type": "reasoning", "text": "hidden"},
            {"type": "tool_reference", "toolName": "Grep"},
            {"type": "image", "mediaType": "image/png", "dataUrl": "data:", "source": {"id": "a", "kind": "inline", "placeholder": "shot.png"}},
            {"type": "video", "mediaType": "video/mp4", "dataUrl": "data:"},
            {"type": "file", "mediaType": "text/plain", "text": ""},
            {"type": "file", "mediaType": "text/plain", "text": "body"},
            {"type": "resource_link", "uri": "file:///x", "name": "x"}
        ]))
        .unwrap();
        assert_eq!(
            model_message_content_to_text(&content),
            "hello\n\nGrep\n\n[Attached image/png: shot.png]\n\n[Attached video/mp4]\n\n\
             [Attached text/plain]\n\nbody\n\n[Resource: x]"
        );
        assert_eq!(
            model_message_content_to_text(&ModelMessageContent::Text("plain".into())),
            "plain"
        );
    }

    #[test]
    fn usage_arithmetic() {
        assert_eq!(get_model_usage_total_tokens(None), 0);
        assert_eq!(
            get_model_usage_total_tokens(Some(&usage(
                json!({"cacheReadTokens": 3, "cacheWriteTokens": 4, "outputTokens": 5})
            ))),
            12
        );
        assert_eq!(
            get_model_usage_total_tokens(Some(&usage(
                json!({"inputTokens": 1, "totalTokens": 99})
            ))),
            99
        );
        assert_eq!(
            get_model_usage_input_window_tokens(Some(&usage(
                json!({"inputTokens": 10, "cacheReadTokens": 50})
            ))),
            Some(10)
        );
        assert_eq!(
            get_model_usage_input_window_tokens(Some(&usage(
                json!({"totalTokens": 30, "outputTokens": 40})
            ))),
            Some(0)
        );
        assert_eq!(
            get_model_usage_input_window_tokens(Some(&usage(
                json!({"cacheReadTokens": 2, "cacheWriteTokens": 3})
            ))),
            Some(5)
        );
        assert_eq!(
            get_model_usage_input_window_tokens(Some(&usage(json!({})))),
            None
        );
        assert_eq!(
            get_model_usage_context_tokens(Some(&usage(
                json!({"inputTokens": 10, "outputTokens": 5})
            ))),
            Some(15)
        );
        assert_eq!(
            get_model_usage_context_tokens(Some(&usage(
                json!({"outputTokens": 0, "totalTokens": 0})
            ))),
            None
        );
    }

    #[test]
    fn usage_summary_skips_empty_usages() {
        assert_eq!(create_model_usage_summary(&[ModelUsage::default()]), None);
        let summary = create_model_usage_summary(&[
            usage(json!({"inputTokens": 10, "outputTokens": 2, "serverToolUse": {"webSearchRequests": 1}})),
            ModelUsage::default(),
            usage(json!({"totalTokens": 7, "reasoningTokens": 3, "serverToolUse": {"webFetchRequests": 2}})),
        ])
        .unwrap();
        assert_eq!(
            serde_json::to_string(&summary).unwrap(),
            // Pinned from the original (lanes/o4/probe.ts, `usageSummary`), key order included.
            r#"{"source":"provider","modelRequestCount":2,"inputTokens":10,"outputTokens":2,"totalTokens":19,"cacheReadTokens":0,"cacheWriteTokens":0,"reasoningTokens":3,"webFetchRequests":2,"webSearchRequests":1}"#
        );
    }

    #[test]
    fn stream_events_round_trip() {
        let cases = [
            json!({"type": "start"}),
            json!({"type": "compact_stream_boundary", "boundary": "provider_response_start"}),
            json!({"type": "compact_stream_boundary", "boundary": "provider_content_block_start", "blockType": null, "index": 0}),
            json!({"type": "text_delta", "text": "x"}),
            json!({"type": "tool_call", "toolCall": {"id": "1", "name": "Read", "input": {}}}),
            json!({"type": "finish", "finishReason": "stop", "usage": {"inputTokens": 1}}),
        ];
        for case in cases {
            let event: ModelStreamEvent = serde_json::from_value(case.clone()).unwrap();
            assert_eq!(serde_json::to_value(&event).unwrap(), case);
        }
    }

    /// Every recorded status event of the original, read and written again, is the same text.
    #[test]
    fn network_status_events_keep_the_recorded_key_orders() {
        let mut rows = 0;
        for line in include_str!("../../../../lanes/t23/status_events_probe.out").lines() {
            let mut row: Value = serde_json::from_str(line).unwrap();
            if row[0] != "event" {
                continue;
            }
            rows += 1;
            // The transport stub's calls outside `call: ...` have no `operationId` from the
            // caller: an agent step the runtime never sends (see `wire_keys` there).
            let compare_call = row[1].as_str().unwrap().contains("call: ");
            let recorded = row[2].take();
            let event: ModelNetworkStatusEvent = serde_json::from_value(recorded.clone()).unwrap();
            let mut written: Value =
                serde_json::from_str(&serde_json::to_string(&event).unwrap()).unwrap();
            assert_eq!(written, recorded, "{line}");
            if !compare_call {
                written["modelCall"] = recorded["modelCall"].clone();
            }
            assert_eq!(written.to_string(), recorded.to_string(), "{line}");
        }
        assert_eq!(rows, 76);
    }

    /// Failures with `providerRequestId` and `usage`, and the observations published for a
    /// completed and a failed request (lanes/t23/wire_orders_probe.out).
    #[test]
    fn observations_and_failures_keep_the_recorded_key_orders() {
        let rows: Vec<Value> = include_str!("../../../../lanes/t23/wire_orders_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .filter(|row: &Value| row[0] != "rules")
            .collect();
        assert_eq!(rows.len(), 10);
        // `modelCall` is written in the runtime's order, as in the test above.
        let text = |mut event: Value| {
            event["modelCall"] = Value::Null;
            event.to_string()
        };
        for row in &rows {
            let event: ModelNetworkStatusEvent = serde_json::from_value(row[2].clone()).unwrap();
            let written = serde_json::from_str(&serde_json::to_string(&event).unwrap()).unwrap();
            assert_eq!(text(written), text(row[2].clone()));
            let ModelNetworkStatusEvent::ModelRequestObservation(observed) = &event else {
                continue;
            };
            // The same event built from its terminal event.
            let mut terminal = row[2].clone();
            terminal["type"] = row[1].clone();
            terminal.as_object_mut().unwrap().remove("observation");
            let terminal: ModelNetworkStatusEvent = serde_json::from_value(terminal).unwrap();
            let built =
                ModelRequestObservationStatusEvent::of(&terminal, observed.observation.clone());
            let built = ModelNetworkStatusEvent::ModelRequestObservation(built);
            assert_eq!(
                text(serde_json::to_value(&built).unwrap()),
                text(row[2].clone())
            );
        }
    }

    #[test]
    fn network_status_event_is_tagged_and_flattened() {
        let value = json!({
            "type": "model_retry_scheduled",
            "timestamp": "2026-01-01T00:00:00.000Z",
            "traceId": "t",
            "requestId": "r",
            "providerId": "p",
            "modelId": "m",
            "transport": "sse",
            "attempt": 1,
            "maxAttempts": 0,
            "delayMs": 500,
            "nextAttempt": 2,
            "reason": "rate_limited",
            "message": "slow down"
        });
        let event: ModelNetworkStatusEvent = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(event.type_str(), "model_retry_scheduled");
        assert_eq!(event.base().max_attempts, 0);
        assert_eq!(serde_json::to_value(&event).unwrap(), value);
    }

    #[test]
    fn tool_choice_accepts_strings_and_objects() {
        let auto: ModelToolChoice = serde_json::from_value(json!("auto")).unwrap();
        assert_eq!(auto, ModelToolChoice::Mode(ModelToolChoiceMode::Auto));
        let value = json!({"type": "tool", "toolName": "Read"});
        let tool: ModelToolChoice = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&tool).unwrap(), value);
    }

    #[test]
    fn network_status_schema_lists_enum_values_in_order() {
        let schema = model_network_status_event_json_schema();
        assert_eq!(
            schema["properties"]["transport"]["enum"],
            json!(["http", "sse", "websocket"])
        );
        assert_eq!(
            schema["properties"]["reason"]["enum"][9],
            json!("offpeak_queued")
        );
        assert_eq!(
            schema["properties"]["reason"]["enum"][10],
            json!("auth_failed")
        );
    }
}
