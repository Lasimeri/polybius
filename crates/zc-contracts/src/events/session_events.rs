//! Port of `apps/zcode-cli/packages/contracts/src/events/session.events.ts`: the session event
//! envelope, every event type and payload of the agent loop, the workflow launch metadata and the
//! event factory.
//!
//! Differences from the TypeScript (lanes/o4/API.md):
//! - `SessionEvent.payload` stays `serde_json::Value` (TS `unknown`); [`SessionEventPayload`] is the
//!   typed view, decoded by event type with [`SessionEventPayload::decode`]. Event types without a
//!   payload interface decode to `SessionEventPayload::Other`.
//! - `Date` fields are epoch milliseconds; they serialize as the ISO strings `JSON.stringify`
//!   writes. The serde helpers for that ([`iso_date`], [`iso_date_opt`]) and for JS-shaped
//!   fractional numbers ([`js_number`], [`js_number_opt`]) live here and are used crate-wide.
//! - `createSessionEvent` takes the clock it reads `new Date()` from; ids are random UUIDs
//!   ([`random_uuid`]).
//! - `TurnStartedPayload = TurnStartedPayloadBase & TurnBackgroundAttribution` is one struct whose
//!   last three optional fields are the attribution.
//! - Payload aliases that TS spells as intersections with a narrowed `status`
//!   (`BackgroundTaskStartedPayload`, ...) are aliases of the base struct.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_rt::{Clock, Ctx, SystemClock};

use crate::compact::index::{
    CompactBoundaryPayload, CompactTimelinePayload, MicrocompactBoundaryPayload,
};
use crate::events::stream_recovery_events::{
    StreamRecoveryAnchorPayload, StreamRecoveryAnchorSelectedPayload, StreamRecoveryBlockedPayload,
    StreamRecoveryRetryStartedPayload, StreamRecoveryStartedPayload,
    StreamRecoveryTailDiscardedPayload, StreamingToolLedgerPayload,
};
use crate::hooks::index::HookRunLifecyclePayload;
use crate::interfaces::execution_port::ExecutionOutputPreview;
use crate::interfaces::http_client_port::HttpClientEgressInfo;
use crate::interfaces::permission_port::{
    PermissionApprovalMode, PermissionOptionsPolicy, PermissionUpdate,
};
use crate::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use crate::interfaces::session_port::{
    HighspeedFallbackReason, HighspeedMessageMetadata, TurnInputIntentMetadata,
    TurnSteerCommandKind, TurnSteerDeliveryMode, TurnSteerRejectReason, TurnSteerSource,
};
use crate::interfaces::session_store_port::{
    MessageVisibility, SessionTitleSource, SyntheticUserMessageSource,
};
use crate::interfaces::shared::{
    EventId, InteractionRequestOrigin, MessageId, PartId, QueryId, SessionId, ToolCallId, TraceId,
    TurnId,
};
use crate::model::index::{
    ModelNetworkStatusEvent, ModelSelection, ModelUsage, ModelUsageSummary,
    create_model_usage_summary,
};
use crate::rewind::index::{CheckpointCreatedPayload, RewindTriggeredPayload};
use crate::skills::index::SkillTelemetryMetadata;
use crate::telemetry::index::{ModelApiErrorPhase, ModelFailureExceptionKind};
use crate::tools::contract::{ToolSideEffectScope, True};
use crate::tools::performance::ToolExecutionTelemetry;
use crate::tools::saved_workflow::SavedWorkflowScope;
use crate::tools::target::{GoalCompletionVerificationOutput, SessionGoal};
use crate::tools::tool_result_metadata::ToolResultDisplayPayload;

pub use crate::interfaces::session_port::{
    BackgroundTaskInfoStatus as BackgroundTaskStatus, CollaborationMode, RiskLevel,
};
pub use crate::model::index::ModelToolCall as ToolCall;

// -----------------------------------------------
// Serde helpers shared by the crate
// -----------------------------------------------

/// A `Date` field: epoch milliseconds in Rust, the ISO string of `JSON.stringify` in JSON
/// (`null` for a time outside the representable range, like an invalid `Date`). Reading accepts
/// an ISO string (or any string `Date.parse` accepts) and, leniently, a number of milliseconds.
pub mod iso_date {
    use serde::{Deserialize, Deserializer, Serializer};
    use serde_json::Value;

    /// Writes the ISO string.
    pub fn serialize<S: Serializer>(ms: &i64, serializer: S) -> Result<S::Ok, S::Error> {
        match zc_json::date::to_iso_checked(*ms) {
            Some(text) => serializer.serialize_str(&text),
            None => serializer.serialize_none(),
        }
    }

    /// Reads an ISO string or a millisecond number.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
        let value = Value::deserialize(deserializer)?;
        super::date_from_value(&value)
            .ok_or_else(|| serde::de::Error::custom(format!("expected a date, got {value}")))
    }
}

/// An optional `Date` field (see [`iso_date`]); `null` reads as `None`. Use with
/// `#[serde(default, skip_serializing_if = "Option::is_none", with = "iso_date_opt")]`.
pub mod iso_date_opt {
    use serde::{Deserialize, Deserializer, Serializer};
    use serde_json::Value;

    /// Writes the ISO string or `null`.
    pub fn serialize<S: Serializer>(ms: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
        match ms {
            Some(ms) => super::iso_date::serialize(ms, serializer),
            None => serializer.serialize_none(),
        }
    }

    /// Reads an ISO string, a millisecond number or `null`.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<i64>, D::Error> {
        let value = Value::deserialize(deserializer)?;
        if value.is_null() {
            return Ok(None);
        }
        super::date_from_value(&value)
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom(format!("expected a date, got {value}")))
    }
}

fn date_from_value(value: &Value) -> Option<i64> {
    match value {
        Value::String(text) => zc_json::date::parse_date(text),
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().filter(|n| n.is_finite()).map(|n| n as i64)),
        _ => None,
    }
}

/// A fractional JS `number` field: integer-valued numbers are written without `.0` and
/// non-finite ones as `null`, exactly as `JSON.stringify` does.
pub mod js_number {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    /// Writes the number as JavaScript would.
    pub fn serialize<S: Serializer>(number: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        match zc_json::number::canonical(*number) {
            Some(number) => number.serialize(serializer),
            None => serializer.serialize_none(),
        }
    }

    /// Reads any JSON number.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        f64::deserialize(deserializer)
    }
}

/// An optional fractional JS `number` (see [`js_number`]); `null` reads as `None` and `None`
/// writes `null` when it is not skipped.
pub mod js_number_opt {
    use serde::{Deserialize, Deserializer, Serializer};

    /// Writes the number or `null`.
    pub fn serialize<S: Serializer>(
        number: &Option<f64>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match number {
            Some(number) => super::js_number::serialize(number, serializer),
            None => serializer.serialize_none(),
        }
    }

    /// Reads a number or `null`.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<f64>, D::Error> {
        Option::<f64>::deserialize(deserializer)
    }
}

/// A fresh random UUID version 4 (`crypto.randomUUID()`), from the operating system's random
/// source through `zc_rt::Ctx` (the only public UUID generator among this crate's dependencies;
/// lanes/o4/REQUESTS.md asks for a direct one).
pub fn random_uuid() -> String {
    Ctx::new(Arc::new(SystemClock::new())).trace_id
}

// -----------------------------------------------
// Base event
// -----------------------------------------------

/// One event of a session (`SessionEvent`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionEvent {
    /// The event.
    pub id: EventId,
    /// The session.
    pub session_id: SessionId,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    /// The event type.
    #[serde(rename = "type")]
    pub type_: SessionEventType,
    /// When the event happened (epoch ms; an ISO string in JSON).
    #[serde(with = "iso_date")]
    pub timestamp: i64,
    /// The trace.
    pub trace_id: TraceId,
    /// The position in the session's event log.
    pub sequence_number: i64,
    /// The payload (TS `unknown`; see [`SessionEvent::typed_payload`]).
    pub payload: Value,
}

impl SessionEvent {
    /// The payload decoded by event type.
    pub fn typed_payload(&self) -> Result<SessionEventPayload, serde_json::Error> {
        SessionEventPayload::decode(self.type_, &self.payload)
    }
}

