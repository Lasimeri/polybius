//! Port of `packages/shared/src/zcode-protocol-v4/snapshot.ts`: the `ConversationSnapshot`
//! (area A: session state keys; area B: the rows window).
//!
//! The update semantics of area A is field-level whole replacement (`state.updated`), never a
//! deep merge: deep merging is the mother of chaos.
//!
//! Differences from the TypeScript:
//! - The types inferred from the schemas are written out, with named enums for inline
//!   `z.enum`s. `ActionAvailability` (a union discriminated by the boolean `allowed`) is one
//!   struct whose `reasonCode` is present exactly when `allowed` is false (the schema enforces
//!   it). `QueueItem` repeats the fields of `ConversationInputIntent` with its narrowed
//!   `dispatch`.
//! - The pending interaction payload union dispatches on `kind`; the permission payload's
//!   `display` uses `.optional().catch_(null)` (see rows.rs).
//! - Defaults (`meta`, `modelTransition`, `workspaceHookAdmission`, the goal state defaults) are
//!   serde defaults on the typed fields as well as schema defaults.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zc_json::maybe::Maybe;
use zc_schema::schema::{
    Schema, array, boolean, enum_, literal, number, object, record, string, unknown,
};
use zc_schema::{IssueSpec, PathSegment};

use crate::bots::BotGroupInputSource;
use crate::conversation_selection::ConversationSelectionText;
use crate::highspeed::HighspeedMessageMeta;
use crate::model_selection::ModelSelection;
use crate::zcode_protocol_legacy_types::{
    ZCodeContextUsageBreakdownItem, ZCodeInteractionRequestOrigin, ZCodePermissionResponse,
    ZCodeSessionContextCacheUsage, zcode_context_usage_breakdown_schema,
    zcode_interaction_request_origin_schema, zcode_permission_response_schema,
    zcode_session_context_cache_usage_schema,
};
use crate::zcode_protocol_v4::attachment_ref::AttachmentRef;
use crate::zcode_protocol_v4::core::timestamp_schema;
use crate::zcode_protocol_v4::input_intent::{
    ConversationInputDelivery, ConversationInputKind, ConversationInputOrder,
    ConversationInputProvenance, ConversationInputSource, ConversationInputSteer,
    conversation_input_dispatch_schema, conversation_input_intent_schema,
};
use crate::zcode_protocol_v4::rows::{ConversationRow, conversation_row_schema};
use crate::zcode_protocol_v4::shared_context_ref::SharedContextRef;
use crate::zcode_protocol_v4::submission::SubmissionMode;
use crate::zcode_protocol_v4::tool_display::{ToolCallDisplay, tool_call_display_schema};
use crate::zcode_protocol_v4::workflow_runs::{WorkflowRunsState, workflow_runs_state_schema};
use crate::zcode_protocol_v4::workspace_hook_review::{
    WorkspaceHookReviewRequestPayload, workspace_hook_review_request_payload_schema,
};
use crate::zcode_task_types_core::{ZCodeInputOrigin, literal_tag, tagged_union};

pub use crate::zcode_protocol_v4::session_config::{
    SessionConfigState, SessionModelTransition, session_config_state_schema,
    session_model_transition_schema,
};
/// The read-only source marker of a shared import.
///
/// The shared_context body is only for the model and cannot be forged into a session bubble
/// through a userInput row; this additive metadata lets the desktop still tell the user in the
/// new session where the context came from.
pub use crate::zcode_protocol_v4::shared_context_import::{
    SharedContextImportState, shared_context_import_state_schema,
};

// ── SessionControl ──

/// The phase of a session (`sessionPhaseSchema`).
pub fn session_phase_schema() -> Schema {
    enum_(&[
        // The draft ruling stays: memory only, visible in sessions-index, no row, never
        // persisted, gone when the CLI restarts; firstInput arrives -> prewarming / running.
        "draft",
        "prewarming",
        "running",
        "completedSuccess",
        "completedInterrupted",
        "error",
    ])
}

/// The type inferred from [`session_phase_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionPhase {
    /// Draft.
    Draft,
    /// Prewarming.
    Prewarming,
    /// Running.
    Running,
    /// Completed successfully.
    CompletedSuccess,
    /// Completed by interruption.
    CompletedInterrupted,
    /// Error.
    Error,
}

/// What a stop targets (`stopTargetKindSchema`).
pub fn stop_target_kind_schema() -> Schema {
    enum_(&[
        "assistant",
        "tool",
        "subagent",
        "compact",
        "goalVerifier",
        "goalContinuation",
        "turnSteer",
        "mixed",
        "unknown",
    ])
}

/// The type inferred from [`stop_target_kind_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StopTargetKind {
    /// The assistant.
    Assistant,
    /// A tool.
    Tool,
    /// A subagent.
    Subagent,
    /// A compaction.
    Compact,
    /// The goal verifier.
    GoalVerifier,
    /// A goal continuation.
    GoalContinuation,
    /// A turn steer.
    TurnSteer,
    /// Several.
    Mixed,
    /// Unknown.
    Unknown,
}

/// A summary of active work (`activeWorkSummarySchema`).
pub fn active_work_summary_schema() -> Schema {
    object([
        (
            "kind",
            enum_(&[
                "primaryTurn",
                "foregroundSubagent",
                "compact",
                "goalVerifier",
                "goalContinuation",
                "turnSteer",
            ]),
        ),
        ("foregroundExecutionId", string().min(1).optional()),
        ("sourceCommandId", string().min(1).optional()),
        ("startedAt", timestamp_schema()),
    ])
}

/// The kind of active work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ActiveWorkKind {
    /// The primary turn.
    PrimaryTurn,
    /// A foreground subagent.
    ForegroundSubagent,
    /// A compaction.
    Compact,
    /// The goal verifier.
    GoalVerifier,
    /// A goal continuation.
    GoalContinuation,
    /// A turn steer.
    TurnSteer,
}

/// The type inferred from [`active_work_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveWorkSummary {
    /// The kind.
    pub kind: ActiveWorkKind,
    /// The foreground execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground_execution_id: Option<String>,
    /// The source command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_command_id: Option<String>,
    /// Started at.
    pub started_at: i64,
}