/// Declares `SessionEventType` with its wire strings.
macro_rules! session_event_types {
    ($($(#[$doc:meta])* $variant:ident = $value:literal,)+) => {
        /// Every event type of the agent loop (`SessionEventType`).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum SessionEventType {
            $($(#[$doc])* #[serde(rename = $value)] $variant,)+
        }

        impl SessionEventType {
            /// Every event type in declaration order.
            pub const ALL: &'static [SessionEventType] = &[$(SessionEventType::$variant,)+];

            /// The wire string.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(SessionEventType::$variant => $value,)+
                }
            }
        }
    };
}

session_event_types! {
    /// `session_created`.
    SessionCreated = "session_created",
    /// `session_resumed`.
    SessionResumed = "session_resumed",
    /// `session_forked`.
    SessionForked = "session_forked",
    /// `session_compacted`.
    SessionCompacted = "session_compacted",
    /// `session_title_updated`.
    SessionTitleUpdated = "session_title_updated",
    /// `session_mode_changed`.
    SessionModeChanged = "session_mode_changed",
    /// `session_ended`.
    SessionEnded = "session_ended",
    /// `turn_started`.
    TurnStarted = "turn_started",
    /// `turn_input_received`.
    TurnInputReceived = "turn_input_received",
    /// `turn_steer_queued`.
    TurnSteerQueued = "turn_steer_queued",
    /// A guide that met no usable tool batch before the turn closed is re-delivered in place as
    /// an ordinary queue item.
    TurnSteerDeliveryChanged = "turn_steer_delivery_changed",
    /// The atomic promotion of sendQueuedNow: reservation, promoting and rollback all enter the
    /// event stream, the projection does not guess locally.
    TurnSteerDispatchChanged = "turn_steer_dispatch_changed",
    /// `turn_steer_drained`.
    TurnSteerDrained = "turn_steer_drained",
    /// `turn_steer_rejected`.
    TurnSteerRejected = "turn_steer_rejected",
    /// `turn_steer_discarded`.
    TurnSteerDiscarded = "turn_steer_discarded",
    /// session_input and the user message/parts were promoted in one transaction; the command
    /// inbox may safely unpin.
    SessionInputPromoted = "session_input_promoted",
    /// v4 queue reorder (the reducer reorders queue rows by orderedPendingInputIds).
    TurnSteerReordered = "turn_steer_reordered",
    /// v4 input control: the queue autoDrain switch.
    QueueAutoDrainChanged = "queue_auto_drain_changed",
    /// v4 input control: the follow-up routing mode (enqueue vs guide while running).
    FollowupModeChanged = "followup_mode_changed",
    /// `turn_complete`.
    TurnComplete = "turn_complete",
    /// `turn_error`.
    TurnError = "turn_error",
    /// `user_message`.
    UserMessage = "user_message",
    /// `assistant_message`.
    AssistantMessage = "assistant_message",
    /// `assistant_feedback_updated`.
    AssistantFeedbackUpdated = "assistant_feedback_updated",
    /// `highspeed_metrics_updated`.
    HighspeedMetricsUpdated = "highspeed_metrics_updated",
    /// `system_message`.
    SystemMessage = "system_message",
    /// `model_request`.
    ModelRequest = "model_request",
    /// `model_selected`.
    ModelSelected = "model_selected",
    /// `turn_execution_model_fallback`.
    TurnExecutionModelFallback = "turn_execution_model_fallback",
    /// `model_streaming`.
    ModelStreaming = "model_streaming",
    /// `streaming_tool_ledger_updated`.
    StreamingToolLedgerUpdated = "streaming_tool_ledger_updated",
    /// `stream_recovery_anchor_created`.
    StreamRecoveryAnchorCreated = "stream_recovery_anchor_created",
    /// `stream_recovery_started`.
    StreamRecoveryStarted = "stream_recovery_started",
    /// `stream_recovery_anchor_selected`.
    StreamRecoveryAnchorSelected = "stream_recovery_anchor_selected",
    /// `stream_recovery_tail_discarded`.
    StreamRecoveryTailDiscarded = "stream_recovery_tail_discarded",
    /// `stream_recovery_retry_started`.
    StreamRecoveryRetryStarted = "stream_recovery_retry_started",
    /// `stream_recovery_blocked`.
    StreamRecoveryBlocked = "stream_recovery_blocked",
    /// `model_network_status`.
    ModelNetworkStatus = "model_network_status",
    /// `model_anomaly_warning`.
    ModelAnomalyWarning = "model_anomaly_warning",
    /// `network_request_status`.
    NetworkRequestStatus = "network_request_status",
    /// `model_complete`.
    ModelComplete = "model_complete",
    /// `model_error`.
    ModelError = "model_error",
    /// `tool_call_scheduled`.
    ToolCallScheduled = "tool_call_scheduled",
    /// `tool_call_started`.
    ToolCallStarted = "tool_call_started",
    /// `tool_call_progress`.
    ToolCallProgress = "tool_call_progress",
    /// `tool_call_result`.
    ToolCallResult = "tool_call_result",
    /// `tool_call_error`.
    ToolCallError = "tool_call_error",
    /// `tool_batch_complete`.
    ToolBatchComplete = "tool_batch_complete",
    /// `background_task_started`.
    BackgroundTaskStarted = "background_task_started",
    /// `background_task_updated`.
    BackgroundTaskUpdated = "background_task_updated",
    /// `background_task_completed`.
    BackgroundTaskCompleted = "background_task_completed",
    /// Live progress of a workflow run: one event per engine RunEvent, appended to the **parent
    /// session** (a run has no session of its own). v4 reduces it into the workflowRuns state
    /// key; v3 strips it. The `dynamic_` prefix is deliberate: the legacy `Workflow` tool's script
    /// run events are another log.
    DynamicWorkflowRunProgress = "dynamic_workflow_run_progress",
    /// `permission_requested`.
    PermissionRequested = "permission_requested",
    /// `permission_resolved`.
    PermissionResolved = "permission_resolved",
    /// `permission_denied`.
    PermissionDenied = "permission_denied",
    /// An MCP resource a plugin UI subscribed to changed. Live projection only, never persisted
    /// or cold-recovered.
    PluginUiResourceUpdated = "plugin_ui_resource_updated",
    /// `plugin_ui_resource_list_changed`.
    PluginUiResourceListChanged = "plugin_ui_resource_list_changed",
    /// App-provided tools: live projection only (the instance mailbox), never persisted.
    PluginUiInstanceClosed = "plugin_ui_instance_closed",
    /// `plugin_ui_app_tool_call_requested`.
    PluginUiAppToolCallRequested = "plugin_ui_app_tool_call_requested",
    /// `user_input_auto_resolution_updated`.
    UserInputAutoResolutionUpdated = "user_input_auto_resolution_updated",
    /// `workspace_hook_review_requested`.
    WorkspaceHookReviewRequested = "workspace_hook_review_requested",
    /// `workspace_hook_review_settled`.
    WorkspaceHookReviewSettled = "workspace_hook_review_settled",
    /// `workspace_hook_review_superseded`.
    WorkspaceHookReviewSuperseded = "workspace_hook_review_superseded",
    /// Soft gate: emitted when the admission state changes; with pendingCount 0 the projection
    /// clears its snapshot field.
    WorkspaceHookAdmissionUpdated = "workspace_hook_admission_updated",
    /// `hook_run_started`.
    HookRunStarted = "hook_run_started",
    /// `hook_run_progress`.
    HookRunProgress = "hook_run_progress",
    /// `hook_run_completed`.
    HookRunCompleted = "hook_run_completed",
    /// `hook_run_failed`.
    HookRunFailed = "hook_run_failed",
    /// `hook_run_blocked`.
    HookRunBlocked = "hook_run_blocked",
    /// `compact_started`.
    CompactStarted = "compact_started",
    /// `compact_completed`.
    CompactCompleted = "compact_completed",
    /// `compact_failed`.
    CompactFailed = "compact_failed",
    /// `compact_boundary`.
    CompactBoundary = "compact_boundary",
    /// `microcompact_boundary`.
    MicrocompactBoundary = "microcompact_boundary",
    /// `rewind_triggered`.
    RewindTriggered = "rewind_triggered",
    /// `checkpoint_created`.
    CheckpointCreated = "checkpoint_created",
    /// `target_changed`.
    TargetChanged = "target_changed",
    /// `target_completion_verification`.
    TargetCompletionVerification = "target_completion_verification",
    /// `subagent_spawned`.
    SubagentSpawned = "subagent_spawned",
    /// `subagent_message`.
    SubagentMessage = "subagent_message",
    /// `subagent_stopped`.
    SubagentStopped = "subagent_stopped",
    /// `interrupt`.
    Interrupt = "interrupt",
    /// `cancel`.
    Cancel = "cancel",
    /// `resume`.
    Resume = "resume",
    /// `error`.
    Error = "error",
}

// -----------------------------------------------
// Event payloads
// -----------------------------------------------

/// `SessionCreatedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCreatedPayload {
    /// Whether plan mode is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    /// The mode.
    pub mode: CollaborationMode,
    /// The context window.
    pub context_window: i64,
}

/// `SessionResumedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionResumedPayload {
    /// The directory.
    pub directory: String,
    /// Tools interrupted by the restart.
    pub interrupted_tool_count: i64,
    /// Messages restored.
    pub message_count: i64,
    /// Parts restored.
    pub part_count: i64,
    /// Compaction timeline entries recovered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovered_compact_timeline_count: Option<i64>,
    /// Steer inputs recovered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovered_steer_input_count: Option<i64>,
    /// Todos resumed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_todo_count: Option<i64>,
}

/// The `strategy` of a fork: only `"fork_required"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionForkStrategy {
    /// `"fork_required"`.
    #[serde(rename = "fork_required")]
    ForkRequired,
}

/// `SessionForkedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionForkedPayload {
    /// The new session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_session_id: Option<SessionId>,
    /// The original session.
    pub original_session_id: SessionId,
    /// Files restored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_file_count: Option<i64>,
    /// The restored snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_snapshot_ref: Option<String>,
    /// The strategy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<SessionForkStrategy>,
    /// The target checkpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_checkpoint_id: Option<String>,
    /// The target message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_message_id: Option<MessageId>,
    /// Deprecated: use `target_message_id` for message-level forks.
    pub fork_point: i64,
}

/// `SessionCompactedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCompactedPayload {
    /// The boundary.
    pub compact_boundary: CompactBoundaryPayload,
    /// The summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Events kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserved_event_count: Option<i64>,
    /// Events removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_event_count: Option<i64>,
}

/// `CompactLifecyclePayload`.
pub type CompactLifecyclePayload = CompactTimelinePayload;
/// `MicrocompactBoundaryEventPayload`.
pub type MicrocompactBoundaryEventPayload = MicrocompactBoundaryPayload;

/// Lightweight display facts of a user input attachment, sent with TurnStarted so the v4
/// projection can fill the attachments of the userInput row. Display fields only, never the
/// content (`TurnAttachmentMeta`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnAttachmentMeta {
    /// The file name.
    pub file_name: String,
    /// The MIME type.
    pub mime: String,
    /// The size.
    pub bytes: i64,
    /// The content reference (local path / artifact URI); absent without a stable reference.
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub ref_: Option<String>,
}

/// The terminal status of a workflow run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowTerminalStatus {
    /// Completed.
    #[serde(rename = "completed")]
    Completed,
    /// Errored.
    #[serde(rename = "errored")]
    Errored,
    /// Stopped.
    #[serde(rename = "stopped")]
    Stopped,
}

/// The form of a workflow result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowResultForm {
    /// Prose.
    #[serde(rename = "prose")]
    Prose,
    /// JSON.
    #[serde(rename = "json")]
    Json,
}

/// The report preview of a terminal workflow notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowNotificationReports {
    /// Reports.
    pub count: i64,
    /// Reports shown.
    pub shown: i64,
    /// Previews.
    pub preview: Vec<String>,
}

/// The kind of a user-facing workflow artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowArtifactKind {
    /// A file.
    #[serde(rename = "file")]
    File,
    /// Markdown.
    #[serde(rename = "markdown")]
    Markdown,
    /// A chart.
    #[serde(rename = "chart")]
    Chart,
    /// A table.
    #[serde(rename = "table")]
    Table,
    /// Metrics.
    #[serde(rename = "metrics")]
    Metrics,
    /// A board.
    #[serde(rename = "board")]
    Board,
}

/// A user-facing artifact chip of a terminal notification (published by the script through
/// `artifact.*`; not the script's top-level `result`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNotificationArtifact {
    /// The artifact.
    pub id: String,
    /// Its kind.
    pub kind: WorkflowArtifactKind,
    /// Its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Its version.
    pub version: i64,
    /// Its content type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// The run's deliverable; the list leads with it, and only it has a description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<True>,
    /// The deliverable's description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Why a workflow run stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowStopReason {
    /// The user.
    #[serde(rename = "user")]
    User,
    /// The model.
    #[serde(rename = "model")]
    Model,
    /// The provider.
    #[serde(rename = "provider")]
    Provider,
    /// Interrupted.
    #[serde(rename = "interrupted")]
    Interrupted,
    /// Superseded.
    #[serde(rename = "superseded")]
    Superseded,
}

/// The structured payload of a workflow notification (`WorkflowNotificationMeta`). Minted and
/// bounded by the emitter (summary 500, result 4000, error 2000, report previews 500 each and at
/// most 8, artifacts at most 8, title 120, question/context 4000); kept in step by hand with
/// shared's `workflowNotificationMetaSchema`. Batched notification turns carry none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum WorkflowNotificationMeta {
    /// The run ended.
    #[serde(rename = "terminal", rename_all = "camelCase")]
    Terminal {
        /// The terminal status.
        status: WorkflowTerminalStatus,
        /// Present only when `status` is `stopped`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stop_reason: Option<WorkflowStopReason>,
        /// The summary.
        summary: String,
        /// The result text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<String>,
        /// The result form.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result_form: Option<WorkflowResultForm>,
        /// The result was truncated.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result_truncated: Option<True>,
        /// The error.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        /// The reports.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reports: Option<WorkflowNotificationReports>,
        /// User-facing artifact chips: at most 8; beyond that `artifacts_truncated`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        artifacts: Option<Vec<WorkflowNotificationArtifact>>,
        /// More artifacts exist.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        artifacts_truncated: Option<True>,
        /// The duration.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<i64>,
    },
    /// The script escalated a question.
    #[serde(rename = "escalation", rename_all = "camelCase")]
    Escalation {
        /// The question.
        qid: String,
        /// The asking actor.
        actor: String,
        /// The question text.
        question: String,
        /// Context.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context: Option<String>,
        /// When it was asked (epoch ms).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asked_at: Option<i64>,
    },
    /// The script reached a hole: the main agent owes this run a piece of code. `prompt` is at
    /// most 4000; `before` / `after` are the phase names around the hole, `draftPath` / `line`
    /// point at the line in the run's draft. Exactly one per `hole-reached`.
    #[serde(rename = "hole", rename_all = "camelCase")]
    Hole {
        /// The hole's site.
        site_id: String,
        /// Its ordinal.
        ordinal: i64,
        /// Its name.
        name: String,
        /// Its type argument.
        #[serde(rename = "type")]
        type_: String,
        /// The prompt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
        /// The draft file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        draft_path: Option<String>,
        /// The line in the draft.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<i64>,
        /// The phase before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        /// The phase after.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
        /// When it was reached (epoch ms).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reached_at: Option<i64>,
    },
    /// A run-level stall: one per stall segment, not terminal.
    #[serde(rename = "stall", rename_all = "camelCase")]
    Stall {
        /// Since when (epoch ms).
        since_ms: i64,
        /// Why.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// The cap.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cap: Option<i64>,
    },
}

/// The reminder sent while the main agent idles and a run still waits for decisions: one per
/// run, with the open questions, the waiting holes and the longest wait (`WorkflowBlockedMeta`).
/// A separate key of originMeta, not a WorkflowNotificationMeta member: that union is closed on
/// the wire, an unknown kind would make an old client reject the whole frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBlockedMeta {
    /// Open questions.
    pub questions: i64,
    /// Waiting holes.
    pub holes: i64,
    /// The longest wait, since (epoch ms).
    pub since_ms: i64,
}

/// The source of a background result turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BackgroundSource {
    /// A shell command.
    #[serde(rename = "bash")]
    Bash,
    /// A subagent.
    #[serde(rename = "subagent")]
    Subagent,
    /// A dynamic-workflow run (workId is the runId).
    #[serde(rename = "workflow")]
    Workflow,
}