/// The attribution of an error (`errorAttributionSchema`). Error codes are fault.*, proto.* and
/// guard.*.
pub fn error_attribution_schema() -> Schema {
    object([
        (
            "source",
            enum_(&["provider", "runtime", "tool", "network"]).optional(),
        ),
        ("reason", string().min(1).max(160).optional()),
        (
            "errorPhase",
            enum_(&[
                "prepare",
                "configuration",
                "connect",
                "response",
                "stream",
                "parse",
                "validation",
                "unhandled",
            ])
            .optional(),
        ),
        (
            "exceptionKind",
            enum_(&[
                "api_call",
                "generic",
                "protocol",
                "provider_business",
                "transport",
                "type_error",
                "validation",
            ])
            .optional(),
        ),
        ("providerId", string().min(1).max(160).optional()),
        ("modelId", string().min(1).max(160).optional()),
        ("providerKind", string().min(1).max(160).optional()),
        ("transport", enum_(&["http", "sse", "websocket"]).optional()),
        ("statusCode", number().int().min(100).max(599).optional()),
        ("providerErrorCode", string().min(1).max(160).optional()),
        ("retryable", boolean().optional()),
        ("highspeedCardId", string().nullable().optional()),
        ("highspeedFallbackUnavailable", boolean().optional()),
    ])
    .strict()
}

/// Where an error came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ErrorSource {
    /// The provider.
    Provider,
    /// The runtime.
    Runtime,
    /// A tool.
    Tool,
    /// The network.
    Network,
}

/// The phase an error happened in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ErrorPhase {
    /// Preparing.
    Prepare,
    /// Configuration.
    Configuration,
    /// Connecting.
    Connect,
    /// The response.
    Response,
    /// The stream.
    Stream,
    /// Parsing.
    Parse,
    /// Validation.
    Validation,
    /// Unhandled.
    Unhandled,
}

/// The kind of exception behind an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorExceptionKind {
    /// An API call.
    ApiCall,
    /// Generic.
    Generic,
    /// Protocol.
    Protocol,
    /// A provider business error.
    ProviderBusiness,
    /// Transport.
    Transport,
    /// A type error.
    TypeError,
    /// Validation.
    Validation,
}

/// The transport of a provider request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ErrorTransport {
    /// HTTP.
    Http,
    /// Server-sent events.
    Sse,
    /// WebSocket.
    Websocket,
}

/// The type inferred from [`error_attribution_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorAttribution {
    /// The source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ErrorSource>,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_phase: Option<ErrorPhase>,
    /// The exception kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception_kind: Option<ErrorExceptionKind>,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// The provider kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_kind: Option<String>,
    /// The transport.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<ErrorTransport>,
    /// The HTTP status (100..=599).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_code: Option<u64>,
    /// The provider's error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_error_code: Option<String>,
    /// Retryable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    /// string = this Highspeed card was used, null = explicitly not used, absent = an old agent
    /// did not publish it.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub highspeed_card_id: Maybe<String>,
    /// true = this turn's Highspeed failure hit the fallback declaration but no fallback target
    /// was available; the renderer then voids the matching card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highspeed_fallback_unavailable: Option<bool>,
}

/// The error of a session (`sessionErrorInfoSchema`).
pub fn session_error_info_schema() -> Schema {
    object([
        ("code", string()),
        ("message", string()),
        ("recoverable", boolean()),
        ("at", timestamp_schema()),
        ("source", enum_(&["provider", "runtime", "tool", "network"])),
        ("traceId", string().optional()),
        ("detail", string().optional()),
        ("underlyingErrorMessage", string().optional()),
        ("underlyingErrorDetail", string().optional()),
        ("attribution", error_attribution_schema().optional()),
    ])
}

/// The type inferred from [`session_error_info_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionErrorInfo {
    /// The code.
    pub code: String,
    /// The message.
    pub message: String,
    /// Recoverable.
    pub recoverable: bool,
    /// When.
    pub at: i64,
    /// The source.
    pub source: ErrorSource,
    /// The trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// The detail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The underlying error message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlying_error_message: Option<String>,
    /// The underlying error detail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlying_error_detail: Option<String>,
    /// The attribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<ErrorAttribution>,
}

/// The API retry state (`apiRetryStateSchema`).
pub fn api_retry_state_schema() -> Schema {
    object([
        ("attempt", number()),
        ("maxAttempts", number()),
        ("nextRetryAt", timestamp_schema()),
        ("reasonCode", string()),
    ])
}

/// The type inferred from [`api_retry_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiRetryState {
    /// The attempt.
    pub attempt: u64,
    /// The maximum attempts.
    pub max_attempts: u64,
    /// When the next retry happens.
    pub next_retry_at: i64,
    /// The reason.
    pub reason_code: String,
}

/// The session control (`sessionControlSchema`).
pub fn session_control_schema() -> Schema {
    object([
        ("phase", session_phase_schema()),
        // Derived (= phase in completed*), kept for UI convenience.
        ("sessionEnded", boolean()),
        ("canStop", boolean()),
        ("stopState", enum_(&["idle", "stoppable", "stopping"])),
        ("stopTargetKind", stop_target_kind_schema()),
        // For light evidence / hover hints; the UI must not derive flags from it.
        // hasBackgroundWork is not in the payload: clients derive it in one line from
        // backgroundWorks.some(w => w.status === "running").
        ("activeWorks", array(active_work_summary_schema())),
        ("lastError", session_error_info_schema().nullable()),
        ("apiRetry", api_retry_state_schema().nullable()),
    ])
}

/// The stop state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StopState {
    /// Idle.
    Idle,
    /// Stoppable.
    Stoppable,
    /// Stopping.
    Stopping,
}

/// The type inferred from [`session_control_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionControl {
    /// The phase.
    pub phase: SessionPhase,
    /// Derived: the session ended.
    pub session_ended: bool,
    /// Whether stop is possible.
    pub can_stop: bool,
    /// The stop state.
    pub stop_state: StopState,
    /// What a stop targets.
    pub stop_target_kind: StopTargetKind,
    /// The active works.
    pub active_works: Vec<ActiveWorkSummary>,
    /// The last error.
    pub last_error: Option<SessionErrorInfo>,
    /// The API retry.
    pub api_retry: Option<ApiRetryState>,
}

// ── availability and inputRouting ──

/// Whether an action is available (`actionAvailabilitySchema`).
pub fn action_availability_schema() -> Schema {
    zc_schema::discriminated_union(
        "allowed",
        vec![
            object([("allowed", literal(true))]),
            // reasonCode = the product-protocol guard id, driving the disabled tooltip.
            object([("allowed", literal(false)), ("reasonCode", string())]),
        ],
    )
}

/// The type inferred from [`action_availability_schema`]: `reasonCode` is present exactly when
/// `allowed` is false.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionAvailability {
    /// Allowed.
    pub allowed: bool,
    /// The guard id when not allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
}

/// The availability of session actions (`sessionActionAvailabilitySchema`).
pub fn session_action_availability_schema() -> Schema {
    object([
        ("fork", action_availability_schema()),
        ("compact", action_availability_schema()),
        ("switchModelConfig", action_availability_schema()),
        ("setFollowupMode", action_availability_schema()),
        ("queueEdit", action_availability_schema()),
        ("sendQueuedNow", action_availability_schema()),
        ("pauseGoal", action_availability_schema()),
        ("resumeGoal", action_availability_schema()),
    ])
}

/// The type inferred from [`session_action_availability_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionActionAvailability {
    /// Fork.
    pub fork: ActionAvailability,
    /// Compact.
    pub compact: ActionAvailability,
    /// Switch the model configuration.
    pub switch_model_config: ActionAvailability,
    /// Set the follow-up mode.
    pub set_followup_mode: ActionAvailability,
    /// Edit the queue.
    pub queue_edit: ActionAvailability,
    /// Send a queued item now.
    pub send_queued_now: ActionAvailability,
    /// Pause the goal.
    pub pause_goal: ActionAvailability,
    /// Resume the goal.
    pub resume_goal: ActionAvailability,
}

/// The input routing (`inputRoutingSchema`).
pub fn input_routing_schema() -> Schema {
    object([
        // choice: when held (completed + queue > 0 + autoDrain = false) input is not queued
        // silently; the client offers "clear the queue and send / keep the queue and send now".
        (
            "mode",
            enum_(&["startNow", "enqueue", "guide", "reject", "choice"]),
        ),
        // Required for mode=reject; optional for enqueue / guide / choice (such as why a guide
        // fell back).
        ("reasonCode", string().optional()),
    ])
}

/// The input routing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InputRoutingMode {
    /// Start now.
    StartNow,
    /// Enqueue.
    Enqueue,
    /// Guide.
    Guide,
    /// Reject.
    Reject,
    /// Let the user choose.
    Choice,
}

/// The type inferred from [`input_routing_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputRouting {
    /// The mode.
    pub mode: InputRoutingMode,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
}

// ── meta (session-level meta information: the title). renameSession / automatic titles land
// here. ──

/// The session meta (`sessionMetaStateSchema`).
pub fn session_meta_state_schema() -> Schema {
    object([
        ("title", string()),
        // default = unnamed; generated = generated by the model; custom = renamed explicitly by
        // the user (no longer overwritten by automatic titles).
        ("titleSource", enum_(&["default", "generated", "custom"])),
    ])
}

/// Where a session title came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionTitleSource {
    /// Unnamed.
    #[default]
    Default,
    /// Generated by the model.
    Generated,
    /// Renamed by the user.
    Custom,
}

/// The type inferred from [`session_meta_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMetaState {
    /// The title.
    pub title: String,
    /// Where it came from.
    pub title_source: SessionTitleSource,
}

// ── usage. Conflation: unchanged values are not sent ──

/// The session usage (`sessionUsageStateSchema`).
pub fn session_usage_state_schema() -> Schema {
    object([
        (
            "contextWindow",
            object([
                ("usedTokens", number()),
                ("maxTokens", number()),
                ("autoCompactThresholdTokens", number().nullable()),
                (
                    "cache",
                    zcode_session_context_cache_usage_schema().optional(),
                ),
                (
                    "breakdown",
                    zcode_context_usage_breakdown_schema().optional(),
                ),
            ])
            .nullable(),
        ),
        (
            "cumulative",
            object([
                ("inputTokens", number()),
                ("outputTokens", number()),
                ("cacheReadTokens", number()),
                ("cacheWriteTokens", number()),
            ]),
        ),
    ])
}

/// The context window usage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionContextWindowUsage {
    /// Tokens in use.
    pub used_tokens: u64,
    /// The window.
    pub max_tokens: u64,
    /// The auto compact threshold.
    pub auto_compact_threshold_tokens: Option<u64>,
    /// The cache usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<ZCodeSessionContextCacheUsage>,
    /// The per-source breakdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breakdown: Option<Vec<ZCodeContextUsageBreakdownItem>>,
}

/// The cumulative usage.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCumulativeUsage {
    /// Input tokens.
    pub input_tokens: u64,
    /// Output tokens.
    pub output_tokens: u64,
    /// Cache read tokens.
    pub cache_read_tokens: u64,
    /// Cache write tokens.
    pub cache_write_tokens: u64,
}

/// The type inferred from [`session_usage_state_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUsageState {
    /// The context window.
    pub context_window: Option<SessionContextWindowUsage>,
    /// The cumulative usage.
    pub cumulative: SessionCumulativeUsage,
}

// ── queue (not persisted; ruling: lost when the CLI process dies, the client reconciles and
// the user decides whether to resend) ──

/// One queue item (`queueItemSchema`).
pub fn queue_item_schema() -> Schema {
    conversation_input_intent_schema().extend([
        (
            "dispatch",
            conversation_input_dispatch_schema()
                .extend([("state", enum_(&["queued", "reserved", "promoting"]))]),
        ),
        ("toolDisallowlist", array(string().min(1)).optional()),
    ])
}

/// The dispatch state of a queue item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueItemDispatchState {
    /// Queued.
    Queued,
    /// Reserved.
    Reserved,
    /// Promoting.
    Promoting,
}

/// The dispatch of a queue item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItemDispatch {
    /// The state.
    pub state: QueueItemDispatchState,
    /// The reservation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reservation_id: Option<String>,
}

/// The type inferred from [`queue_item_schema`]: an input intent with a narrowed dispatch and a
/// tool disallow list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    /// Where the input came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_origin: Option<ZCodeInputOrigin>,
    /// The bot group source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_group_source: Option<BotGroupInputSource>,
    /// The quoted conversation selections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_quotes: Option<Vec<ConversationSelectionText>>,
    /// The source command.
    pub source_command_id: String,
    /// The queue item.
    pub queue_item_id: String,
    /// The client.
    pub client_id: String,
    /// The kind.
    pub kind: ConversationInputKind,
    /// The text.
    pub text: String,
    /// The attachments.
    #[serde(default)]
    pub attachments: Vec<AttachmentRef>,
    /// The model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The submission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<SubmissionMode>,
    /// Plan mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    /// Shared context references.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_context_refs: Option<Vec<SharedContextRef>>,
    /// The delivery.
    pub delivery: ConversationInputDelivery,
    /// The order.
    pub order: ConversationInputOrder,
    /// The steer state.
    pub steer: ConversationInputSteer,
    /// The narrowed dispatch.
    pub dispatch: QueueItemDispatch,
    /// When it was admitted.
    pub admitted_at: i64,
    /// The highspeed meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highspeed: Option<HighspeedMessageMeta>,
    /// The provenance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<ConversationInputProvenance>,
    /// The structured source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ConversationInputSource>,
    /// Tools this item may not use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_disallowlist: Option<Vec<String>>,
}