/// Display facts of an independent background result turn; batched turns may reuse a
/// representative identity with a composed title, never parsed back from notification text
/// (`BackgroundResultOriginMeta`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundResultOriginMeta {
    /// The source.
    pub background_source: BackgroundSource,
    /// The work.
    pub work_id: String,
    /// The title.
    pub title: String,
    /// Present only on single workflow notification turns; the only data source of the
    /// manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_notification: Option<WorkflowNotificationMeta>,
    /// The idle reminder; at most one of this and `workflow_notification`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_blocked: Option<WorkflowBlockedMeta>,
}

/// Whether a turn carries real agent execution (`TurnExecutionKind`). `controlOnly` only marks a
/// timeline boundary for a visible control input; it must not advance session running /
/// activeWorks or show "working".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnExecutionKind {
    /// Agent execution.
    #[serde(rename = "agent")]
    Agent,
    /// Control only.
    #[serde(rename = "controlOnly")]
    ControlOnly,
}

/// The run type of an off-peak task (`OffPeakRunType`; Z.ai feature, plain data).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffPeakRunType {
    /// The first run.
    #[serde(rename = "init")]
    Init,
    /// A resume.
    #[serde(rename = "resume")]
    Resume,
}

/// `WorkflowLaunchDisplay`: the `create_workflow` member of [`ToolResultDisplayPayload`] (the
/// only projection launch metadata may carry, same shape as shared's row schema).
pub type WorkflowLaunchDisplay = ToolResultDisplayPayload;

/// A from/to pair of a changed setting; a missing end is the default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingChange<T> {
    /// The old value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<T>,
    /// The new value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<T>,
}

/// What a settings turn changed (`WorkflowSettingsAmendMeta`): only changed settings are
/// present; a missing from/to end is the default (model = session model, cap = default
/// concurrency). `ceiling` is the default concurrency D (the wire name predates the concept).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSettingsAmendMeta {
    /// The run this adjustment replaced (or continued). **Absent means applied in place**: when
    /// only the concurrency cap changed and the run is still in flight, the run is neither
    /// stopped nor restarted, so there is no predecessor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor_run_id: Option<String>,
    /// The subagent model change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<SettingChange<String>>,
    /// The concurrency change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<SettingChange<i64>>,
    /// The default concurrency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<i64>,
}

/// Launch-turn metadata of a saved workflow started directly by the hub (`WorkflowLaunchMeta`).
/// The same value goes into the user message `metadata` (cold recovery) and the TurnStarted
/// payload (live projection); the projection draws a launch card from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowLaunchMeta {
    /// The run (= backgroundTaskId = the workId of cancelBackgroundWork).
    pub run_id: String,
    /// The synthetic tool call that launched the run (`launch-<uuid>` from the hub,
    /// `settings-<uuid>` for a settings turn).
    pub tool_call_id: String,
    /// The workflow name (resolved, not overridable); title of the launch card and the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The resolved scope. Hub launches only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<SavedWorkflowScope>,
    /// Where the saved file lives, for detail and diagnostics. Hub launches only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The run's arguments (validated, defaults filled); bounded by [`bound_workflow_launch_meta`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// The workflow description, at most 500 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The `create_workflow` display compiled before launch (bounded causality graph and
    /// diagnostics).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<WorkflowLaunchDisplay>,
    /// The script text this run executes; absent when longer than
    /// [`WORKFLOW_LAUNCH_SCRIPT_MAX_CHARS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Settings turns only: which run this one revises and what changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amend: Option<WorkflowSettingsAmendMeta>,
}

/// The byte bound of the serialized `args` of [`WorkflowLaunchMeta`]; beyond it they are replaced.
pub const WORKFLOW_LAUNCH_ARGS_MAX_BYTES: usize = 4_096;
/// The character bound of `description`.
pub const WORKFLOW_LAUNCH_DESCRIPTION_MAX_CHARS: usize = 500;
/// The character bound of `script`: far above any reasonable dwf script, low enough to stop a
/// whole repository pasted by mistake; beyond it the script is absent, not truncated.
pub const WORKFLOW_LAUNCH_SCRIPT_MAX_CHARS: usize = 256_000;
/// The stand-in key of oversized args. The ellipsis lies outside `SAVED_WORKFLOW_NAME_PATTERN`,
/// so it cannot collide with a real argument name.
pub const WORKFLOW_LAUNCH_ARGS_TRUNCATED_KEY: &str = "\u{2026}";

/// Bounds launch metadata (`boundWorkflowLaunchMeta`): args whose JSON exceeds
/// [`WORKFLOW_LAUNCH_ARGS_MAX_BYTES`] become `{"…": "arguments omitted (N bytes)"}`; a description
/// longer than [`WORKFLOW_LAUNCH_DESCRIPTION_MAX_CHARS`] UTF-16 units is cut and ends with an
/// ellipsis; a script longer than [`WORKFLOW_LAUNCH_SCRIPT_MAX_CHARS`] is dropped.
pub fn bound_workflow_launch_meta(input: &WorkflowLaunchMeta) -> WorkflowLaunchMeta {
    let args = input.args.as_ref().map(|args| {
        let bytes = zc_json::stringify::to_string(&Value::Object(args.clone())).len();
        if bytes > WORKFLOW_LAUNCH_ARGS_MAX_BYTES {
            let mut marker = Map::new();
            marker.insert(
                WORKFLOW_LAUNCH_ARGS_TRUNCATED_KEY.to_string(),
                Value::String(format!("arguments omitted ({bytes} bytes)")),
            );
            marker
        } else {
            args.clone()
        }
    });
    let description = input.description.as_ref().map(|description| {
        if zc_json::utf16::len(description) > WORKFLOW_LAUNCH_DESCRIPTION_MAX_CHARS {
            format!(
                "{}\u{2026}",
                zc_json::utf16::slice(
                    description,
                    0,
                    (WORKFLOW_LAUNCH_DESCRIPTION_MAX_CHARS - 1) as i64
                )
            )
        } else {
            description.clone()
        }
    });
    let script = input
        .script
        .as_ref()
        .filter(|script| zc_json::utf16::len(script) <= WORKFLOW_LAUNCH_SCRIPT_MAX_CHARS)
        .cloned();
    WorkflowLaunchMeta {
        run_id: input.run_id.clone(),
        tool_call_id: input.tool_call_id.clone(),
        name: input.name.clone(),
        scope: input.scope,
        path: input.path.clone(),
        args,
        description,
        // The display was bounded where it was built (createCreateWorkflowDisplay +
        // boundCausalityGraph); it passes through unchanged.
        display: input.display.clone(),
        script,
        // The amend block is bounded itself.
        amend: input.amend.clone(),
    }
}

/// `TurnStartedPayload` (`TurnStartedPayloadBase & TurnBackgroundAttribution`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnStartedPayload {
    /// The monotonic epoch milliseconds of the execution entry (`performance.timeOrigin +
    /// performance.now()`, fractional); hooks and persistence happen before TurnStarted is
    /// published, so the publish time cannot stand in for it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub execution_started_at: Option<f64>,
    /// The turn number.
    pub turn_number: i64,
    /// The input.
    pub input: String,
    /// The persistent user message id: workspace checkpoints are anchored on it, so the
    /// projection can map the userInput row back to its checkpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<MessageId>,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// The stable cancellation identity across primary turn and goal verify/continue in one
    /// runtime command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground_execution_id: Option<String>,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<QueryId>,
    /// The synthetic input source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_source: Option<SyntheticUserMessageSource>,
    /// The input visibility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_visibility: Option<MessageVisibility>,
    /// Launch metadata (present when `input_source` is `workflow_launch`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_launch: Option<WorkflowLaunchMeta>,
    /// Absent means agent, for old events and transcripts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_kind: Option<TurnExecutionKind>,
    /// From this index on, `input` is engine-appended text (a dwf ask note / nudge) the GUI
    /// folds; 0 = all of it; absent = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epilogue_start: Option<i64>,
    /// The structured source of an idle background wake.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_meta: Option<BackgroundResultOriginMeta>,
    /// Present only when every member of a background notification batch has the same source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_source: Option<BackgroundSource>,
    /// The goal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    /// Attachment display facts of this input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<TurnAttachmentMeta>>,
    /// CLI admission metadata; `input_id` stays the sourceCommandId compatibility anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<TurnInputIntentMetadata>,
    /// The automation that started the turn (attribution).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation_id: Option<String>,
    /// The off-peak task that started the turn (attribution; never with `automation_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_peak_task_id: Option<String>,
    /// The off-peak run type (only with `off_peak_task_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_peak_run_type: Option<OffPeakRunType>,
}

/// `TurnInputReceivedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnInputReceivedPayload {
    /// The input.
    pub input: String,
    /// Attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
}

/// `TurnSteerQueuedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSteerQueuedPayload {
    /// The pending input.
    pub pending_input_id: String,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<QueryId>,
    /// The text.
    pub input: String,
    /// A preview.
    pub input_preview: String,
    /// The size.
    pub input_size: i64,
    /// The command kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_kind: Option<TurnSteerCommandKind>,
    /// Where it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TurnSteerSource>,
    /// How it is presented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_presentation: Option<RuntimeInputPresentation>,
    /// Tools hidden from the provider while it is consumed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_disallowlist: Option<Vec<String>>,
    /// queue = a new product turn when consumed; guide = inline in the current turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<TurnSteerDeliveryMode>,
    /// The target turn.
    pub target_turn_id: TurnId,
    /// The queue length.
    pub queue_length: i64,
    /// The admission metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<TurnInputIntentMetadata>,
}

/// `requestedDelivery` of a delivery change: only `"guide"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GuideDelivery {
    /// `"guide"`.
    #[serde(rename = "guide")]
    Guide,
}

/// `admittedDelivery` of a delivery change: only `"queue"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QueueDelivery {
    /// `"queue"`.
    #[serde(rename = "queue")]
    Queue,
}

/// `TurnSteerDeliveryChangedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSteerDeliveryChangedPayload {
    /// The pending input.
    pub pending_input_id: String,
    /// The target turn.
    pub target_turn_id: TurnId,
    /// Always `guide`.
    pub requested_delivery: GuideDelivery,
    /// Always `queue`.
    pub admitted_delivery: QueueDelivery,
    /// Why.
    pub fallback_reason_code: String,
    /// The full intent after the change; the reducer and cold replay do not guess the delivery
    /// from side state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<TurnInputIntentMetadata>,
}

/// `TurnSteerReorderedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSteerReorderedPayload {
    /// The new order.
    pub ordered_pending_input_ids: Vec<String>,
    /// The target turn.
    pub target_turn_id: TurnId,
}

/// The dispatch state of a queued input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnSteerDispatchState {
    /// Queued.
    #[serde(rename = "queued")]
    Queued,
    /// Reserved.
    #[serde(rename = "reserved")]
    Reserved,
    /// Being promoted.
    #[serde(rename = "promoting")]
    Promoting,
}

/// `TurnSteerDispatchChangedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSteerDispatchChangedPayload {
    /// The pending input.
    pub pending_input_id: String,
    /// The reservation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reservation_id: Option<String>,
    /// The state.
    pub state: TurnSteerDispatchState,
    /// The target turn.
    pub target_turn_id: TurnId,
}

/// `QueueAutoDrainChangedPayload`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueAutoDrainChangedPayload {
    /// Whether the queue drains automatically.
    pub auto_drain: bool,
}

/// `FollowupModeChangedPayload`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowupModeChangedPayload {
    /// queue or guide.
    pub mode: TurnSteerDeliveryMode,
}

/// One drained input of `TurnSteerDrainedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrainedInput {
    /// The pending input.
    pub pending_input_id: String,
    /// The persistent message.
    pub message_id: MessageId,
    /// The text.
    pub text: String,
    /// The delivery (absent = queue).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<TurnSteerDeliveryMode>,
    /// The admission metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<TurnInputIntentMetadata>,
    /// Hidden tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_disallowlist: Option<Vec<String>>,
}

/// `TurnSteerDrainedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSteerDrainedPayload {
    /// The drained inputs.
    pub pending_input_ids: Vec<String>,
    /// Their queries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_ids: Option<Vec<QueryId>>,
    /// The target turn.
    pub target_turn_id: TurnId,
    /// The injected messages.
    pub injected_message_ids: Vec<MessageId>,
    /// The drain fact carries its own text and message ids, so the projection no longer reads
    /// text from the in-memory queue (a missing queue item silently dropped the user row).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drained_inputs: Option<Vec<DrainedInput>>,
}