/// The queue (`queueStateSchema`).
pub fn queue_state_schema() -> Schema {
    object([
        ("items", array(queue_item_schema())),
        // false after a stop (the queue pauses); setAutoDrain resumes.
        ("autoDrain", boolean()),
        // Additive: old snapshots without it use the generic paused text; Stop / TurnError may
        // show a reason text.
        (
            "pauseReason",
            enum_(&["stopped", "manual", "error"]).optional(),
        ),
    ])
}

/// Why the queue paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueuePauseReason {
    /// Stopped.
    Stopped,
    /// Paused by hand.
    Manual,
    /// An error.
    Error,
}

/// The type inferred from [`queue_state_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueState {
    /// The items.
    pub items: Vec<QueueItem>,
    /// Whether the queue drains on its own.
    pub auto_drain: bool,
    /// Why it paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_reason: Option<QueuePauseReason>,
}

// ── pendingInteractions (blocking interactions -> state) ──

/// The bound on permission feedback.
pub const MAX_PERMISSION_FEEDBACK_CHARS: usize = 4_096;

/// The option id of the full access option.
pub const PERMISSION_FULL_ACCESS_OPTION_ID: &str = "fullAccess";

fn permission_option_schema() -> Schema {
    object([
        ("optionId", string()),
        ("label", string()),
        (
            "kind",
            enum_(&["allowOnce", "allowAlways", "deny", "custom"]),
        ),
        ("response", zcode_permission_response_schema().optional()),
    ])
}

/// The kind of a permission option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionOptionKind {
    /// Allow once.
    AllowOnce,
    /// Allow always.
    AllowAlways,
    /// Deny.
    Deny,
    /// Custom.
    Custom,
}

/// One option of a permission request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOption {
    /// The option.
    pub option_id: String,
    /// The label.
    pub label: String,
    /// The kind.
    pub kind: PermissionOptionKind,
    /// The response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<ZCodePermissionResponse>,
}

/// The payload of a permission request (`permissionRequestPayloadSchema`).
pub fn permission_request_payload_schema() -> Schema {
    object([
        ("kind", literal("permission")),
        ("toolCallId", string()),
        ("toolName", string()),
        ("summary", string()),
        ("detail", unknown()),
        // Additive: without it in an old snapshot the UI shows no feedback input; the new V4
        // projection may turn it on explicitly.
        ("freeText", boolean().optional()),
        (
            "origin",
            zcode_interaction_request_origin_schema().optional(),
        ),
        // The confirmation preview the tool reports, reusing the row's display projection (the
        // same bounded shape). Absent = a plain text ask. Also ungated: a preview that fails to
        // parse degrades to a plain text ask instead of rejecting the whole snapshot.
        (
            "display",
            tool_call_display_schema().optional().catch_(Value::Null),
        ),
        // An independent additive capability: old UIs ignore it and still only show the
        // original options, with no half-implemented grant entry.
        (
            "fullAccessOption",
            permission_option_schema()
                .extend([
                    ("optionId", literal(PERMISSION_FULL_ACCESS_OPTION_ID)),
                    ("kind", literal("custom")),
                ])
                .optional(),
        ),
        ("options", array(permission_option_schema())),
    ])
}

literal_tag!(
    /// `kind: "permission"`.
    PermissionRequestPayloadKind => "permission"
);

/// The type inferred from [`permission_request_payload_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestPayload {
    /// Always `permission`.
    pub kind: PermissionRequestPayloadKind,
    /// The tool call.
    pub tool_call_id: String,
    /// The tool name.
    pub tool_name: String,
    /// The summary.
    pub summary: String,
    /// The detail.
    #[serde(default)]
    pub detail: Value,
    /// Whether feedback may accompany a deny.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_text: Option<bool>,
    /// The origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ZCodeInteractionRequestOrigin>,
    /// The confirmation preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolCallDisplay>,
    /// The full access option (`optionId: "fullAccess"`, `kind: "custom"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_access_option: Option<PermissionOption>,
    /// The options.
    pub options: Vec<PermissionOption>,
}

/// One option of a user input question (`userInputOptionPayloadSchema`).
pub fn user_input_option_payload_schema() -> Schema {
    object([
        ("value", string()),
        ("label", string()),
        ("description", string().optional()),
        ("preview", string().optional()),
    ])
}

/// The type inferred from [`user_input_option_payload_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserInputOptionPayload {
    /// The value.
    pub value: String,
    /// The label.
    pub label: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// One user input question (`userInputQuestionPayloadSchema`).
pub fn user_input_question_payload_schema() -> Schema {
    object([
        ("question", string()),
        ("header", string()),
        ("options", array(user_input_option_payload_schema())),
        ("multiSelect", boolean().optional()),
    ])
}

/// The type inferred from [`user_input_question_payload_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInputQuestionPayload {
    /// The question.
    pub question: String,
    /// The header.
    pub header: String,
    /// The options.
    pub options: Vec<UserInputOptionPayload>,
    /// Multi select.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi_select: Option<bool>,
}

/// The payload of a user input request (`userInputRequestPayloadSchema`).
pub fn user_input_request_payload_schema() -> Schema {
    object([
        ("kind", literal("userInput")),
        ("prompt", string()),
        ("freeText", boolean()),
        (
            "options",
            array(object([("optionId", string()), ("label", string())])).optional(),
        ),
        // true -> the input box is a password field; the client keeps no draft / history.
        ("sensitive", boolean().optional()),
        ("toolName", string().optional()),
        ("toolCallId", string().optional()),
        ("traceId", string().optional()),
        ("input", unknown().optional()),
        ("schema", unknown().optional()),
        (
            "questions",
            array(user_input_question_payload_schema()).optional(),
        ),
        ("currentQuestionIndex", number().optional()),
        ("answerDrafts", record(string(), array(string())).optional()),
        (
            "origin",
            zcode_interaction_request_origin_schema().optional(),
        ),
    ])
}

literal_tag!(
    /// `kind: "userInput"`.
    UserInputRequestPayloadKind => "userInput"
);

/// A simple option of a user input request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInputRequestOption {
    /// The option.
    pub option_id: String,
    /// The label.
    pub label: String,
}

/// The type inferred from [`user_input_request_payload_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInputRequestPayload {
    /// Always `userInput`.
    pub kind: UserInputRequestPayloadKind,
    /// The prompt.
    pub prompt: String,
    /// Whether free text is allowed.
    pub free_text: bool,
    /// The options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<UserInputRequestOption>>,
    /// A password-like input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitive: Option<bool>,
    /// The tool name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// The tool input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    /// The schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
    /// The questions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<UserInputQuestionPayload>>,
    /// The current question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_question_index: Option<u64>,
    /// Draft answers (`Record<string, string[]>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_drafts: Option<Map<String, Value>>,
    /// The origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ZCodeInteractionRequestOrigin>,
}

/// The automatic resolution of an interaction (`interactionAutoResolutionSchema`).
pub fn interaction_auto_resolution_schema() -> Schema {
    zc_schema::discriminated_union(
        "state",
        vec![
            object([
                ("state", enum_(&["hiddenGrace", "visibleCountdown"])),
                ("startedAt", timestamp_schema()),
                ("visibleAt", timestamp_schema()),
                ("deadlineAt", timestamp_schema()),
            ]),
            object([
                ("state", literal("snoozed")),
                ("startedAt", timestamp_schema()),
                ("snoozedAt", timestamp_schema()),
            ]),
        ],
    )
}

/// The type inferred from [`interaction_auto_resolution_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum InteractionAutoResolution {
    /// Counting down, not visible yet.
    HiddenGrace {
        /// Started at.
        started_at: i64,
        /// When it becomes visible.
        visible_at: i64,
        /// The deadline.
        deadline_at: i64,
    },
    /// Counting down, visible.
    VisibleCountdown {
        /// Started at.
        started_at: i64,
        /// When it became visible.
        visible_at: i64,
        /// The deadline.
        deadline_at: i64,
    },
    /// Snoozed.
    Snoozed {
        /// Started at.
        started_at: i64,
        /// When it was snoozed.
        snoozed_at: i64,
    },
}

/// A pending interaction (`pendingInteractionSchema`).
pub fn pending_interaction_schema() -> Schema {
    object([
        ("interactionId", string()),
        (
            "kind",
            enum_(&["permission", "userInput", "workspaceHookReview"]),
        ),
        // null = session level (such as provider interactions and workspace hook review).
        ("anchorRowId", number().nullable()),
        ("createdAt", timestamp_schema()),
        (
            "autoResolution",
            interaction_auto_resolution_schema().optional(),
        ),
        (
            "payload",
            zc_schema::discriminated_union(
                "kind",
                vec![
                    permission_request_payload_schema(),
                    user_input_request_payload_schema(),
                    workspace_hook_review_request_payload_schema(),
                ],
            ),
        ),
    ])
    .super_refine(|interaction, context| {
        let kind = interaction.get("kind").and_then(Value::as_str);
        let payload = interaction.get("payload");
        let payload_kind = payload.and_then(|p| p.get("kind")).and_then(Value::as_str);
        if kind != payload_kind {
            context.add_issue(
                IssueSpec::custom("pending interaction kind must match payload kind")
                    .path(vec![PathSegment::Key("kind".to_string())]),
            );
        }
        let has_auto_resolution = interaction
            .get("autoResolution")
            .is_some_and(|value| !value.is_null());
        if kind == Some("workspaceHookReview") && has_auto_resolution {
            context.add_issue(
                IssueSpec::custom("workspaceHookReview cannot use AskUserQuestion auto-resolution")
                    .path(vec![PathSegment::Key("autoResolution".to_string())]),
            );
        }
        if payload_kind == Some("workspaceHookReview")
            && interaction.get("interactionId") != payload.and_then(|p| p.get("interactionId"))
        {
            context.add_issue(
                IssueSpec::custom(
                    "workspaceHookReview interaction id must match its immutable payload",
                )
                .path(vec![PathSegment::Key("interactionId".to_string())]),
            );
        }
    })
}

/// The kind of a pending interaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PendingInteractionKind {
    /// A permission request.
    Permission,
    /// A user input request.
    UserInput,
    /// A workspace hook review.
    WorkspaceHookReview,
}

tagged_union! {
    /// The payload of a pending interaction.
    pub enum PendingInteractionPayload("kind") {
        /// A permission request.
        Permission(Box<PermissionRequestPayload>) = "permission",
        /// A user input request.
        UserInput(Box<UserInputRequestPayload>) = "userInput",
        /// A workspace hook review.
        WorkspaceHookReview(Box<WorkspaceHookReviewRequestPayload>) = "workspaceHookReview",
    }
}

/// The type inferred from [`pending_interaction_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingInteraction {
    /// The interaction.
    pub interaction_id: String,
    /// The kind (equals the payload kind).
    pub kind: PendingInteractionKind,
    /// The anchoring row; null = session level.
    pub anchor_row_id: Option<u64>,
    /// Created at.
    pub created_at: i64,
    /// The automatic resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_resolution: Option<InteractionAutoResolution>,
    /// The payload.
    pub payload: PendingInteractionPayload,
}

// ── pendingCommands / backgroundWorks ──

/// The summary of a command state (`commandStateSummarySchema`).
pub fn command_state_summary_schema() -> Schema {
    object([
        ("commandId", string()),
        ("clientId", string()),
        ("type", string()),
        ("state", enum_(&["accepted", "executing"])),
        ("at", timestamp_schema()),
    ])
}

/// The state of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandState {
    /// Accepted.
    Accepted,
    /// Executing.
    Executing,
}

/// The type inferred from [`command_state_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandStateSummary {
    /// The command.
    pub command_id: String,
    /// The client.
    pub client_id: String,
    /// The command type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The state.
    pub state: CommandState,
    /// When.
    pub at: i64,
}

/// The summary of background work (`backgroundWorkSummarySchema`).
pub fn background_work_summary_schema() -> Schema {
    object([
        ("workId", string()),
        // workflow = a workflow run (CreateWorkflow). **The skew cost of adding a value to a
        // closed set**: an old desktop receiving an unknown value fails to parse the whole
        // state.updated patch (an invalid value of a known key is an error, not stripped), the
        // whole frame is rejected by the assembler, and the resync snapshot carries the same
        // value and fails the same way; no graceful degradation. Acceptable only because CLI
        // and desktop ship together.
        ("kind", enum_(&["bash", "subagent", "workflow"])),
        ("title", string()),
        // resultPending = finished, the result waits in the continuation inbox for the
        // foreground to be idle; after delivery the entry disappears (the result becomes a
        // userInput row with origin=backgroundResult).
        (
            "status",
            enum_(&["running", "resultPending", "failed", "cancelled"]),
        ),
        ("startedAt", timestamp_schema()),
        ("endedAt", timestamp_schema().optional()),
        ("cancellable", boolean().optional()),
        ("blocked", boolean().optional()),
        ("anchorRowId", number().nullable()),
        ("childSessionId", string().optional()),
    ])
}