/// `TurnSteerRejectedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSteerRejectedPayload {
    /// Why.
    pub reason: TurnSteerRejectReason,
    /// The active turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_turn_id: Option<TurnId>,
    /// The expected turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_turn_id: Option<TurnId>,
    /// A preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_preview: Option<String>,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_size: Option<i64>,
}

/// Why queued inputs were discarded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnSteerDiscardReason {
    /// The turn was cancelled.
    #[serde(rename = "turn_cancelled")]
    TurnCancelled,
    /// The turn failed.
    #[serde(rename = "turn_failed")]
    TurnFailed,
    /// The session was resumed.
    #[serde(rename = "session_resumed")]
    SessionResumed,
    /// The user removed the item from the queue (v4).
    #[serde(rename = "user_removed")]
    UserRemoved,
    /// sendQueuedNow took execution: removed from the queue projection only; session_input stays
    /// admitted until the atomic promotion (or discarded after a restart).
    #[serde(rename = "promoted")]
    Promoted,
}

/// `TurnSteerDiscardedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSteerDiscardedPayload {
    /// The discarded inputs.
    pub pending_input_ids: Vec<String>,
    /// The target turn.
    pub target_turn_id: TurnId,
    /// Why.
    pub reason: TurnSteerDiscardReason,
}

/// `SessionInputPromotedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInputPromotedPayload {
    /// The pending input.
    pub pending_input_id: String,
    /// The command.
    pub source_command_id: String,
    /// The message.
    pub message_id: MessageId,
}

/// `TurnCompletePayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnCompletePayload {
    /// The response.
    pub response: String,
    /// Tokens.
    pub token_count: i64,
    /// The usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ModelUsageSummary>,
    /// Tool calls.
    pub tool_call_count: i64,
    /// Model products of the current query committed to provider-visible persistent history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_round_count: Option<i64>,
    /// The duration.
    pub duration: i64,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// The result.
    pub result_type: TurnResultType,
    /// Whether the turn consumed a background subagent result notification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_subagent_result_consumed: Option<bool>,
    /// Whether the turn consumed a workflow notification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_result_consumed: Option<bool>,
    /// An internal pre-emption (sendQueuedNow) ends only the current turn; it is not the user
    /// stopping the queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserve_queue_auto_drain_on_cancel: Option<bool>,
}

/// `TurnErrorPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnErrorPayload {
    /// The error.
    pub error: ErrorPayload,
    /// The phase.
    pub turn_phase: String,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// Whether the turn consumed a background subagent result notification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_subagent_result_consumed: Option<bool>,
    /// Whether the turn consumed a workflow notification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_result_consumed: Option<bool>,
}

/// How a turn ended (`TurnResultType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnResultType {
    /// Success.
    #[serde(rename = "success")]
    Success,
    /// The user interrupted (a normal end, reported with TurnComplete, not TurnError).
    #[serde(rename = "cancelled")]
    Cancelled,
    /// Too many turns.
    #[serde(rename = "error_max_turns")]
    ErrorMaxTurns,
    /// Budget exhausted.
    #[serde(rename = "error_max_budget")]
    ErrorMaxBudget,
    /// An error during execution.
    #[serde(rename = "error_during_execution")]
    ErrorDuringExecution,
    /// Too many tool calls.
    #[serde(rename = "error_max_tool_calls")]
    ErrorMaxToolCalls,
}

/// `UserMessagePayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserMessagePayload {
    /// The content.
    pub content: String,
    /// Attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
}

/// `AssistantMessagePayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantMessagePayload {
    /// The content.
    pub content: String,
    /// Tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCallPayload>>,
}

/// A feedback value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AssistantFeedback {
    /// Like.
    #[serde(rename = "like")]
    Like,
    /// Dislike.
    #[serde(rename = "dislike")]
    Dislike,
}

/// `AssistantFeedbackUpdatedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantFeedbackUpdatedPayload {
    /// The entity.
    pub entity_id: String,
    /// The feedback, or `null` to clear it.
    pub feedback: Option<AssistantFeedback>,
}

/// `HighspeedMetricsUpdatedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighspeedMetricsUpdatedPayload {
    /// The entity.
    pub entity_id: String,
    /// The metrics.
    pub highspeed: HighspeedMessageMetadata,
}

/// The type of a system message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SystemMessageType {
    /// Init.
    #[serde(rename = "init")]
    Init,
    /// A compaction boundary.
    #[serde(rename = "compact_boundary")]
    CompactBoundary,
    /// Interrupted.
    #[serde(rename = "interrupted")]
    Interrupted,
}

/// `SystemMessagePayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemMessagePayload {
    /// The type.
    #[serde(rename = "type")]
    pub type_: SystemMessageType,
    /// The content.
    pub content: String,
    /// The boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_boundary: Option<CompactBoundaryPayload>,
}

/// `SessionTitleUpdatedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTitleUpdatedPayload {
    /// The message the title came from.
    #[serde(rename = "messageID", default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<MessageId>,
    /// The previous title.
    pub previous_title: String,
    /// Where the title came from.
    pub source: SessionTitleSource,
    /// The title.
    pub title: String,
}

/// A full-access grant attached to a mode change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionGrant {
    /// The interaction.
    pub interaction_id: String,
    /// The queue items.
    pub queue_item_ids: Vec<String>,
}

/// Who changed the mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionModeChangeSource {
    /// A tool.
    #[serde(rename = "tool")]
    Tool,
    /// A command.
    #[serde(rename = "command")]
    Command,
    /// The system.
    #[serde(rename = "system")]
    System,
}

/// `SessionModeChangedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionModeChangedPayload {
    /// A full-access grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_grant: Option<PermissionGrant>,
    /// Whether plan mode is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    /// Whether plan mode was on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_plan_enabled: Option<bool>,
    /// The mode.
    pub mode: CollaborationMode,
    /// The previous mode.
    pub previous_mode: CollaborationMode,
    /// Who changed it.
    pub source: SessionModeChangeSource,
    /// The tool call that changed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<ToolCallId>,
}

/// The state of a completion verification (`TargetCompletionVerificationStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetCompletionVerificationStatus {
    /// Started.
    #[serde(rename = "started")]
    Started,
    /// Completed.
    #[serde(rename = "completed")]
    Completed,
    /// Failed closed.
    #[serde(rename = "failed_closed")]
    FailedClosed,
    /// Cancelled.
    #[serde(rename = "cancelled")]
    Cancelled,
}

/// `TargetCompletionVerificationPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetCompletionVerificationPayload {
    /// The goal.
    pub target_id: String,
    /// The state.
    pub status: TargetCompletionVerificationStatus,
    /// The verification.
    pub verification_id: String,
    /// Shared with the foreground runtime command that triggered it; Stop uses it as a stale
    /// guard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground_execution_id: Option<String>,
    /// sendQueuedNow pre-empting the verifier pauses only the goal, not the future queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserve_queue_auto_drain_on_cancel: Option<bool>,
    /// The verifier's output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<GoalCompletionVerificationOutput>,
    /// The goal iteration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_iteration: Option<i64>,
    /// The anchor assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_assistant_message_id: Option<MessageId>,
    /// The anchor turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_turn_id: Option<TurnId>,
}

/// `ModelRequestPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRequestPayload {
    /// The messages.
    pub messages: Vec<ModelMessage>,
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model_id: String,
    /// The query source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_source: Option<String>,
    /// The temperature.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub temperature: Option<f64>,
    /// The output token limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<i64>,
}

/// Why a selection was made automatically (`ModelSelectionOrigin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelSelectionOrigin {
    /// The agent restored a model from the registry.
    #[serde(rename = "registryFallback")]
    RegistryFallback,
}

/// `ModelSelectedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectedPayload {
    /// The selection.
    pub model_selection: ModelSelection,
    /// The reasoning the active model resolved; execution facts and display only, not part of
    /// the sparse selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_reasoning_level: Option<String>,
    /// Absent = only the current selection changed; `null` = an explicit empty-to-selection
    /// boundary.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub previous_model_selection: Maybe<ModelSelection>,
    /// Present only when the agent restored the model automatically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ModelSelectionOrigin>,
    /// The thinking levels of this selection, published atomically with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supported_thought_levels: Option<Vec<String>>,
    /// The context window the runtime applies; `null` clears it explicitly, absent for old
    /// events.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub context_window: Maybe<i64>,
}

/// Why an execution selection fell back to the session selection
/// (`TurnExecutionModelFallbackReason`).
pub type TurnExecutionModelFallbackReason = HighspeedFallbackReason;

/// `TurnExecutionModelFallbackPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnExecutionModelFallbackPayload {
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// Why.
    pub reason: TurnExecutionModelFallbackReason,
    /// The execution-scoped highspeed selection of this turn.
    pub from_model_selection: ModelSelection,
    /// The resident session selection.
    pub to_model_selection: ModelSelection,
}

/// The kind of a streaming delta (`ModelStreamingKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelStreamingKind {
    /// `start`.
    #[serde(rename = "start")]
    Start,
    /// `text_start`.
    #[serde(rename = "text_start")]
    TextStart,
    /// `text_delta`.
    #[serde(rename = "text_delta")]
    TextDelta,
    /// `text_end`.
    #[serde(rename = "text_end")]
    TextEnd,
    /// `reasoning_start`.
    #[serde(rename = "reasoning_start")]
    ReasoningStart,
    /// `reasoning_delta`.
    #[serde(rename = "reasoning_delta")]
    ReasoningDelta,
    /// `reasoning_end`.
    #[serde(rename = "reasoning_end")]
    ReasoningEnd,
    /// `tool_input_start`.
    #[serde(rename = "tool_input_start")]
    ToolInputStart,
    /// `tool_input_delta`.
    #[serde(rename = "tool_input_delta")]
    ToolInputDelta,
    /// `tool_input_end`.
    #[serde(rename = "tool_input_end")]
    ToolInputEnd,
    /// `tool_call`.
    #[serde(rename = "tool_call")]
    ToolCall,
    /// `finish`.
    #[serde(rename = "finish")]
    Finish,
    /// `error`.
    #[serde(rename = "error")]
    Error,
}

/// `ModelStreamingPayload`. The fields are in the order the original's runtime writes them (every
/// object literal of core/src/runtime/methods/model.ts, recorded for each kind in
/// lanes/t23/turn_payload_probe.out), not in the order of its interface; nothing there writes
/// `partId`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStreamingPayload {
    /// The assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_message_id: Option<MessageId>,
    /// The delta.
    pub delta: String,
    /// Whether the stream is done.
    pub done: bool,
    /// The parsed input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    /// The delta kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ModelStreamingKind>,
    /// The part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_id: Option<PartId>,
    /// Whether the provider executed the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_executed: Option<bool>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<ToolCallId>,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

/// `ModelNetworkStatusPayload`.
pub type ModelNetworkStatusPayload = ModelNetworkStatusEvent;

/// `ModelAnomalyWarningCategory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelAnomalyWarningCategory {
    /// The tool call budget.
    #[serde(rename = "tool_call_budget")]
    ToolCallBudget,
    /// A repeated tool call.
    #[serde(rename = "repeated_tool_call")]
    RepeatedToolCall,
    /// The provider's finish reason does not match.
    #[serde(rename = "provider_finish_mismatch")]
    ProviderFinishMismatch,
    /// A malformed tool call.
    #[serde(rename = "malformed_tool_call")]
    MalformedToolCall,
}

/// `ModelAnomalyWarningSeverity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelAnomalyWarningSeverity {
    /// Info.
    #[serde(rename = "info")]
    Info,
    /// Warning.
    #[serde(rename = "warning")]
    Warning,
}

/// `ModelAnomalyWarningPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAnomalyWarningPayload {
    /// The category.
    pub category: ModelAnomalyWarningCategory,
    /// The severity.
    pub severity: ModelAnomalyWarningSeverity,
    /// The observed count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_count: Option<i64>,
    /// The threshold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<i64>,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<ToolCallId>,
    /// Whether a warning was injected for the model.
    pub warning_injected: bool,
    /// The model-visible warning message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_visible_message_id: Option<MessageId>,
}

/// `NetworkRequestSource`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NetworkRequestSource {
    /// The HTTP client.
    #[serde(rename = "http_client")]
    HttpClient,
    /// A model request.
    #[serde(rename = "model")]
    Model,
    /// A tool.
    #[serde(rename = "tool")]
    Tool,
    /// MCP.
    #[serde(rename = "mcp")]
    Mcp,
    /// A plugin.
    #[serde(rename = "plugin")]
    Plugin,
    /// Unknown.
    #[serde(rename = "unknown")]
    Unknown,
}

/// `NetworkRequestLifecycleStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NetworkRequestLifecycleStatus {
    /// Pending.
    #[serde(rename = "pending")]
    Pending,
    /// Complete.
    #[serde(rename = "complete")]
    Complete,
    /// Failed.
    #[serde(rename = "error")]
    Error,
}

/// `NetworkRequestStatusPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkRequestStatusPayload {
    /// The request.
    pub request_id: String,
    /// The source.
    pub source: NetworkRequestSource,
    /// The state.
    pub status: NetworkRequestLifecycleStatus,
    /// The method.
    pub method: String,
    /// The URL.
    pub url: String,
    /// When it started (ISO string).
    pub started_at: String,
    /// When it completed (ISO string).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    /// The duration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    /// The HTTP status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_code: Option<i64>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<i64>,
    /// The egress facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub egress: Option<HttpClientEgressInfo>,
}

/// Cache hit statistics of a model completion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCacheHit {
    /// Input tokens.
    pub input_tokens: i64,
    /// Cache read tokens.
    pub cache_read_tokens: i64,
    /// Cache write tokens.
    pub cache_write_tokens: i64,
    /// The hit rate of the latest request, or `null`.
    #[serde(with = "js_number_opt")]
    pub latest_hit_rate: Option<f64>,
    /// The overall hit rate, or `null`.
    #[serde(with = "js_number_opt")]
    pub hit_rate: Option<f64>,
    /// Requests counted in the rate.
    pub hit_rate_request_count: i64,
    /// Total input tokens.
    pub total_input_tokens: i64,
    /// Total cache read tokens.
    pub total_cache_read_tokens: i64,
    /// Total cache write tokens.
    pub total_cache_write_tokens: i64,
}

/// The usage of a model completion: the old `TokenUsage` or a `ModelUsage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ModelCompleteUsage {
    /// `TokenUsage` (exactly its keys).
    Token(TokenUsage),
    /// `ModelUsage`.
    Model(ModelUsage),
}

impl ModelCompleteUsage {
    /// The usage read as a `ModelUsage` (the TS cast `payload.usage as ModelUsage`).
    pub fn as_model_usage(&self) -> ModelUsage {
        match self {
            ModelCompleteUsage::Model(usage) => *usage,
            ModelCompleteUsage::Token(usage) => ModelUsage {
                input_tokens: Some(usage.input_tokens),
                output_tokens: Some(usage.output_tokens),
                total_tokens: Some(usage.total_tokens),
                ..ModelUsage::default()
            },
        }
    }
}

/// `ModelCompletePayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCompletePayload {
    /// Cache hit statistics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_hit: Option<ModelCacheHit>,
    /// The content.
    pub content: String,
    /// The context usage breakdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_usage_breakdown: Option<Vec<ContextUsageBreakdownItem>>,
    /// The context window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<i64>,
    /// File changes of the turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_changes: Option<TurnFileChangeSummary>,
    /// The query source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_source: Option<String>,
    /// The stop reason.
    pub stop_reason: String,
    /// Complete tool calls assembled by this request; old events may lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_count: Option<i64>,
    /// The usage.
    pub usage: ModelCompleteUsage,
}

/// `TurnFileChangeSummary`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnFileChangeSummary {
    /// Lines added.
    pub additions: i64,
    /// Lines deleted.
    pub deletions: i64,
    /// Files.
    pub files: i64,
    /// Per file.
    pub items: Vec<TurnFileChangeSummaryItem>,
}

/// `TurnFileChangeSummaryItem`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnFileChangeSummaryItem {
    /// Lines added.
    pub additions: i64,
    /// Lines deleted.
    pub deletions: i64,
    /// The path.
    pub path: String,
    /// The tools that wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_names: Option<Vec<String>>,
    /// Writes.
    pub write_count: i64,
}

/// `ContextUsageBreakdownSource`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContextUsageBreakdownSource {
    /// The system prompt.
    #[serde(rename = "system_prompt")]
    SystemPrompt,
    /// Meta user context.
    #[serde(rename = "meta_user_context")]
    MetaUserContext,
    /// Skills.
    #[serde(rename = "skills")]
    Skills,
    /// Tool prompts.
    #[serde(rename = "tool_prompt")]
    ToolPrompt,
    /// System tool schemas.
    #[serde(rename = "system_tool_schemas")]
    SystemToolSchemas,
    /// MCP tool schemas.
    #[serde(rename = "mcp_tool_schemas")]
    McpToolSchemas,
    /// Messages.
    #[serde(rename = "messages")]
    Messages,
}

/// `ContextUsageBreakdownItem`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextUsageBreakdownItem {
    /// The source.
    pub source: ContextUsageBreakdownSource,
    /// Characters.
    pub chars: i64,
}

/// `ModelErrorPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelErrorPayload {
    /// The error.
    pub error: ErrorPayload,
    /// Whether it may be retried.
    pub retryable: bool,
}

/// `ToolCallScheduledPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallScheduledPayload {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_message_id: Option<MessageId>,
    /// The tool.
    pub tool_name: String,
    /// The input.
    pub input: Value,
    /// Calls it depends on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependencies: Option<Vec<ToolCallId>>,
    /// Its parallel group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel_group_index: Option<i64>,
    /// Whether it may run in parallel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_run_parallel: Option<bool>,
    /// The display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolResultDisplayPayload>,
    /// The schedule.
    pub schedule: ToolSchedulePayload,
}

/// `ToolCallStartedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallStartedPayload {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// When it started.
    #[serde(with = "iso_date")]
    pub started_at: i64,
    /// The display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolResultDisplayPayload>,
    /// The **resolved** side-effect capability of this call (tool metadata plus the runtime
    /// capability for this input, such as Bash's read-only command check). Emitted before the
    /// handler acts, so subscribers know "a write is coming" before the first byte lands; the
    /// dynamic-workflow driver closes the amend-resume import cache from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// See `read_only`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ToolSideEffectScope>,
}

/// `ToolCallProgressPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallProgressPayload {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// Elapsed time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<i64>,
    /// MCP `notifications/progress`: progress, total and message forwarded unchanged.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub progress: Option<f64>,
    /// See `progress`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub total: Option<f64>,
    /// See `progress`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The process id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    /// Stdout bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_bytes: Option<i64>,
    /// Stderr bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_bytes: Option<i64>,
    /// Output bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_bytes: Option<i64>,
    /// An output preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_preview: Option<ExecutionOutputPreview>,
    /// The stdout tail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_tail: Option<String>,
    /// The stderr tail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
}

/// `ToolCallResultPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallResultPayload {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The result.
    pub result: ToolResultPayload,
    /// The duration.
    pub duration: i64,
    /// Skill metadata for telemetry only; never in the model-visible content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_metadata: Option<SkillTelemetryMetadata>,
    /// The plugin owning the tool entry at execution, never inferred from the tool name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

/// `ToolCallErrorPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallErrorPayload {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The error.
    pub error: ErrorPayload,
    /// Skill metadata for telemetry only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_metadata: Option<SkillTelemetryMetadata>,
    /// The plugin owning the tool entry at execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

/// `ToolBatchCompletePayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolBatchCompletePayload {
    /// The calls.
    pub tool_call_ids: Vec<ToolCallId>,
    /// Successes.
    pub success_count: i64,
    /// Errors.
    pub error_count: i64,
}

/// What kind of work a background task is ("workflow" = a CreateWorkflow run; display grouping
/// only).
pub use crate::interfaces::session_port::BackgroundTaskKind;

/// `BackgroundTaskPayloadBase`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundTaskPayloadBase {
    /// The task.
    pub task_id: String,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The kind of work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_kind: Option<BackgroundTaskKind>,
    /// The child session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_session_id: Option<String>,
    /// Whether it is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    /// Why (`interactive_prompt_detected`, `no_output_progress` or another string).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    /// Whether it can be cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancellable: Option<bool>,
    /// When cancellation was requested.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "iso_date_opt"
    )]
    pub cancel_requested_at: Option<i64>,
    /// The command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The state.
    pub status: BackgroundTaskStatus,
    /// The process id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    /// When it started.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "iso_date_opt"
    )]
    pub started_at: Option<i64>,
    /// When it completed.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "iso_date_opt"
    )]
    pub completed_at: Option<i64>,
    /// The output file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    /// The persisted stderr file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_persisted_output_path: Option<String>,
    /// The persisted stdout file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_persisted_output_path: Option<String>,
    /// Output bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_bytes: Option<i64>,
    /// Whether output was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_truncated: Option<bool>,
    /// The output tail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tail: Option<String>,
    /// Stderr bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_bytes: Option<i64>,
    /// The stderr tail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
    /// Stdout bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_bytes: Option<i64>,
    /// The stdout tail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_tail: Option<String>,
    /// The terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_id: Option<String>,
}

/// `BackgroundTaskStartedPayload` (the base with `status: "running"`).
pub type BackgroundTaskStartedPayload = BackgroundTaskPayloadBase;
/// `BackgroundTaskUpdatedPayload`.
pub type BackgroundTaskUpdatedPayload = BackgroundTaskPayloadBase;
/// `BackgroundTaskCompletedPayload` (the base with any status but `running`).
pub type BackgroundTaskCompletedPayload = BackgroundTaskPayloadBase;

/// One workflow run progress event of the parent session (`DynamicWorkflowRunProgressPayload`):
/// the same bounded payload as the `listEvents` page of the run, one serialization for both
/// readers. `type` is taken by the session event envelope, so the engine event kind is
/// `eventType`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunProgressPayload {
    /// The run.
    pub run_id: String,
    /// The CreateWorkflow call that started the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The journal sequence.
    pub sequence: i64,
    /// The engine event kind (run-started, actor-created, node-*, usage-updated, log, report,
    /// phase-entered, run-settled).
    pub event_type: String,
    /// The engine payload.
    pub payload: Map<String, Value>,
    /// Whether the payload was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// Derived: the subagent session of an `actor-created` event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_session_id: Option<String>,
    /// Derived: the run's `run-launched.inputId`, only on `actor-created` / `run-settled`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_input_id: Option<String>,
}

/// `PermissionRequestedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequestedPayload {
    /// The approval mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_mode: Option<PermissionApprovalMode>,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The tool.
    pub tool_name: String,
    /// The risk.
    pub risk_level: RiskLevel,
    /// Why.
    pub reason: String,
    /// The input.
    pub input: Value,
    /// Rules the client may offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_permission_updates: Option<Vec<PermissionUpdate>>,
    /// The subagent that asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<InteractionRequestOrigin>,
    /// The tool's own confirmation preview (`prepareApproval`), reusing the result display
    /// projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolResultDisplayPayload>,
    /// Whether full access may be offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_access_supported: Option<bool>,
    /// Narrows the offered options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options_policy: Option<PermissionOptionsPolicy>,
}

/// A subscriber sandbox instance, identified by (scopeId, generation)
/// (`PluginUiResourceSubscriberRef`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiResourceSubscriberRef {
    /// The instance.
    pub instance: zc_shared::mcp_apps::instance::McpAppInstance,
    /// The scope.
    pub scope_id: String,
    /// The generation.
    pub generation: i64,
}

/// `PluginUiResourceUpdatedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiResourceUpdatedPayload {
    /// The plugin.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The resource.
    pub uri: String,
    /// The subscribers.
    pub subscribers: Vec<PluginUiResourceSubscriberRef>,
}

/// `PluginUiResourceListChangedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiResourceListChangedPayload {
    /// The plugin.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The subscribers.
    pub subscribers: Vec<PluginUiResourceSubscriberRef>,
}

/// One pending page tool call, delivered to the single instance among the subscribers
/// (`PluginUiAppToolCallRequestedPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiAppToolCallRequestedPayload {
    /// An activity marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<bool>,
    /// Whether the call was cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
    /// The plugin.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The subscribers.
    pub subscribers: Vec<PluginUiResourceSubscriberRef>,
    /// The call.
    pub call_id: String,
    /// The tool.
    pub tool_name: String,
    /// The arguments.
    pub arguments: Map<String, Value>,
}

/// `PermissionResolvedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionResolvedPayload {
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The decision.
    pub decision: PermissionDecision,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The modified input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_input: Option<Value>,
}

/// `PermissionDeniedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionDeniedPayload {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The tool.
    pub tool_name: String,
    /// Why.
    pub reason: String,
    /// A summary of the input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_summary: Option<Value>,
}