/// The kind of background work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundWorkKind {
    /// A background shell.
    Bash,
    /// A subagent.
    Subagent,
    /// A workflow run.
    Workflow,
}

/// The status of background work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BackgroundWorkStatus {
    /// Running.
    Running,
    /// The result waits for the foreground.
    ResultPending,
    /// Failed.
    Failed,
    /// Cancelled.
    Cancelled,
}

/// The type inferred from [`background_work_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundWorkSummary {
    /// The work.
    pub work_id: String,
    /// The kind.
    pub kind: BackgroundWorkKind,
    /// The title.
    pub title: String,
    /// The status.
    pub status: BackgroundWorkStatus,
    /// Started at.
    pub started_at: i64,
    /// Ended at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// Cancellable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancellable: Option<bool>,
    /// Blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    /// The anchoring row.
    pub anchor_row_id: Option<u64>,
    /// The child session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_session_id: Option<String>,
}

/// A running subagent (`runningSubagentSummarySchema`). The subagent runtime state belongs to
/// the authoritative conversation projection, not a renderer query cache. Ended details stay a
/// cursor query; the snapshot only carries the directory total, so the running count does not
/// depend on query timing.
pub fn running_subagent_summary_schema() -> Schema {
    object([
        ("childSessionId", string()),
        ("agentId", string().optional()),
        ("toolCallId", string().optional()),
        ("subagentType", string()),
        ("title", string()),
        ("summary", string().optional()),
        ("status", enum_(&["running", "waiting", "blocked"])),
        ("startedAt", timestamp_schema().optional()),
    ])
}

/// The status of a running subagent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunningSubagentStatus {
    /// Running.
    Running,
    /// Waiting.
    Waiting,
    /// Blocked.
    Blocked,
}

/// The type inferred from [`running_subagent_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningSubagentSummary {
    /// The child session.
    pub child_session_id: String,
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The subagent type.
    pub subagent_type: String,
    /// The title.
    pub title: String,
    /// The summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// The status.
    pub status: RunningSubagentStatus,
    /// Started at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
}

/// The subagent projection (`subagentProjectionStateSchema`).
pub fn subagent_projection_state_schema() -> Schema {
    object([
        ("revision", number().int().nonnegative()),
        ("childSessionIds", array(string())),
        ("running", array(running_subagent_summary_schema())),
        ("endedTotal", number().int().nonnegative()),
    ])
}

/// The type inferred from [`subagent_projection_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentProjectionState {
    /// The revision.
    pub revision: u64,
    /// All child sessions.
    pub child_session_ids: Vec<String>,
    /// The running subagents.
    pub running: Vec<RunningSubagentSummary>,
    /// How many ended.
    pub ended_total: u64,
}

// ── goal / plan ──

/// One plan item (`planItemSchema`).
pub fn plan_item_schema() -> Schema {
    object([
        ("id", string()),
        ("content", string()),
        ("status", enum_(&["pending", "inProgress", "completed"])),
    ])
}

/// The status of a plan item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanItemStatus {
    /// Pending.
    Pending,
    /// In progress.
    InProgress,
    /// Completed.
    Completed,
}

/// The type inferred from [`plan_item_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    /// The id.
    pub id: String,
    /// The content.
    pub content: String,
    /// The status.
    pub status: PlanItemStatus,
}

/// The plan of one goal iteration (`goalIterationStateSchema`).
pub fn goal_iteration_state_schema() -> Schema {
    object([
        ("iteration", number().int().positive()),
        ("items", array(plan_item_schema())),
        ("updatedAt", timestamp_schema()),
    ])
}

/// The type inferred from [`goal_iteration_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalIterationState {
    /// The iteration (from 1).
    pub iteration: u64,
    /// The items.
    pub items: Vec<PlanItem>,
    /// Updated at.
    pub updated_at: i64,
}

/// The goal state (`goalStateSchema`).
pub fn goal_state_schema() -> Schema {
    object([
        // The defaults only serve old snapshot compatibility; the new projection always
        // carries the current target identity and timing facts.
        ("targetId", string().default_("")),
        ("objective", string()),
        ("summaryTitle", string().nullable().default_(Value::Null)),
        ("timeUsedSeconds", number().int().nonnegative().default_(0)),
        (
            "activeRunStartedAtMs",
            number()
                .int()
                .nonnegative()
                .nullable()
                .default_(Value::Null),
        ),
        // paused: a stop acting on any foreground work forces the target into it
        // (stopPausesActiveGoalTarget). notSatisfied and failed are separate: the first is a
        // valid conclusion, the second a failed verification process.
        (
            "status",
            enum_(&[
                "active",
                "paused",
                "verifying",
                "verified",
                "notSatisfied",
                "failed",
            ]),
        ),
        ("iteration", number()),
        (
            "verifications",
            array(object([
                ("iteration", number()),
                ("outcome", enum_(&["pass", "notSatisfied", "failed"])),
                ("at", timestamp_schema()),
                ("anchorRowId", number().nullable()),
                ("reason", string().optional()),
                ("nextAction", string().optional()),
            ])),
        ),
        (
            "iterations",
            array(goal_iteration_state_schema()).default_(json!([])),
        ),
    ])
}

/// The status of a goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GoalStatus {
    /// Active.
    Active,
    /// Paused.
    Paused,
    /// Verifying.
    Verifying,
    /// Verified.
    Verified,
    /// Not satisfied.
    NotSatisfied,
    /// The verification failed.
    Failed,
}

/// The outcome of a goal verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GoalVerificationOutcome {
    /// Passed.
    Pass,
    /// Not satisfied.
    NotSatisfied,
    /// Failed.
    Failed,
}

/// One goal verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalVerificationEntry {
    /// The iteration.
    pub iteration: u64,
    /// The outcome.
    pub outcome: GoalVerificationOutcome,
    /// When.
    pub at: i64,
    /// The anchoring row.
    pub anchor_row_id: Option<u64>,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The next action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_action: Option<String>,
}