/// The countdown state of an automatic user input resolution (`UserInputAutoResolutionState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state")]
pub enum UserInputAutoResolutionState {
    /// The grace period before the countdown is shown.
    #[serde(rename = "hiddenGrace", rename_all = "camelCase")]
    HiddenGrace {
        /// Started (epoch ms).
        started_at: i64,
        /// When it becomes visible (epoch ms).
        visible_at: i64,
        /// The deadline (epoch ms).
        deadline_at: i64,
    },
    /// The visible countdown.
    #[serde(rename = "visibleCountdown", rename_all = "camelCase")]
    VisibleCountdown {
        /// Started (epoch ms).
        started_at: i64,
        /// When it became visible (epoch ms).
        visible_at: i64,
        /// The deadline (epoch ms).
        deadline_at: i64,
    },
    /// Snoozed.
    #[serde(rename = "snoozed", rename_all = "camelCase")]
    Snoozed {
        /// Started (epoch ms).
        started_at: i64,
        /// Snoozed (epoch ms).
        snoozed_at: i64,
    },
}

/// `UserInputAutoResolutionUpdatedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInputAutoResolutionUpdatedPayload {
    /// The interaction.
    pub interaction_id: String,
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The state.
    pub auto_resolution: UserInputAutoResolutionState,
}

/// `WorkspaceHookReviewRequestedPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceHookReviewRequestedPayload {
    /// The request.
    pub request: Value,
}

/// How a workspace hook review settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceHookReviewSettledState {
    /// Resolved.
    #[serde(rename = "resolved")]
    Resolved,
    /// Timed out.
    #[serde(rename = "timed_out")]
    TimedOut,
    /// A configuration error.
    #[serde(rename = "configuration_error")]
    ConfigurationError,
}

/// `WorkspaceHookReviewSettledPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewSettledPayload {
    /// The interaction.
    pub interaction_id: String,
    /// The state.
    pub state: WorkspaceHookReviewSettledState,
    /// The reason code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
}

/// `WorkspaceHookReviewSupersededPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookReviewSupersededPayload {
    /// The interaction.
    pub interaction_id: String,
    /// The replacing interaction.
    pub superseded_by_interaction_id: String,
}

/// Soft gate: the admission layer reports pending declarations after evaluation
/// (`WorkspaceHookAdmissionUpdatedPayload`). pendingCount 0 makes the projection set
/// `snapshot.workspaceHookAdmission` to null (the banner disappears).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceHookAdmissionUpdatedPayload {
    /// Pending declarations.
    pub pending_count: i64,
    /// The bundle digest.
    pub bundle_digest: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

/// A permission decision (`PermissionDecision`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionDecision {
    /// Allow.
    #[serde(rename = "allow")]
    Allow,
    /// Deny.
    #[serde(rename = "deny")]
    Deny,
    /// Escalate.
    #[serde(rename = "escalate")]
    Escalate,
    /// Allow with a modified input.
    #[serde(rename = "modify")]
    Modify,
}

/// What happened to the goal (`TargetChangedAction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetChangedAction {
    /// Set.
    #[serde(rename = "set")]
    Set,
    /// Status updated.
    #[serde(rename = "status_updated")]
    StatusUpdated,
    /// Cleared.
    #[serde(rename = "cleared")]
    Cleared,
    /// Usage accounted.
    #[serde(rename = "usage_accounted")]
    UsageAccounted,
    /// A run started.
    #[serde(rename = "run_started")]
    RunStarted,
    /// A run finished.
    #[serde(rename = "run_finished")]
    RunFinished,
    /// The summary changed.
    #[serde(rename = "summary_updated")]
    SummaryUpdated,
}

/// Who changed the goal (`TargetChangedSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetChangedSource {
    /// A command.
    #[serde(rename = "command")]
    Command,
    /// A tool.
    #[serde(rename = "tool")]
    Tool,
    /// The runtime.
    #[serde(rename = "runtime")]
    Runtime,
}

/// `TargetChangedPayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetChangedPayload {
    /// What happened.
    pub action: TargetChangedAction,
    /// Who did it.
    pub source: TargetChangedSource,
    /// The goal now, or `null`.
    pub target: Option<SessionGoal>,
    /// The goal before: absent, `null` or a goal.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub previous_target: Maybe<SessionGoal>,
}

// -----------------------------------------------
// Supporting types
// -----------------------------------------------

/// The type of an input attachment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AttachmentType {
    /// A file.
    #[serde(rename = "file")]
    File,
    /// An image.
    #[serde(rename = "image")]
    Image,
    /// A PDF.
    #[serde(rename = "pdf")]
    Pdf,
    /// A URL.
    #[serde(rename = "url")]
    Url,
}

/// An input attachment (`Attachment`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    /// The type.
    #[serde(rename = "type")]
    pub type_: AttachmentType,
    /// The path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Inline content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

/// The role of a logged model message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelMessageRoleName {
    /// System.
    #[serde(rename = "system")]
    System,
    /// User.
    #[serde(rename = "user")]
    User,
    /// Assistant.
    #[serde(rename = "assistant")]
    Assistant,
    /// Tool.
    #[serde(rename = "tool")]
    Tool,
}

/// A model message as a model request event logs it (`ModelMessage`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelMessage {
    /// The role.
    pub role: ModelMessageRoleName,
    /// The content.
    pub content: String,
    /// Tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCallPayload>>,
    /// The answered tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

/// `ToolCallPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallPayload {
    /// The tool call.
    pub id: ToolCallId,
    /// The tool.
    pub name: String,
    /// The input.
    pub input: Value,
}

/// `ToolResultPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultPayload {
    /// Whether it succeeded.
    pub success: bool,
    /// The content.
    pub content: String,
    /// The display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolResultDisplayPayload>,
    /// Execution telemetry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perf: Option<ToolExecutionTelemetry>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorPayload>,
    /// Whether it was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// The original size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_bytes: Option<i64>,
    /// The returned size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returned_bytes: Option<i64>,
    /// The budget strategy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_strategy: Option<String>,
    /// The artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_path: Option<String>,
}

/// `ToolSchedulePayload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSchedulePayload {
    /// The parallel groups.
    pub parallel_groups: Vec<Vec<ToolCallId>>,
    /// The execution order.
    pub execution_order: Vec<ToolCallId>,
}

/// The old token usage shape (`TokenUsage`); exactly these keys, so a `ModelUsage` is never
/// mistaken for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TokenUsage {
    /// Input tokens.
    pub input_tokens: i64,
    /// Output tokens.
    pub output_tokens: i64,
    /// Total tokens.
    pub total_tokens: i64,
    /// Cache tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_tokens: Option<i64>,
}

/// An error as events carry it (`ErrorPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    /// The code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The original message of the deepest non-wrapper frame of the error chain, for client
    /// telemetry to find the root cause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlying_error_message: Option<String>,
    /// The detail/errorDetails/details of the same frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlying_error_detail: Option<String>,
    /// The type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The message.
    pub message: String,
    /// Aggregatable failure facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<ErrorAttribution>,
    /// Whether it may be retried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    /// The stack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    /// Extra data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Where a failure came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ErrorAttributionSource {
    /// The provider.
    #[serde(rename = "provider")]
    Provider,
    /// The runtime.
    #[serde(rename = "runtime")]
    Runtime,
    /// A tool.
    #[serde(rename = "tool")]
    Tool,
    /// The network.
    #[serde(rename = "network")]
    Network,
}

/// The transport of a failed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ErrorAttributionTransport {
    /// HTTP.
    #[serde(rename = "http")]
    Http,
    /// SSE.
    #[serde(rename = "sse")]
    Sse,
    /// WebSocket.
    #[serde(rename = "websocket")]
    Websocket,
}

/// Only aggregatable failure facts: no request body, credentials, URL or monitoring policy
/// (`ErrorAttribution`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorAttribution {
    /// The source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ErrorAttributionSource>,
    /// The reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_phase: Option<ModelApiErrorPhase>,
    /// The exception class.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception_kind: Option<ModelFailureExceptionKind>,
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
    pub transport: Option<ErrorAttributionTransport>,
    /// The HTTP status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_code: Option<i64>,
    /// The provider's error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_error_code: Option<String>,
    /// Whether it may be retried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    /// A string = this Highspeed card was used, `null` = explicitly not used, absent = an old
    /// agent did not publish it.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub highspeed_card_id: Maybe<String>,
    /// true = this turn's Highspeed failure hit the fallback declaration but no fallback target
    /// could be created, so the turn ended with the real error; the renderer voids the card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highspeed_fallback_unavailable: Option<bool>,
}

// -----------------------------------------------
// Event factory
// -----------------------------------------------

/// The optional fields of [`create_session_event`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreateSessionEventOptions {
    /// The turn.
    pub turn_id: Option<TurnId>,
    /// The trace (a fresh UUID when absent).
    pub trace_id: Option<TraceId>,
    /// The sequence number (0 when absent).
    pub sequence_number: Option<i64>,
}

/// A new event with a fresh id, stamped with the clock's wall time (`createSessionEvent`).
pub fn create_session_event<T: Serialize + ?Sized>(
    clock: &dyn Clock,
    type_: SessionEventType,
    session_id: &SessionId,
    payload: &T,
    options: CreateSessionEventOptions,
) -> SessionEvent {
    SessionEvent {
        id: random_uuid(),
        session_id: session_id.clone(),
        turn_id: options.turn_id,
        type_,
        timestamp: clock.wall_ms(),
        trace_id: options.trace_id.unwrap_or_else(random_uuid),
        sequence_number: options.sequence_number.unwrap_or(0),
        payload: serde_json::to_value(payload)
            .expect("event payloads are plain data with string keys and serialize to JSON"),
    }
}

/// The provider usage of a session's events (`createModelUsageSummaryFromEvents`): successful
/// requests count through `model_complete`; failed requests add only their reported usage from
/// `model_network_status`, so nothing is counted twice.
pub fn create_model_usage_summary_from_events(
    events: &[SessionEvent],
) -> Option<ModelUsageSummary> {
    let mut usages: Vec<ModelUsage> = Vec::new();

    for event in events {
        if event.type_ == SessionEventType::ModelNetworkStatus
            && let Ok(ModelNetworkStatusEvent::ModelRequestFailed(failed)) =
                serde_json::from_value::<ModelNetworkStatusEvent>(event.payload.clone())
            && let Some(usage) = failed.usage
        {
            usages.push(usage);
        }
        if event.type_ != SessionEventType::ModelComplete {
            continue;
        }
        let usage = event
            .payload
            .get("usage")
            .filter(|usage| !usage.is_null())
            .and_then(|usage| serde_json::from_value::<ModelCompleteUsage>(usage.clone()).ok());
        if let Some(usage) = usage {
            usages.push(usage.as_model_usage());
        }
    }

    create_model_usage_summary(&usages)
}

// -----------------------------------------------
// Typed payload view
// -----------------------------------------------

/// The payload of an event, typed by its event type (`SessionEventPayload`).
#[derive(Debug, Clone, PartialEq)]
pub enum SessionEventPayload {
    /// `session_created`.
    SessionCreated(SessionCreatedPayload),
    /// `session_resumed`.
    SessionResumed(SessionResumedPayload),
    /// `session_forked`.
    SessionForked(SessionForkedPayload),
    /// `session_compacted`.
    SessionCompacted(Box<SessionCompactedPayload>),
    /// `session_title_updated`.
    SessionTitleUpdated(SessionTitleUpdatedPayload),
    /// `session_mode_changed`.
    SessionModeChanged(SessionModeChangedPayload),
    /// `turn_started`.
    TurnStarted(Box<TurnStartedPayload>),
    /// `turn_input_received`.
    TurnInputReceived(TurnInputReceivedPayload),
    /// `turn_steer_queued`.
    TurnSteerQueued(Box<TurnSteerQueuedPayload>),
    /// `turn_steer_delivery_changed`.
    TurnSteerDeliveryChanged(Box<TurnSteerDeliveryChangedPayload>),
    /// `turn_steer_dispatch_changed`.
    TurnSteerDispatchChanged(TurnSteerDispatchChangedPayload),
    /// `turn_steer_drained`.
    TurnSteerDrained(TurnSteerDrainedPayload),
    /// `turn_steer_reordered`.
    TurnSteerReordered(TurnSteerReorderedPayload),
    /// `queue_auto_drain_changed`.
    QueueAutoDrainChanged(QueueAutoDrainChangedPayload),
    /// `followup_mode_changed`.
    FollowupModeChanged(FollowupModeChangedPayload),
    /// `turn_steer_rejected`.
    TurnSteerRejected(TurnSteerRejectedPayload),
    /// `turn_steer_discarded`.
    TurnSteerDiscarded(TurnSteerDiscardedPayload),
    /// `session_input_promoted`.
    SessionInputPromoted(SessionInputPromotedPayload),
    /// `turn_complete`.
    TurnComplete(TurnCompletePayload),
    /// `turn_error`.
    TurnError(TurnErrorPayload),
    /// `user_message`.
    UserMessage(UserMessagePayload),
    /// `assistant_message`.
    AssistantMessage(AssistantMessagePayload),
    /// `assistant_feedback_updated`.
    AssistantFeedbackUpdated(AssistantFeedbackUpdatedPayload),
    /// `highspeed_metrics_updated`.
    HighspeedMetricsUpdated(HighspeedMetricsUpdatedPayload),
    /// `system_message`.
    SystemMessage(Box<SystemMessagePayload>),
    /// `model_request`.
    ModelRequest(ModelRequestPayload),
    /// `model_selected`.
    ModelSelected(Box<ModelSelectedPayload>),
    /// `turn_execution_model_fallback`.
    TurnExecutionModelFallback(Box<TurnExecutionModelFallbackPayload>),
    /// `model_streaming`.
    ModelStreaming(ModelStreamingPayload),
    /// `streaming_tool_ledger_updated`.
    StreamingToolLedger(StreamingToolLedgerPayload),
    /// `stream_recovery_anchor_created`.
    StreamRecoveryAnchor(StreamRecoveryAnchorPayload),
    /// `stream_recovery_started`.
    StreamRecoveryStarted(StreamRecoveryStartedPayload),
    /// `stream_recovery_anchor_selected`.
    StreamRecoveryAnchorSelected(StreamRecoveryAnchorSelectedPayload),
    /// `stream_recovery_tail_discarded`.
    StreamRecoveryTailDiscarded(StreamRecoveryTailDiscardedPayload),
    /// `stream_recovery_retry_started`.
    StreamRecoveryRetryStarted(StreamRecoveryRetryStartedPayload),
    /// `stream_recovery_blocked`.
    StreamRecoveryBlocked(StreamRecoveryBlockedPayload),
    /// `model_network_status`.
    ModelNetworkStatus(Box<ModelNetworkStatusPayload>),
    /// `model_anomaly_warning`.
    ModelAnomalyWarning(ModelAnomalyWarningPayload),
    /// `network_request_status`.
    NetworkRequestStatus(Box<NetworkRequestStatusPayload>),
    /// `model_complete`.
    ModelComplete(Box<ModelCompletePayload>),
    /// `target_completion_verification`.
    TargetCompletionVerification(TargetCompletionVerificationPayload),
    /// `model_error`.
    ModelError(Box<ModelErrorPayload>),
    /// `tool_call_scheduled`.
    ToolCallScheduled(Box<ToolCallScheduledPayload>),
    /// `tool_call_started`.
    ToolCallStarted(Box<ToolCallStartedPayload>),
    /// `tool_call_progress`.
    ToolCallProgress(Box<ToolCallProgressPayload>),
    /// `tool_call_result`.
    ToolCallResult(Box<ToolCallResultPayload>),
    /// `tool_call_error`.
    ToolCallError(Box<ToolCallErrorPayload>),
    /// `tool_batch_complete`.
    ToolBatchComplete(ToolBatchCompletePayload),
    /// `background_task_started` / `background_task_updated` / `background_task_completed`.
    BackgroundTask(Box<BackgroundTaskPayloadBase>),
    /// `dynamic_workflow_run_progress`.
    DynamicWorkflowRunProgress(DynamicWorkflowRunProgressPayload),
    /// `permission_requested`.
    PermissionRequested(Box<PermissionRequestedPayload>),
    /// `permission_resolved`.
    PermissionResolved(PermissionResolvedPayload),
    /// `permission_denied`.
    PermissionDenied(PermissionDeniedPayload),
    /// `plugin_ui_resource_updated`.
    PluginUiResourceUpdated(PluginUiResourceUpdatedPayload),
    /// `plugin_ui_resource_list_changed`.
    PluginUiResourceListChanged(PluginUiResourceListChangedPayload),
    /// `plugin_ui_app_tool_call_requested`.
    PluginUiAppToolCallRequested(PluginUiAppToolCallRequestedPayload),
    /// `user_input_auto_resolution_updated`.
    UserInputAutoResolutionUpdated(UserInputAutoResolutionUpdatedPayload),
    /// `workspace_hook_review_requested`.
    WorkspaceHookReviewRequested(WorkspaceHookReviewRequestedPayload),
    /// `workspace_hook_review_settled`.
    WorkspaceHookReviewSettled(WorkspaceHookReviewSettledPayload),
    /// `workspace_hook_review_superseded`.
    WorkspaceHookReviewSuperseded(WorkspaceHookReviewSupersededPayload),
    /// `workspace_hook_admission_updated`.
    WorkspaceHookAdmissionUpdated(WorkspaceHookAdmissionUpdatedPayload),
    /// `hook_run_*`.
    HookRunLifecycle(Box<HookRunLifecyclePayload>),
    /// `compact_started` / `compact_completed` / `compact_failed`.
    CompactLifecycle(Box<CompactLifecyclePayload>),
    /// `microcompact_boundary`.
    MicrocompactBoundary(Box<MicrocompactBoundaryEventPayload>),
    /// `checkpoint_created`.
    CheckpointCreated(Box<CheckpointCreatedPayload>),
    /// `rewind_triggered`.
    RewindTriggered(Box<RewindTriggeredPayload>),
    /// `compact_boundary`.
    CompactBoundary(Box<CompactBoundaryPayload>),
    /// `target_changed`.
    TargetChanged(Box<TargetChangedPayload>),
    /// An event type without a payload interface (`session_ended`, `subagent_*`,
    /// `plugin_ui_instance_closed`, `interrupt`, `cancel`, `resume`, `error`).
    Other(Value),
}

impl SessionEventPayload {
    /// Decodes `payload` as the payload interface of `event_type`.
    pub fn decode(
        event_type: SessionEventType,
        payload: &Value,
    ) -> Result<SessionEventPayload, serde_json::Error> {
        use SessionEventPayload as P;
        use SessionEventType as T;
        fn read<D: serde::de::DeserializeOwned>(payload: &Value) -> Result<D, serde_json::Error> {
            serde_json::from_value(payload.clone())
        }
        Ok(match event_type {
            T::SessionCreated => P::SessionCreated(read(payload)?),
            T::SessionResumed => P::SessionResumed(read(payload)?),
            T::SessionForked => P::SessionForked(read(payload)?),
            T::SessionCompacted => P::SessionCompacted(read(payload)?),
            T::SessionTitleUpdated => P::SessionTitleUpdated(read(payload)?),
            T::SessionModeChanged => P::SessionModeChanged(read(payload)?),
            T::TurnStarted => P::TurnStarted(read(payload)?),
            T::TurnInputReceived => P::TurnInputReceived(read(payload)?),
            T::TurnSteerQueued => P::TurnSteerQueued(read(payload)?),
            T::TurnSteerDeliveryChanged => P::TurnSteerDeliveryChanged(read(payload)?),
            T::TurnSteerDispatchChanged => P::TurnSteerDispatchChanged(read(payload)?),
            T::TurnSteerDrained => P::TurnSteerDrained(read(payload)?),
            T::TurnSteerReordered => P::TurnSteerReordered(read(payload)?),
            T::QueueAutoDrainChanged => P::QueueAutoDrainChanged(read(payload)?),
            T::FollowupModeChanged => P::FollowupModeChanged(read(payload)?),
            T::TurnSteerRejected => P::TurnSteerRejected(read(payload)?),
            T::TurnSteerDiscarded => P::TurnSteerDiscarded(read(payload)?),
            T::SessionInputPromoted => P::SessionInputPromoted(read(payload)?),
            T::TurnComplete => P::TurnComplete(read(payload)?),
            T::TurnError => P::TurnError(read(payload)?),
            T::UserMessage => P::UserMessage(read(payload)?),
            T::AssistantMessage => P::AssistantMessage(read(payload)?),
            T::AssistantFeedbackUpdated => P::AssistantFeedbackUpdated(read(payload)?),
            T::HighspeedMetricsUpdated => P::HighspeedMetricsUpdated(read(payload)?),
            T::SystemMessage => P::SystemMessage(read(payload)?),
            T::ModelRequest => P::ModelRequest(read(payload)?),
            T::ModelSelected => P::ModelSelected(read(payload)?),
            T::TurnExecutionModelFallback => P::TurnExecutionModelFallback(read(payload)?),
            T::ModelStreaming => P::ModelStreaming(read(payload)?),
            T::StreamingToolLedgerUpdated => P::StreamingToolLedger(read(payload)?),
            T::StreamRecoveryAnchorCreated => P::StreamRecoveryAnchor(read(payload)?),
            T::StreamRecoveryStarted => P::StreamRecoveryStarted(read(payload)?),
            T::StreamRecoveryAnchorSelected => P::StreamRecoveryAnchorSelected(read(payload)?),
            T::StreamRecoveryTailDiscarded => P::StreamRecoveryTailDiscarded(read(payload)?),
            T::StreamRecoveryRetryStarted => P::StreamRecoveryRetryStarted(read(payload)?),
            T::StreamRecoveryBlocked => P::StreamRecoveryBlocked(read(payload)?),
            T::ModelNetworkStatus => P::ModelNetworkStatus(read(payload)?),
            T::ModelAnomalyWarning => P::ModelAnomalyWarning(read(payload)?),
            T::NetworkRequestStatus => P::NetworkRequestStatus(read(payload)?),
            T::ModelComplete => P::ModelComplete(read(payload)?),
            T::ModelError => P::ModelError(read(payload)?),
            T::ToolCallScheduled => P::ToolCallScheduled(read(payload)?),
            T::ToolCallStarted => P::ToolCallStarted(read(payload)?),
            T::ToolCallProgress => P::ToolCallProgress(read(payload)?),
            T::ToolCallResult => P::ToolCallResult(read(payload)?),
            T::ToolCallError => P::ToolCallError(read(payload)?),
            T::ToolBatchComplete => P::ToolBatchComplete(read(payload)?),
            T::BackgroundTaskStarted | T::BackgroundTaskUpdated | T::BackgroundTaskCompleted => {
                P::BackgroundTask(read(payload)?)
            }
            T::DynamicWorkflowRunProgress => P::DynamicWorkflowRunProgress(read(payload)?),
            T::PermissionRequested => P::PermissionRequested(read(payload)?),
            T::PermissionResolved => P::PermissionResolved(read(payload)?),
            T::PermissionDenied => P::PermissionDenied(read(payload)?),
            T::PluginUiResourceUpdated => P::PluginUiResourceUpdated(read(payload)?),
            T::PluginUiResourceListChanged => P::PluginUiResourceListChanged(read(payload)?),
            T::PluginUiAppToolCallRequested => P::PluginUiAppToolCallRequested(read(payload)?),
            T::UserInputAutoResolutionUpdated => P::UserInputAutoResolutionUpdated(read(payload)?),
            T::WorkspaceHookReviewRequested => P::WorkspaceHookReviewRequested(read(payload)?),
            T::WorkspaceHookReviewSettled => P::WorkspaceHookReviewSettled(read(payload)?),
            T::WorkspaceHookReviewSuperseded => P::WorkspaceHookReviewSuperseded(read(payload)?),
            T::WorkspaceHookAdmissionUpdated => P::WorkspaceHookAdmissionUpdated(read(payload)?),
            T::HookRunStarted
            | T::HookRunProgress
            | T::HookRunCompleted
            | T::HookRunFailed
            | T::HookRunBlocked => P::HookRunLifecycle(read(payload)?),
            T::CompactStarted | T::CompactCompleted | T::CompactFailed => {
                P::CompactLifecycle(read(payload)?)
            }
            T::CompactBoundary => P::CompactBoundary(read(payload)?),
            T::MicrocompactBoundary => P::MicrocompactBoundary(read(payload)?),
            T::RewindTriggered => P::RewindTriggered(read(payload)?),
            T::CheckpointCreated => P::CheckpointCreated(read(payload)?),
            T::TargetChanged => P::TargetChanged(read(payload)?),
            T::TargetCompletionVerification => P::TargetCompletionVerification(read(payload)?),
            T::SessionEnded
            | T::PluginUiInstanceClosed
            | T::SubagentSpawned
            | T::SubagentMessage
            | T::SubagentStopped
            | T::Interrupt
            | T::Cancel
            | T::Resume
            | T::Error => P::Other(payload.clone()),
        })
    }