/// The type inferred from [`goal_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalState {
    /// The target (default "").
    #[serde(default)]
    pub target_id: String,
    /// The objective.
    pub objective: String,
    /// The summary title (default null).
    #[serde(default)]
    pub summary_title: Option<String>,
    /// Seconds used (default 0).
    #[serde(default)]
    pub time_used_seconds: u64,
    /// When the active run started (default null).
    #[serde(default)]
    pub active_run_started_at_ms: Option<i64>,
    /// The status.
    pub status: GoalStatus,
    /// The iteration.
    pub iteration: u64,
    /// The verifications.
    pub verifications: Vec<GoalVerificationEntry>,
    /// The iterations (default empty).
    #[serde(default)]
    pub iterations: Vec<GoalIterationState>,
}

/// The plan state (`planStateSchema`).
pub fn plan_state_schema() -> Schema {
    object([
        ("items", array(plan_item_schema())),
        ("updatedAt", timestamp_schema()),
    ])
}

/// The type inferred from [`plan_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanState {
    /// The items.
    pub items: Vec<PlanItem>,
    /// Updated at.
    pub updated_at: i64,
}

// ── Snapshot overview ──

/// The rows window (`rowsWindowSchema`).
pub fn rows_window_schema() -> Schema {
    object([
        // The tail window, rowId ascending.
        ("window", array(conversation_row_schema())),
        // The current total row count (decreases after truncation; only for scrollbar
        // estimates).
        ("totalCount", number()),
        // The rowId of the first row overall; the window's first row equals it <=> at the top
        // (cursor paging test).
        ("firstRowId", number().nullable()),
    ])
}

/// The type inferred from [`rows_window_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowsWindow {
    /// The tail window.
    pub window: Vec<ConversationRow>,
    /// The total row count.
    pub total_count: u64,
    /// The first row id overall.
    pub first_row_id: Option<u64>,
}

/// Soft gate: the session-level admission state of hooks awaiting review
/// (`workspaceHookAdmissionStateSchema`). Shared by the snapshot and StatePatch (delta.ts), so
/// projection patches and snapshot fields have the same shape.
pub fn workspace_hook_admission_state_schema() -> Schema {
    object([
        ("pendingCount", number().int().nonnegative()),
        ("bundleDigest", string()),
        ("workspaceIdentity", string().optional()),
    ])
}

/// The type inferred from [`workspace_hook_admission_state_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookAdmissionSnapshotState {
    /// Hooks awaiting review.
    pub pending_count: u64,
    /// The bundle digest.
    pub bundle_digest: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

/// The runtime initialization (`runtimeInitializationSchema`). Readable cold history does not
/// mean the runtime can execute yet; absence is compatible with old senders.
pub fn runtime_initialization_schema() -> Schema {
    zc_schema::discriminated_union(
        "status",
        vec![
            object([
                ("status", literal("initializing")),
                ("attemptId", string().min(1)),
            ]),
            object([("status", literal("ready")), ("attemptId", string().min(1))]),
            object([
                ("status", literal("failed")),
                ("attemptId", string().min(1)),
                ("reasonCode", string()),
                ("message", string()),
            ]),
        ],
    )
}

/// The type inferred from [`runtime_initialization_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum RuntimeInitialization {
    /// Initializing.
    Initializing {
        /// The attempt.
        attempt_id: String,
    },
    /// Ready.
    Ready {
        /// The attempt.
        attempt_id: String,
    },
    /// Failed.
    Failed {
        /// The attempt.
        attempt_id: String,
        /// The reason.
        reason_code: String,
        /// The message.
        message: String,
    },
}

/// The conversation snapshot (`conversationSnapshotSchema`).
pub fn conversation_snapshot_schema() -> Schema {
    object([
        (
            "runtimeInitialization",
            runtime_initialization_schema().optional(),
        ),
        ("protocolVersion", literal(1)),
        ("sessionId", string()),
        ("logEpoch", string()),
        // The snapshot alignment water mark (= the toSeq of its frame; taken atomically from
        // the in-memory projection).
        ("seq", number()),
        ("revision", number()),
        // Area A.
        ("control", session_control_schema()),
        ("availability", session_action_availability_schema()),
        ("inputRouting", input_routing_schema()),
        // meta was added after the schema was frozen and must carry a default so old snapshots
        // / old senders still parse (a backup branch once made it required, and the shared
        // round-trip test stayed red on that branch).
        (
            "meta",
            session_meta_state_schema().default_(json!({"title": "", "titleSource": "default"})),
        ),
        // Additive: old CLIs / snapshots without it are ordinary sessions.
        (
            "sharedContextImport",
            shared_context_import_state_schema().optional(),
        ),
        ("config", session_config_state_schema()),
        // A persisted stable fact so live clients can recognize one-off hints; old snapshots
        // without it trigger nothing.
        (
            "modelTransition",
            session_model_transition_schema()
                .nullable()
                .default_(Value::Null),
        ),
        ("usage", session_usage_state_schema()),
        ("queue", queue_state_schema()),
        ("pendingInteractions", array(pending_interaction_schema())),
        ("pendingCommands", array(command_state_summary_schema())),
        ("backgroundWorks", array(background_work_summary_schema())),
        // optional only for the wire compatibility of old snapshots; the new CLI always carries
        // it in the initial state and every projection.
        ("subagents", subagent_projection_state_schema().optional()),
        // Cold snapshots must carry workflowRuns: missing it here makes a running run vanish
        // silently after a refresh / reconnect (the detail page goes blank while the run is
        // still in flight). optional also only serves old snapshot wire compatibility.
        ("workflowRuns", workflow_runs_state_schema().optional()),
        ("goal", goal_state_schema().nullable()),
        ("plan", plan_state_schema().nullable()),
        // Soft gate: an additive field that must default to null; old snapshots / senders
        // without it parse to null. The projection sets null when pendingCount === 0 (the hint
        // bar disappears). (The former additive field pluginUiSurfaces was deleted on
        // 2026-09-12; plugin panel widgetState stays in host renderer memory.)
        (
            "workspaceHookAdmission",
            workspace_hook_admission_state_schema()
                .nullable()
                .default_(Value::Null),
        ),
        // Area B.
        ("rows", rows_window_schema()),
    ])
}

fn default_null<T>() -> Option<T> {
    None
}

/// The type inferred from [`conversation_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSnapshot {
    /// The runtime initialization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_initialization: Option<RuntimeInitialization>,
    /// Always 1.
    pub protocol_version: u64,
    /// The session.
    pub session_id: String,
    /// The log epoch.
    pub log_epoch: String,
    /// The alignment water mark.
    pub seq: u64,
    /// The revision.
    pub revision: u64,
    /// The session control.
    pub control: SessionControl,
    /// The action availability.
    pub availability: SessionActionAvailability,
    /// The input routing.
    pub input_routing: InputRouting,
    /// The session meta (defaulted).
    #[serde(default)]
    pub meta: SessionMetaState,
    /// The shared import marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_context_import: Option<SharedContextImportState>,
    /// The session configuration.
    pub config: SessionConfigState,
    /// The model transition (defaults to null).
    #[serde(default = "default_null")]
    pub model_transition: Option<SessionModelTransition>,
    /// The usage.
    pub usage: SessionUsageState,
    /// The queue.
    pub queue: QueueState,
    /// The pending interactions.
    pub pending_interactions: Vec<PendingInteraction>,
    /// The pending commands.
    pub pending_commands: Vec<CommandStateSummary>,
    /// The background works.
    pub background_works: Vec<BackgroundWorkSummary>,
    /// The subagent projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagents: Option<SubagentProjectionState>,
    /// The workflow runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_runs: Option<WorkflowRunsState>,
    /// The goal.
    pub goal: Option<GoalState>,
    /// The plan.
    pub plan: Option<PlanState>,
    /// The soft gate state (defaults to null).
    #[serde(default = "default_null")]
    pub workspace_hook_admission: Option<WorkspaceHookAdmissionSnapshotState>,
    /// Area B: the rows window.
    pub rows: RowsWindow,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn availability_is_discriminated_by_allowed() {
        let schema = action_availability_schema();
        assert!(schema.parse(&json!({"allowed": true})).is_ok());
        assert!(
            schema
                .parse(&json!({"allowed": false, "reasonCode": "guard.x"}))
                .is_ok()
        );
        assert!(schema.parse(&json!({"allowed": false})).is_err());
        let typed: ActionAvailability =
            serde_json::from_value(json!({"allowed": false, "reasonCode": "g"}))
                .expect("availability deserializes");
        assert_eq!(
            serde_json::to_value(&typed).ok(),
            Some(json!({"allowed": false, "reasonCode": "g"}))
        );
    }

    #[test]
    fn goal_defaults_fill_old_snapshots() {
        let parsed = goal_state_schema()
            .parse(
                &json!({"objective": "o", "status": "paused", "iteration": 2, "verifications": []}),
            )
            .expect("an old goal parses");
        assert_eq!(
            zc_json::stringify::to_string(&parsed),
            r#"{"targetId":"","objective":"o","summaryTitle":null,"timeUsedSeconds":0,"activeRunStartedAtMs":null,"status":"paused","iteration":2,"verifications":[],"iterations":[]}"#
        );
        let typed: GoalState = zc_schema::typed::from_value(parsed.clone()).expect("goal");
        assert_eq!(serde_json::to_value(&typed).ok(), Some(parsed));
    }

    #[test]
    fn pending_interactions_must_match_their_payload() {
        let interaction = |kind: &str| {
            json!({
                "interactionId": "i", "kind": kind, "anchorRowId": null, "createdAt": 1,
                "payload": {"kind": "userInput", "prompt": "p", "freeText": true}
            })
        };
        let parsed = pending_interaction_schema()
            .parse(&interaction("userInput"))
            .expect("a matching interaction");
        let typed: PendingInteraction =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert!(matches!(
            typed.payload,
            PendingInteractionPayload::UserInput(_)
        ));
        assert_eq!(serde_json::to_value(&typed).ok(), Some(parsed));
        let error = pending_interaction_schema()
            .parse(&interaction("permission"))
            .expect_err("kinds differ");
        assert!(
            error
                .to_string()
                .contains("pending interaction kind must match payload kind")
        );
    }

    #[test]
    fn error_attribution_is_strict_and_keeps_null_card_ids() {
        let sample = json!({"source": "provider", "statusCode": 429, "highspeedCardId": null});
        let parsed = error_attribution_schema().parse(&sample).expect("valid");
        let typed: ErrorAttribution = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.highspeed_card_id, Maybe::Null);
        assert_eq!(serde_json::to_value(&typed).ok(), Some(sample));
        assert!(
            error_attribution_schema()
                .parse(&json!({"statusCode": 99}))
                .is_err()
        );
        assert!(
            error_attribution_schema()
                .parse(&json!({"extra": 1}))
                .is_err()
        );
    }

    #[test]
    fn queue_items_narrow_the_dispatch() {
        let item = json!({
            "sourceCommandId": "c", "queueItemId": "q", "clientId": "k", "kind": "compact",
            "text": "", "attachments": [],
            "delivery": {"requested": "queue", "admitted": "queue"},
            "order": {"admissionSeq": 1, "queuePosition": 0},
            "steer": {"state": "notRequested"},
            "dispatch": {"state": "queued"},
            "admittedAt": 3,
            "toolDisallowlist": ["Bash"]
        });
        let parsed = queue_item_schema().parse(&item).expect("valid");
        assert_eq!(parsed, item);
        let typed: QueueItem = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(serde_json::to_value(&typed).ok(), Some(item.clone()));
        let mut drained = item;
        drained["dispatch"]["state"] = json!("drained");
        assert!(queue_item_schema().parse(&drained).is_err());
    }

    #[test]
    fn runtime_initialization_variants() {
        let failed =
            json!({"status": "failed", "attemptId": "a", "reasonCode": "r", "message": "m"});
        let parsed = runtime_initialization_schema()
            .parse(&failed)
            .expect("valid");
        let typed: RuntimeInitialization = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(serde_json::to_value(&typed).ok(), Some(failed));
        assert!(
            runtime_initialization_schema()
                .parse(&json!({"status": "ready", "attemptId": ""}))
                .is_err()
        );
    }

    // From test/zcodeProtocolV4CommandQuery.test.ts: QueueItem reuses the intent and narrows
    // dispatch to the queue lifecycle.
    #[test]
    fn queue_items_reuse_the_intent() {
        let schema = queue_item_schema();
        let mut item = crate::zcode_protocol_v4::input_intent::tests::base_intent();
        item["attachments"] = json!([]);
        item["dispatch"] = json!({"state": "queued"});
        let parsed = schema.parse(&item).expect("valid queue item");
        assert_eq!(parsed["sourceCommandId"], json!("cmd-input-1"));
        assert_eq!(parsed["queueItemId"], json!("queue-1"));
        assert_eq!(parsed["clientId"], json!("client-a"));
        assert_eq!(parsed["attachments"], json!([]));
        item["dispatch"] = json!({"state": "drained"});
        assert!(!schema.safe_parse(&item).success);
        assert!(
            !schema
                .safe_parse(&json!({"queueItemId": "queue-legacy", "kind": "sendText",
                    "text": "lost fields", "sourceCommandId": "cmd-legacy",
                    "submittedByClientId": "legacy", "enqueuedAt": 1}))
                .success
        );
    }
}