    /// The payload as JSON.
    pub fn to_value(&self) -> Result<Value, serde_json::Error> {
        use SessionEventPayload as P;
        match self {
            P::SessionCreated(p) => serde_json::to_value(p),
            P::SessionResumed(p) => serde_json::to_value(p),
            P::SessionForked(p) => serde_json::to_value(p),
            P::SessionCompacted(p) => serde_json::to_value(p),
            P::SessionTitleUpdated(p) => serde_json::to_value(p),
            P::SessionModeChanged(p) => serde_json::to_value(p),
            P::TurnStarted(p) => serde_json::to_value(p),
            P::TurnInputReceived(p) => serde_json::to_value(p),
            P::TurnSteerQueued(p) => serde_json::to_value(p),
            P::TurnSteerDeliveryChanged(p) => serde_json::to_value(p),
            P::TurnSteerDispatchChanged(p) => serde_json::to_value(p),
            P::TurnSteerDrained(p) => serde_json::to_value(p),
            P::TurnSteerReordered(p) => serde_json::to_value(p),
            P::QueueAutoDrainChanged(p) => serde_json::to_value(p),
            P::FollowupModeChanged(p) => serde_json::to_value(p),
            P::TurnSteerRejected(p) => serde_json::to_value(p),
            P::TurnSteerDiscarded(p) => serde_json::to_value(p),
            P::SessionInputPromoted(p) => serde_json::to_value(p),
            P::TurnComplete(p) => serde_json::to_value(p),
            P::TurnError(p) => serde_json::to_value(p),
            P::UserMessage(p) => serde_json::to_value(p),
            P::AssistantMessage(p) => serde_json::to_value(p),
            P::AssistantFeedbackUpdated(p) => serde_json::to_value(p),
            P::HighspeedMetricsUpdated(p) => serde_json::to_value(p),
            P::SystemMessage(p) => serde_json::to_value(p),
            P::ModelRequest(p) => serde_json::to_value(p),
            P::ModelSelected(p) => serde_json::to_value(p),
            P::TurnExecutionModelFallback(p) => serde_json::to_value(p),
            P::ModelStreaming(p) => serde_json::to_value(p),
            P::StreamingToolLedger(p) => serde_json::to_value(p),
            P::StreamRecoveryAnchor(p) => serde_json::to_value(p),
            P::StreamRecoveryStarted(p) => serde_json::to_value(p),
            P::StreamRecoveryAnchorSelected(p) => serde_json::to_value(p),
            P::StreamRecoveryTailDiscarded(p) => serde_json::to_value(p),
            P::StreamRecoveryRetryStarted(p) => serde_json::to_value(p),
            P::StreamRecoveryBlocked(p) => serde_json::to_value(p),
            P::ModelNetworkStatus(p) => serde_json::to_value(p),
            P::ModelAnomalyWarning(p) => serde_json::to_value(p),
            P::NetworkRequestStatus(p) => serde_json::to_value(p),
            P::ModelComplete(p) => serde_json::to_value(p),
            P::TargetCompletionVerification(p) => serde_json::to_value(p),
            P::ModelError(p) => serde_json::to_value(p),
            P::ToolCallScheduled(p) => serde_json::to_value(p),
            P::ToolCallStarted(p) => serde_json::to_value(p),
            P::ToolCallProgress(p) => serde_json::to_value(p),
            P::ToolCallResult(p) => serde_json::to_value(p),
            P::ToolCallError(p) => serde_json::to_value(p),
            P::ToolBatchComplete(p) => serde_json::to_value(p),
            P::BackgroundTask(p) => serde_json::to_value(p),
            P::DynamicWorkflowRunProgress(p) => serde_json::to_value(p),
            P::PermissionRequested(p) => serde_json::to_value(p),
            P::PermissionResolved(p) => serde_json::to_value(p),
            P::PermissionDenied(p) => serde_json::to_value(p),
            P::PluginUiResourceUpdated(p) => serde_json::to_value(p),
            P::PluginUiResourceListChanged(p) => serde_json::to_value(p),
            P::PluginUiAppToolCallRequested(p) => serde_json::to_value(p),
            P::UserInputAutoResolutionUpdated(p) => serde_json::to_value(p),
            P::WorkspaceHookReviewRequested(p) => serde_json::to_value(p),
            P::WorkspaceHookReviewSettled(p) => serde_json::to_value(p),
            P::WorkspaceHookReviewSuperseded(p) => serde_json::to_value(p),
            P::WorkspaceHookAdmissionUpdated(p) => serde_json::to_value(p),
            P::HookRunLifecycle(p) => serde_json::to_value(p),
            P::CompactLifecycle(p) => serde_json::to_value(p),
            P::MicrocompactBoundary(p) => serde_json::to_value(p),
            P::CheckpointCreated(p) => serde_json::to_value(p),
            P::RewindTriggered(p) => serde_json::to_value(p),
            P::CompactBoundary(p) => serde_json::to_value(p),
            P::TargetChanged(p) => serde_json::to_value(p),
            P::Other(value) => Ok(value.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_rt::FakeClock;

    /// Every `model_streaming` row of the original, read and written again, is the same text.
    #[test]
    fn model_streaming_payloads_keep_the_recorded_key_order() {
        let mut rows = 0;
        for line in include_str!("../../../../lanes/t23/turn_payload_probe.out").lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            if row[1] != "model_streaming" {
                continue;
            }
            rows += 1;
            let payload: ModelStreamingPayload = serde_json::from_value(row[2].clone()).unwrap();
            assert_eq!(serde_json::to_string(&payload).unwrap(), row[2].to_string());
        }
        assert_eq!(rows, 16);
    }

    #[test]
    fn event_types_round_trip_their_wire_strings() {
        assert_eq!(SessionEventType::ALL.len(), 85);
        for event_type in SessionEventType::ALL {
            let value = serde_json::to_value(event_type).unwrap();
            assert_eq!(value, json!(event_type.as_str()));
            let back: SessionEventType = serde_json::from_value(value).unwrap();
            assert_eq!(back, *event_type);
        }
    }

    #[test]
    fn event_envelope_round_trips_with_iso_timestamp() {
        let text = r#"{"id":"e1","sessionId":"sess_1","type":"turn_complete","timestamp":"2026-11-24T18:58:28.000Z","traceId":"t1","sequenceNumber":3,"payload":{"response":"ok","tokenCount":5,"toolCallCount":0,"duration":12,"resultType":"success"}}"#;
        let event: SessionEvent = serde_json::from_str(text).unwrap();
        assert_eq!(event.timestamp, 1_795_546_708_000);
        assert_eq!(serde_json::to_string(&event).unwrap(), text);
        let SessionEventPayload::TurnComplete(payload) = event.typed_payload().unwrap() else {
            panic!("wrong payload variant");
        };
        assert_eq!(payload.result_type, TurnResultType::Success);
    }

    #[test]
    fn create_session_event_stamps_clock_and_ids() {
        let clock = FakeClock::new(1_000);
        let event = create_session_event(
            &clock,
            SessionEventType::QueueAutoDrainChanged,
            &"sess_1".to_string(),
            &QueueAutoDrainChangedPayload { auto_drain: true },
            CreateSessionEventOptions {
                turn_id: Some("turn_1".to_string()),
                ..CreateSessionEventOptions::default()
            },
        );
        assert_eq!(event.timestamp, 1_000);
        assert_eq!(event.sequence_number, 0);
        assert_eq!(event.id.len(), 36);
        assert_eq!(event.trace_id.len(), 36);
        assert_ne!(event.id, event.trace_id);
        assert_eq!(event.payload, json!({"autoDrain": true}));
    }

    #[test]
    fn usage_summary_counts_completions_and_failed_usage_once() {
        let clock = FakeClock::new(0);
        let session = "s".to_string();
        let events = [
            create_session_event(
                &clock,
                SessionEventType::ModelComplete,
                &session,
                &json!({"content": "", "stopReason": "stop", "usage": {"inputTokens": 10, "outputTokens": 2, "totalTokens": 12}}),
                CreateSessionEventOptions::default(),
            ),
            create_session_event(
                &clock,
                SessionEventType::ModelNetworkStatus,
                &session,
                &json!({
                    "type": "model_request_failed", "timestamp": "x", "traceId": "t",
                    "requestId": "r", "providerId": "p", "modelId": "m", "transport": "sse",
                    "attempt": 1, "maxAttempts": 3, "reason": "server_error", "retryable": true,
                    "message": "boom", "usage": {"inputTokens": 4}
                }),
                CreateSessionEventOptions::default(),
            ),
            create_session_event(
                &clock,
                SessionEventType::ModelNetworkStatus,
                &session,
                &json!({"type": "model_request_started"}),
                CreateSessionEventOptions::default(),
            ),
        ];
        let summary = create_model_usage_summary_from_events(&events).unwrap();
        assert_eq!(summary.model_request_count, 2);
        assert_eq!(summary.input_tokens, 14);
        assert_eq!(summary.total_tokens, 16);
        assert_eq!(create_model_usage_summary_from_events(&[]), None);
    }

    #[test]
    fn launch_meta_is_bounded() {
        let mut args = Map::new();
        args.insert("blob".to_string(), Value::String("x".repeat(5000)));
        let meta = WorkflowLaunchMeta {
            run_id: "r".to_string(),
            tool_call_id: "launch-1".to_string(),
            name: Some("lint".to_string()),
            scope: None,
            path: None,
            args: Some(args),
            description: Some("\u{4f60}".repeat(600)),
            display: None,
            script: Some("s".repeat(WORKFLOW_LAUNCH_SCRIPT_MAX_CHARS + 1)),
            amend: None,
        };
        let bounded = bound_workflow_launch_meta(&meta);
        assert_eq!(
            Value::Object(bounded.args.unwrap()),
            json!({"\u{2026}": "arguments omitted (5011 bytes)"})
        );
        let description = bounded.description.unwrap();
        assert_eq!(description.chars().count(), 500);
        assert!(description.ends_with('\u{2026}'));
        assert_eq!(bounded.script, None);
        assert_eq!(bounded.name.as_deref(), Some("lint"));
    }

    #[test]
    fn helper_numbers_and_dates_match_json_stringify() {
        #[derive(Serialize, Deserialize)]
        struct Probe {
            #[serde(with = "js_number")]
            a: f64,
            #[serde(with = "js_number_opt")]
            b: Option<f64>,
            #[serde(
                default,
                skip_serializing_if = "Option::is_none",
                with = "iso_date_opt"
            )]
            c: Option<i64>,
        }
        let probe = Probe {
            a: 3.0,
            b: None,
            c: Some(0),
        };
        assert_eq!(
            serde_json::to_string(&probe).unwrap(),
            r#"{"a":3,"b":null,"c":"1970-01-01T00:00:00.000Z"}"#
        );
        let back: Probe = serde_json::from_str(r#"{"a":0.5,"b":2,"c":null}"#).unwrap();
        assert_eq!((back.a, back.b, back.c), (0.5, Some(2.0), None));
    }

    #[test]
    fn payload_shapes_round_trip() {
        let cases = [
            (
                SessionEventType::UserInputAutoResolutionUpdated,
                r#"{"interactionId":"i","toolCallId":"t","autoResolution":{"state":"snoozed","startedAt":1,"snoozedAt":2}}"#,
            ),
            (
                SessionEventType::ModelSelected,
                r#"{"modelSelection":{"providerId":"p","modelId":"m"},"previousModelSelection":null,"contextWindow":null}"#,
            ),
            (
                SessionEventType::TargetChanged,
                r#"{"action":"cleared","source":"command","target":null}"#,
            ),
            (
                SessionEventType::AssistantFeedbackUpdated,
                r#"{"entityId":"e","feedback":null}"#,
            ),
            (SessionEventType::Interrupt, r#"{"anything":[1]}"#),
        ];
        for (event_type, text) in cases {
            let value: Value = serde_json::from_str(text).unwrap();
            let payload = SessionEventPayload::decode(event_type, &value).unwrap();
            assert_eq!(
                serde_json::to_string(&payload.to_value().unwrap()).unwrap(),
                text,
                "{event_type:?}"
            );
        }
    }
}
