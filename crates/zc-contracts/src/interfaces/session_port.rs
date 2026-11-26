//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/session.port.ts`: the core session
//! interfaces (event store, live sink, projection, reducer, session manager), the collaboration
//! modes and the turn input shapes.
//!
//! Differences from the TypeScript:
//! - `PortError` is defined here: it is the error of every port of this crate (lanes/o4/API.md
//!   section 2). The TS ports reject with arbitrary `Error`s.
//! - `inheritPermissionMode` is generic over `T extends CollaborationMode | undefined`; in Rust it
//!   takes and returns `Option<CollaborationMode>`.
//! - `Date` fields are epoch milliseconds that serialize as ISO strings.
//! - `Session` holds its event store and reducer as `Arc<dyn ...>`.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use zc_rt::{CancelReason, RtError};

use super::permission_port::{PermissionApprovalMode, PermissionOptionsPolicy, PermissionUpdate};
use super::runtime_input_presentation::RuntimeInputPresentation;
use super::shared::{InteractionRequestOrigin, MessageId, QueryId, SessionId, TraceId, TurnId};
use crate::compact::index::CompactProjectionInfo;
use crate::errors::index::ContractsError;
use crate::events::session_events::{ErrorAttribution, SessionEvent, iso_date, iso_date_opt};
use crate::events::stream_recovery_events::{
    StreamRecoveryAnchorProjectionInfo, StreamingToolLedgerProjectionInfo,
};
use crate::model::model::ModelSelection;
use crate::rewind::index::{CheckpointProjectionInfo, RewindProjectionInfo};
use crate::tools::target::{GoalCompletionVerificationOutput, SessionGoal};
use crate::tools::tool_result_metadata::ToolResultDisplayPayload;
use crate::tracing::tracer::TraceContext;

// -----------------------------------------------
// Port error
// -----------------------------------------------

/// The error every port of `zc-contracts` returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortError {
    /// The operation observed a cancelled token; never reported as a failure.
    Cancelled(CancelReason),
    /// The implementation does not provide this optional method (TS: the method is absent).
    Unsupported {
        /// The TS name of the method (`commitForkBundle`).
        method: &'static str,
    },
    /// The implementation failed (TS: the promise rejected with an `Error`).
    Failed {
        /// The error class name (`Error`, `SessionNotFoundError`, ...).
        name: String,
        /// The error message, as the TS error carried it.
        message: String,
    },
}

impl PortError {
    /// A plain `Error` with `message`.
    pub fn failed(message: impl Into<String>) -> PortError {
        PortError::Failed {
            name: "Error".to_string(),
            message: message.into(),
        }
    }

    /// A failure with an explicit error class name.
    pub fn named(name: impl Into<String>, message: impl Into<String>) -> PortError {
        PortError::Failed {
            name: name.into(),
            message: message.into(),
        }
    }

    /// True for `Cancelled`.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, PortError::Cancelled(_))
    }

    /// The `message` the TS error would carry.
    pub fn message(&self) -> String {
        match self {
            PortError::Cancelled(reason) => reason.to_string(),
            PortError::Unsupported { method } => format!("{method} is not supported"),
            PortError::Failed { message, .. } => message.clone(),
        }
    }
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PortError::Cancelled(reason) => write!(f, "cancelled: {reason}"),
            PortError::Unsupported { method } => write!(f, "{method} is not supported"),
            PortError::Failed { name, message } => write!(f, "{name}: {message}"),
        }
    }
}

impl std::error::Error for PortError {}

impl From<RtError> for PortError {
    fn from(error: RtError) -> Self {
        match error {
            RtError::Cancelled(reason) => PortError::Cancelled(reason),
            other => PortError::failed(other.to_string()),
        }
    }
}

impl From<zc_schema::SchemaError> for PortError {
    fn from(error: zc_schema::SchemaError) -> Self {
        PortError::named("ZodError", error.to_string())
    }
}

impl From<zc_schema::zod3::SchemaError> for PortError {
    fn from(error: zc_schema::zod3::SchemaError) -> Self {
        PortError::named("ZodError", error.to_string())
    }
}

// -----------------------------------------------
// Collaboration Mode and Risk Level
// -----------------------------------------------

/// How much the agent may do without asking (`CollaborationMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CollaborationMode {
    /// Read-only planning.
    #[serde(rename = "plan")]
    Plan,
    /// Build.
    #[serde(rename = "build")]
    Build,
    /// Edit.
    #[serde(rename = "edit")]
    Edit,
    /// Everything without asking.
    #[serde(rename = "yolo")]
    Yolo,
    /// Everything except dangerous commands.
    #[serde(rename = "guarded")]
    Guarded,
    /// Automatic (not implemented yet).
    #[serde(rename = "auto")]
    Auto,
}

impl CollaborationMode {
    /// The wire string of the mode.
    pub fn as_str(self) -> &'static str {
        match self {
            CollaborationMode::Plan => "plan",
            CollaborationMode::Build => "build",
            CollaborationMode::Edit => "edit",
            CollaborationMode::Yolo => "yolo",
            CollaborationMode::Guarded => "guarded",
            CollaborationMode::Auto => "auto",
        }
    }
}

/// A guarded parent only tightens an internally derived YOLO; other explicit child modes keep
/// their own policy.
pub fn inherit_permission_mode(
    parent: Option<CollaborationMode>,
    resolved: Option<CollaborationMode>,
) -> Option<CollaborationMode> {
    if parent == Some(CollaborationMode::Guarded) && resolved == Some(CollaborationMode::Yolo) {
        Some(CollaborationMode::Guarded)
    } else {
        resolved
    }
}

/// From strictest to most permissive by each mode's default policy; `auto` is not implemented yet
/// and takes no part in comparisons. Exception: guarded's dangerous-command approval comes before
/// allow rules, so with allow rules configured build/edit may let through a command guarded would
/// ask about.
const PERMISSION_MODE_STRICTNESS: &[CollaborationMode] = &[
    CollaborationMode::Plan,
    CollaborationMode::Build,
    CollaborationMode::Edit,
    CollaborationMode::Guarded,
    CollaborationMode::Yolo,
];

/// A child mode can only tighten its parent: returns the stricter of the two; when either side
/// cannot be compared, the parent wins.
pub fn restrict_permission_mode(
    parent: CollaborationMode,
    child: CollaborationMode,
) -> CollaborationMode {
    let rank = |mode| PERMISSION_MODE_STRICTNESS.iter().position(|m| *m == mode);
    match (rank(parent), rank(child)) {
        (Some(parent_rank), Some(child_rank)) if child_rank < parent_rank => child,
        _ => parent,
    }
}

/// The state of a session (`SessionStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionStatus {
    /// Idle.
    #[serde(rename = "idle")]
    Idle,
    /// A turn runs.
    #[serde(rename = "running")]
    Running,
    /// Waiting for the user.
    #[serde(rename = "waiting")]
    Waiting,
    /// Paused.
    #[serde(rename = "paused")]
    Paused,
    /// Completed.
    #[serde(rename = "completed")]
    Completed,
    /// Failed.
    #[serde(rename = "error")]
    Error,
}

/// The risk of a tool call (`RiskLevel`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RiskLevel {
    /// Low.
    #[serde(rename = "low")]
    Low,
    /// Medium.
    #[serde(rename = "medium")]
    Medium,
    /// High.
    #[serde(rename = "high")]
    High,
    /// Critical.
    #[serde(rename = "critical")]
    Critical,
}

/// How an input is delivered (`InputDelivery`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InputDelivery {
    /// Decide automatically.
    #[serde(rename = "auto")]
    Auto,
    /// Start a new turn.
    #[serde(rename = "start_turn")]
    StartTurn,
    /// Steer the active turn.
    #[serde(rename = "steer_active_turn")]
    SteerActiveTurn,
}

/// Why a steer input was rejected (`TurnSteerRejectReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnSteerRejectReason {
    /// No turn is active.
    #[serde(rename = "no_active_turn")]
    NoActiveTurn,
    /// The expected turn is not the active one.
    #[serde(rename = "expected_turn_mismatch")]
    ExpectedTurnMismatch,
    /// The active turn cannot be steered.
    #[serde(rename = "turn_not_steerable")]
    TurnNotSteerable,
    /// The input is empty.
    #[serde(rename = "empty_input")]
    EmptyInput,
    /// The input is too large.
    #[serde(rename = "input_too_large")]
    InputTooLarge,
}

// -----------------------------------------------
// Session Event Store Port
// -----------------------------------------------

/// The resident size of the in-memory event store; only for local memory diagnostics
/// (`SessionEventStoreStats`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionEventStoreStats {
    /// Sessions held.
    pub sessions: i64,
    /// Events held.
    pub events: i64,
    /// Transient events evicted so far by the turn window policy; always 0 when unbounded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evicted_events: Option<i64>,
    /// Transient events still resident (the running turn plus one lagging turn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retained_transient: Option<i64>,
}

/// The session event log (`SessionEventStorePort`).
pub trait SessionEventStorePort: Send + Sync {
    /// Appends an event and returns it as stored (with its sequence number).
    fn append(&self, event: SessionEvent) -> Result<SessionEvent, PortError>;
    /// Every event of a session.
    fn get_events(&self, session_id: &SessionId) -> Result<Vec<SessionEvent>, PortError>;
    /// The events after `sequence_number`.
    fn get_events_after(
        &self,
        session_id: &SessionId,
        sequence_number: i64,
    ) -> Result<Vec<SessionEvent>, PortError>;
    /// The highest sequence number of a session.
    fn get_latest_sequence_number(&self, session_id: &SessionId) -> Result<i64, PortError>;
    /// Drops a session's events.
    fn delete_session(&self, session_id: &SessionId) -> Result<(), PortError>;
    /// Synchronous O(sessions) read-only statistics; persistent implementations may not provide
    /// them.
    fn get_stats(&self) -> Option<SessionEventStoreStats> {
        None
    }
    /// Time-based fallback eviction of transient events, triggered by a low-frequency tick;
    /// returns the number evicted. Persistent implementations may not provide it.
    fn prune_transient_events(&self, now_ms: Option<i64>) -> Option<i64> {
        let _ = now_ms;
        None
    }
}

// -----------------------------------------------
// Live Session Event Sink Port
// -----------------------------------------------

/// Receives every event live (`SessionEventSink`).
pub trait SessionEventSink: Send + Sync {
    /// Called for each event.
    fn on_session_event(&self, event: &SessionEvent);
}

// -----------------------------------------------
// Session Projection Port
// -----------------------------------------------

/// The state of a session folded from its events (`SessionProjection`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionProjection {
    /// The session.
    pub id: SessionId,
    /// When the session was created.
    #[serde(with = "iso_date")]
    pub created_at: i64,
    /// When the session last changed.
    #[serde(with = "iso_date")]
    pub updated_at: i64,
    /// The collaboration mode.
    pub mode: CollaborationMode,
    /// Whether plan mode is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    /// The session state.
    pub status: SessionStatus,
    /// Turns so far.
    pub turn_count: i64,
    /// Tokens so far.
    pub total_token_count: i64,
    /// Context tokens in use.
    pub context_used: i64,
    /// The context window.
    pub context_window: i64,
    /// Permission requests waiting for an answer.
    pub pending_permissions: Vec<PendingPermission>,
    /// Steer inputs waiting to be injected.
    pub pending_steer_inputs: Vec<PendingSteerInputInfo>,
    /// Tool calls in flight.
    pub active_tool_calls: Vec<ActiveToolCall>,
    /// The streaming tool ledger.
    pub streaming_tool_ledger: Vec<StreamingToolLedgerProjectionInfo>,
    /// Background tasks.
    pub background_tasks: Vec<BackgroundTaskInfo>,
    /// The running turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_turn_id: Option<TurnId>,
    /// The last error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<ErrorInfo>,
    /// The last compaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_compact: Option<CompactProjectionInfo>,
    /// The last checkpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checkpoint: Option<CheckpointProjectionInfo>,
    /// The last stream recovery anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_stream_recovery_anchor: Option<StreamRecoveryAnchorProjectionInfo>,
    /// The last rewind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_rewind: Option<RewindProjectionInfo>,
    /// The session goal: absent, `null` or a goal.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub target: zc_json::Maybe<SessionGoal>,
    /// Completion verification results.
    pub target_completion_verifications: Vec<GoalCompletionVerificationOutput>,
    /// The completion verification timeline.
    pub target_completion_verification_timeline: Vec<TargetCompletionVerificationProjectionInfo>,
}

/// The state of one completion verification (`TargetCompletionVerificationProjectionInfo.status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetCompletionVerificationProjectionStatus {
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

/// One entry of the completion verification timeline
/// (`TargetCompletionVerificationProjectionInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetCompletionVerificationProjectionInfo {
    /// The goal.
    pub target_id: String,
    /// The state.
    pub status: TargetCompletionVerificationProjectionStatus,
    /// The verification.
    pub verification_id: String,
    /// The verifier's output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<GoalCompletionVerificationOutput>,
    /// The goal iteration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_iteration: Option<i64>,
    /// The assistant message the verification is anchored to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_assistant_message_id: Option<MessageId>,
    /// The turn the verification is anchored to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_turn_id: Option<TurnId>,
    /// When it started.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "iso_date_opt"
    )]
    pub started_at: Option<i64>,
    /// When it last changed.
    #[serde(with = "iso_date")]
    pub updated_at: i64,
}

/// A permission request waiting for an answer (`PendingPermission`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPermission {
    /// The approval mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_mode: Option<PermissionApprovalMode>,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The tool call.
    pub tool_call_id: String,
    /// The tool.
    pub tool_name: String,
    /// Why the tool asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The risk.
    pub risk_level: RiskLevel,
    /// The tool input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<serde_json::Value>,
    /// Rules the client may offer to remember.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_permission_updates: Option<Vec<PermissionUpdate>>,
    /// The subagent that asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<InteractionRequestOrigin>,
    /// The ask preview the request event carried; a dialog rebuilt by cold recovery still needs
    /// its image, so it must be part of the projection state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolResultDisplayPayload>,
    /// Narrows the offered options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options_policy: Option<PermissionOptionsPolicy>,
    /// When the request was made.
    #[serde(with = "iso_date")]
    pub requested_at: i64,
}

/// A steer input waiting to be injected (`PendingSteerInputInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingSteerInputInfo {
    /// The pending input.
    pub pending_input_id: String,
    /// The input text.
    pub input: String,
    /// A preview of the input.
    pub input_preview: String,
    /// The input size.
    pub input_size: i64,
    /// The command kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_kind: Option<TurnSteerCommandKind>,
    /// Where the input came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TurnSteerSource>,
    /// How the input is presented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_presentation: Option<RuntimeInputPresentation>,
    /// Tools hidden while this queued input is consumed; an automation input queued while busy
    /// must keep the restriction when it is consumed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_disallowlist: Option<Vec<String>>,
    /// When the input was queued.
    #[serde(with = "iso_date")]
    pub queued_at: i64,
    /// The turn it targets.
    pub target_turn_id: TurnId,
    /// The trace.
    pub trace_id: TraceId,
    /// The admission metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<TurnInputIntentMetadata>,
}

/// A tool call in flight (`ActiveToolCall`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveToolCall {
    /// The tool call.
    pub tool_call_id: String,
    /// The tool.
    pub tool_name: String,
    /// The state.
    pub status: ToolCallStatus,
    /// When it started.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "iso_date_opt"
    )]
    pub started_at: Option<i64>,
}

/// The state of a tool call (`ToolCallStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCallStatus {
    /// Waiting.
    #[serde(rename = "pending")]
    Pending,
    /// Running.
    #[serde(rename = "running")]
    Running,
    /// Completed.
    #[serde(rename = "completed")]
    Completed,
    /// Failed.
    #[serde(rename = "failed")]
    Failed,
    /// Denied.
    #[serde(rename = "denied")]
    Denied,
}

/// The state of a background task (`BackgroundTaskInfoStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BackgroundTaskInfoStatus {
    /// Running.
    #[serde(rename = "running")]
    Running,
    /// Completed.
    #[serde(rename = "completed")]
    Completed,
    /// Failed.
    #[serde(rename = "failed")]
    Failed,
    /// Timed out.
    #[serde(rename = "timed_out")]
    TimedOut,
    /// Cancelled.
    #[serde(rename = "cancelled")]
    Cancelled,
    /// The process could not be spawned.
    #[serde(rename = "spawn_error")]
    SpawnError,
    /// Lost (the owner went away).
    #[serde(rename = "lost")]
    Lost,
}

/// What kind of work a background task is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BackgroundTaskKind {
    /// A shell command.
    #[serde(rename = "bash")]
    Bash,
    /// A subagent.
    #[serde(rename = "subagent")]
    Subagent,
    /// A workflow run.
    #[serde(rename = "workflow")]
    Workflow,
}

/// A background task as the projection shows it (`BackgroundTaskInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundTaskInfo {
    /// The task.
    pub task_id: String,
    /// The tool call that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The tool that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// What kind of work it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_kind: Option<BackgroundTaskKind>,
    /// The child session of a subagent task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_session_id: Option<String>,
    /// Whether the task is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    /// Why it is blocked.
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
    pub status: BackgroundTaskInfoStatus,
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
    /// The combined output file.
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
    /// Whether the output was truncated.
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
    /// The terminal the task runs in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_id: Option<String>,
}

/// The answer to a background task cancellation (`BackgroundTaskCancelResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundTaskCancelResult {
    /// Whether the task was cancelled.
    pub cancelled: bool,
    /// Why not, or how.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The task after the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<BackgroundTaskInfo>,
    /// The state.
    pub status: BackgroundTaskInfoStatus,
    /// The task.
    pub task_id: String,
}

/// An error as the projection shows it (`ErrorInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorInfo {
    /// Aggregatable failure facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<ErrorAttribution>,
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The error type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The message.
    pub message: String,
}

// -----------------------------------------------
// Event Reducer Port
// -----------------------------------------------

/// Folds events into a projection (`EventReducerPort`). The TS methods throw a `ZodError` on a
/// malformed compact boundary, checkpoint or rewind payload; here that is the `Err`, as is a
/// payload that does not decode as its event's interface.
pub trait EventReducerPort: Send + Sync {
    /// Folds a whole event list.
    fn reduce(&self, events: &[SessionEvent]) -> Result<SessionProjection, ContractsError>;
    /// Applies one event.
    fn apply(
        &self,
        projection: SessionProjection,
        event: &SessionEvent,
    ) -> Result<SessionProjection, ContractsError>;
}

// -----------------------------------------------
// Session Manager Port
// -----------------------------------------------

/// Creates, resumes and lists sessions (`SessionManagerPort`).
pub trait SessionManagerPort: Send + Sync {
    /// Creates a session.
    fn create_session(&self, config: SessionConfig) -> Result<Session, PortError>;
    /// Resumes a session.
    fn resume_session(&self, session_id: &SessionId) -> Result<Session, PortError>;
    /// Forks a session at an event sequence number.
    fn fork_session(
        &self,
        session_id: &SessionId,
        fork_point: Option<i64>,
    ) -> Result<Session, PortError>;
    /// One session.
    fn get_session(&self, session_id: &SessionId) -> Result<Option<Session>, PortError>;
    /// Every session.
    fn list_sessions(&self) -> Result<Vec<SessionSummary>, PortError>;
}

/// How a session is created (`SessionConfig`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionConfig {
    /// The collaboration mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<CollaborationMode>,
    /// The context window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<i64>,
    /// The trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<TraceId>,
}

/// A live session (`Session`).
#[derive(Clone)]
pub struct Session {
    /// The session.
    pub id: SessionId,
    /// Its configuration.
    pub config: SessionConfig,
    /// Its event log.
    pub event_store: Arc<dyn SessionEventStorePort>,
    /// Its projection.
    pub projection: SessionProjection,
    /// Its reducer.
    pub event_reducer: Arc<dyn EventReducerPort>,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("id", &self.id)
            .field("config", &self.config)
            .field("projection", &self.projection)
            .finish_non_exhaustive()
    }
}

/// `modelSelectionScope` of a steer input: only `"execution"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnSteerModelSelectionScope {
    /// The selection applies to this execution only.
    #[serde(rename = "execution")]
    Execution,
}

/// An input for the active turn (`TurnSteerInput`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnSteerInput {
    /// A selection made for this execution must not become the default of the ordinary session;
    /// carries no request credentials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection_scope: Option<TurnSteerModelSelectionScope>,
    /// Only highspeed-card inputs carry an ordinary model snapshot, without credentials; used to
    /// update the session on admission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highspeed_fallback_selection: Option<ModelSelection>,
    /// The input text.
    pub input: String,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<QueryId>,
    /// The turn the client expects to steer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_turn_id: Option<TurnId>,
    /// The command kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_kind: Option<TurnSteerCommandKind>,
    /// Where the input came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TurnSteerSource>,
    /// How the input is presented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_presentation: Option<RuntimeInputPresentation>,
    /// Queue or guide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<TurnSteerDeliveryMode>,
    /// The admission metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<TurnInputIntentMetadata>,
    /// Unresolved attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<PendingTurnAttachment>>,
    /// The pending input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_input_id: Option<String>,
    /// The trace context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_context: Option<TraceContext>,
    /// Tools not exposed to the provider while this input is consumed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_disallowlist: Option<Vec<String>>,
}

/// What a steer command is (`TurnSteerCommandKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnSteerCommandKind {
    /// Send text.
    #[serde(rename = "sendText")]
    SendText,
    /// A goal command.
    #[serde(rename = "sendGoalCommand")]
    SendGoalCommand,
    /// Compact.
    #[serde(rename = "compact")]
    Compact,
}

/// Where a steer input came from (`TurnSteerSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnSteerSource {
    /// Feedback on a plan approval.
    #[serde(rename = "plan_approval_feedback")]
    PlanApprovalFeedback,
    /// Feedback on a workflow refine.
    #[serde(rename = "workflow_refine_feedback")]
    WorkflowRefineFeedback,
}

/// Input delivery semantics (`TurnSteerDeliveryMode`):
/// - `queue`: a queued future intent; consuming it starts a new product turn (one turn each,
///   with its own reply, work time and edit range);
/// - `guide`: extra guidance for the work in progress, inlined in the current turn without a new
///   turn.
///
/// The runtime injects both the same way (at a boundary); they differ only in presentation and
/// ledger semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TurnSteerDeliveryMode {
    /// Inline in the current turn.
    #[serde(rename = "guide")]
    Guide,
    /// A new turn when consumed.
    #[serde(rename = "queue")]
    Queue,
}

/// `schemaVersion` of the highspeed metadata: only `1` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HighspeedSchemaVersion1;

impl Serialize for HighspeedSchemaVersion1 {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(1)
    }
}

impl<'de> Deserialize<'de> for HighspeedSchemaVersion1 {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if f64::deserialize(deserializer)? == 1.0 {
            Ok(HighspeedSchemaVersion1)
        } else {
            Err(serde::de::Error::custom("expected schemaVersion 1"))
        }
    }
}

/// Why a highspeed execution fell back to the session model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HighspeedFallbackReason {
    /// The card expired.
    #[serde(rename = "highspeed_card_expired")]
    HighspeedCardExpired,
    /// The highspeed request failed.
    #[serde(rename = "highspeed_request_failed")]
    HighspeedRequestFailed,
    /// The highspeed selection is unavailable.
    #[serde(rename = "highspeed_selection_unavailable")]
    HighspeedSelectionUnavailable,
}

/// The persisted contract of `message.data` `metadata.highspeed`; carries no runtime credentials
/// (`HighspeedMessageMetadata`). Z.ai account feature: kept as plain data only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighspeedMessageMetadata {
    /// Always 1.
    pub schema_version: HighspeedSchemaVersion1,
    /// The card.
    pub card_id: String,
    /// The task.
    pub task_id: String,
    /// The provider.
    pub provider: String,
    /// The model.
    pub model: String,
    /// When the card was issued (epoch ms).
    pub issued_at: i64,
    /// When the card expires (epoch ms).
    pub expires_at: i64,
    /// Regular tokens per second.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub regular_tps: Option<f64>,
    /// Output tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<i64>,
    /// Duration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    /// Saved duration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_duration_ms: Option<i64>,
    /// Model time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_duration_ms: Option<i64>,
    /// Tool time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_duration_ms: Option<i64>,
    /// Other time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_duration_ms: Option<i64>,
    /// When the execution fell back (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_at: Option<i64>,
    /// Why it fell back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<HighspeedFallbackReason>,
}

/// The protocol-neutral source of an input (`TurnInputSourceMetadata`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TurnInputSourceMetadata {
    /// Sent by a plugin UI on the user's behalf.
    #[serde(rename = "pluginUi", rename_all = "camelCase")]
    PluginUi {
        /// The plugin.
        plugin_id: String,
        /// The tool call that rendered the UI.
        tool_call_id: String,
    },
    /// Sent by a generated UI.
    #[serde(rename = "genUi")]
    GenUi {
        /// The generated UI file.
        path: String,
        /// Its title.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
}

/// A quoted message attached to an input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationQuote {
    /// The quoted text.
    pub text: String,
    /// The file it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The sender's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_name: Option<String>,
    /// The sender.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_id: Option<String>,
    /// The quoted message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// When it was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_at: Option<String>,
}

/// Where an input was typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InputOrigin {
    /// The desktop app.
    #[serde(rename = "desktop")]
    Desktop,
    /// The mobile app.
    #[serde(rename = "mobile")]
    Mobile,
}

/// The bot that received a group message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotIdentity {
    /// The bot's name.
    pub name: String,
    /// The bot's open id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_id: Option<String>,
}

/// One message of a bot group batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotGroupMessage {
    /// Whether the bot was mentioned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentioned_bot: Option<bool>,
    /// The message.
    pub message_id: String,
    /// The sender.
    pub sender_id: String,
    /// The sender's name.
    pub sender_name: String,
    /// The text.
    pub text: String,
    /// Indexes into the attachments.
    pub attachment_indexes: Vec<i64>,
    /// Structured content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_parts: Option<Vec<zc_shared::channel_mention::ChannelContentPart>>,
}

/// The chat platform of a bot group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BotGroupProvider {
    /// Feishu.
    #[serde(rename = "feishu")]
    Feishu,
    /// Lark.
    #[serde(rename = "lark")]
    Lark,
}

/// Who sent a topic message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TopicSenderType {
    /// A user.
    #[serde(rename = "user")]
    User,
    /// An app.
    #[serde(rename = "app")]
    App,
}

/// One message of a topic context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicContextMessage {
    /// The message.
    pub id: String,
    /// The chat.
    pub chat_id: String,
    /// The thread.
    pub thread_id: String,
    /// The sender.
    pub sender_id: String,
    /// Who sent it.
    pub sender_type: TopicSenderType,
    /// The text.
    pub text: String,
    /// When it was created (epoch ms).
    pub created_at: i64,
    /// The message kind.
    pub kind: String,
    /// Whether it was deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted: Option<bool>,
}

/// The topic history attached to a bot group input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicContext {
    /// The checkpoint the history ends at.
    pub checkpoint: String,
    /// Whether messages are missing.
    pub has_gap: bool,
    /// The messages.
    pub messages: Vec<TopicContextMessage>,
}

/// Where a bot group input came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotGroupSource {
    /// The bot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_identity: Option<BotIdentity>,
    /// Whether the bot was mentioned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentioned_bot: Option<bool>,
    /// The app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// Structured content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_parts: Option<Vec<zc_shared::channel_mention::ChannelContentPart>>,
    /// The messages of the batch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<BotGroupMessage>>,
    /// Injected by the host when queued; a historical resource request must not borrow a later
    /// re-authorized version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_id: Option<String>,
    /// The bot.
    pub bot_id: String,
    /// The platform.
    pub provider: BotGroupProvider,
    /// The chat.
    pub chat_id: String,
    /// The thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// The thread's root message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_message_id: Option<String>,
    /// The topic history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_context: Option<TopicContext>,
    /// The sender.
    pub sender_id: String,
    /// The sender's name.
    pub sender_name: String,
    /// The message.
    pub message_id: String,
}

/// The mode fixed with a user submission (`TurnInputIntentMetadata.mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IntentMode {
    /// Build.
    #[serde(rename = "build")]
    Build,
    /// Edit.
    #[serde(rename = "edit")]
    Edit,
    /// Plan.
    #[serde(rename = "plan")]
    Plan,
    /// Yolo.
    #[serde(rename = "yolo")]
    Yolo,
    /// Guarded.
    #[serde(rename = "guarded")]
    Guarded,
}

/// The delivery the client asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RequestedDelivery {
    /// Decide automatically.
    #[serde(rename = "auto")]
    Auto,
    /// Start now.
    #[serde(rename = "startNow")]
    StartNow,
    /// Queue.
    #[serde(rename = "queue")]
    Queue,
    /// Guide.
    #[serde(rename = "guide")]
    Guide,
}

/// The delivery that was admitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AdmittedDelivery {
    /// Start now.
    #[serde(rename = "startNow")]
    StartNow,
    /// Queue.
    #[serde(rename = "queue")]
    Queue,
    /// Guide.
    #[serde(rename = "guide")]
    Guide,
}

/// Where an attachment reference came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AttachmentSourceKind {
    /// Pasted text.
    #[serde(rename = "clipboard-text")]
    ClipboardText,
    /// A topic history.
    #[serde(rename = "topic-history")]
    TopicHistory,
}

/// A resolved attachment reference of an intent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntentAttachmentRef {
    /// The reference.
    #[serde(rename = "ref")]
    pub ref_: String,
    /// The file name.
    pub file_name: String,
    /// The MIME type.
    pub mime: String,
    /// The size.
    pub bytes: i64,
    /// The preview reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_ref: Option<String>,
    /// Where it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<AttachmentSourceKind>,
    /// Messages in a topic history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_count: Option<i64>,
}

/// The `kind` of a shared context reference: only `"shared_context_import"` exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SharedContextRefKind {
    /// An imported shared context.
    #[serde(rename = "shared_context_import")]
    SharedContextImport,
}

/// A shared context attached to an input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedContextRef {
    /// Always `shared_context_import`.
    pub kind: SharedContextRefKind,
    /// The shared context.
    pub context_id: String,
}

/// The original command an edit or retry rebuilds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntentProvenance {
    /// The original command.
    pub source_command_id: String,
    /// The original queue item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_item_id: Option<String>,
    /// The original client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
}

/// Protocol-neutral input intent metadata; bootstrap v4 assembles it into a
/// `ConversationInputIntent` at the event boundary (`TurnInputIntentMetadata`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnInputIntentMetadata {
    /// Whether plan mode was on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_enabled: Option<bool>,
    /// Quoted messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_quotes: Option<Vec<ConversationQuote>>,
    /// Where the input was typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_origin: Option<InputOrigin>,
    /// The bot group the input came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_group_source: Option<BotGroupSource>,
    /// The command.
    pub source_command_id: String,
    /// The queue item.
    pub queue_item_id: String,
    /// The client.
    pub client_id: String,
    /// The command kind.
    pub kind: TurnSteerCommandKind,
    /// The canonical command text that transcript hydration carries through the whole
    /// `ConversationInputIntent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Fixed at admission; queue and guide must not re-read the composer or the latest session
    /// selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The collaboration mode fixed with this user submission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<IntentMode>,
    /// The admission sequence number.
    pub admission_seq: i64,
    /// When the input was admitted (epoch ms).
    pub admitted_at: i64,
    /// The delivery the client asked for.
    pub requested_delivery: RequestedDelivery,
    /// The delivery that was admitted.
    pub admitted_delivery: AdmittedDelivery,
    /// The position in the queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_position: Option<i64>,
    /// Why the requested delivery was not admitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason_code: Option<String>,
    /// Attachment references.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_refs: Option<Vec<IntentAttachmentRef>>,
    /// Highspeed metadata (Z.ai account feature, plain data).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highspeed: Option<HighspeedMessageMetadata>,
    /// Shared contexts attached to the input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_context_refs: Option<Vec<SharedContextRef>>,
    /// A stable trace from a command rebuilt by edit/retry to the original canonical input
    /// cause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<IntentProvenance>,
    /// The source when a plugin UI sent the input (MCP Apps `ui/message`); absent when the user
    /// typed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TurnInputSourceMetadata>,
}

/// The type of a pending attachment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PendingTurnAttachmentType {
    /// A file.
    #[serde(rename = "file")]
    File,
    /// An image.
    #[serde(rename = "image")]
    Image,
    /// A video.
    #[serde(rename = "video")]
    Video,
    /// A PDF.
    #[serde(rename = "pdf")]
    Pdf,
    /// A URL.
    #[serde(rename = "url")]
    Url,
}

/// An attachment description kept in the queue before it is resolved; consumption uses the same
/// resolver as an ordinary turn (`PendingTurnAttachment`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingTurnAttachment {
    /// The attachment type.
    #[serde(rename = "type")]
    pub type_: PendingTurnAttachmentType,
    /// The path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Inline content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Where it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<AttachmentSourceKind>,
    /// Messages in a topic history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_count: Option<i64>,
    /// The file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
}

/// A queued turn input (`PendingTurnInput`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingTurnInput {
    /// The input.
    pub id: String,
    /// The text.
    pub input: String,
    /// When it was queued.
    #[serde(with = "iso_date")]
    pub queued_at: i64,
    /// The trace.
    pub trace_id: TraceId,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<QueryId>,
    /// The command kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_kind: Option<TurnSteerCommandKind>,
    /// Where it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<TurnSteerSource>,
    /// How it is presented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_presentation: Option<RuntimeInputPresentation>,
    /// Queue or guide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<TurnSteerDeliveryMode>,
    /// The admission metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<TurnInputIntentMetadata>,
    /// Unresolved attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<PendingTurnAttachment>>,
    /// Tools not exposed to the provider after this pending input is drained.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_disallowlist: Option<Vec<String>>,
    /// The turn.
    pub turn_id: TurnId,
}

/// The answer to a steer input (`TurnSteerResult`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TurnSteerResult {
    /// The input was queued.
    #[serde(rename = "queued", rename_all = "camelCase")]
    Queued {
        /// The pending input.
        pending_input_id: String,
        /// The queue length after queueing.
        queue_length: i64,
        /// The turn.
        turn_id: TurnId,
    },
    /// The input was rejected.
    #[serde(rename = "rejected", rename_all = "camelCase")]
    Rejected {
        /// The active turn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active_turn_id: Option<TurnId>,
        /// Why.
        reason: TurnSteerRejectReason,
    },
}

/// A session in a list (`SessionSummary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    /// The session.
    pub id: SessionId,
    /// When it was created.
    #[serde(with = "iso_date")]
    pub created_at: i64,
    /// When it last changed.
    #[serde(with = "iso_date")]
    pub updated_at: i64,
    /// The collaboration mode.
    pub mode: CollaborationMode,
    /// The state.
    pub status: SessionStatus,
    /// Turns so far.
    pub turn_count: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn inherit_permission_mode_only_tightens_derived_yolo() {
        use CollaborationMode::*;
        let cases = [
            (Some(Guarded), Some(Yolo), Some(Guarded)),
            (Some(Guarded), Some(Build), Some(Build)),
            (Some(Yolo), Some(Yolo), Some(Yolo)),
            (None, Some(Yolo), Some(Yolo)),
            (Some(Guarded), None, None),
        ];
        for (parent, resolved, expected) in cases {
            assert_eq!(inherit_permission_mode(parent, resolved), expected);
        }
    }

    #[test]
    fn restrict_permission_mode_returns_the_stricter_mode() {
        use CollaborationMode::*;
        let cases = [
            (Yolo, Plan, Plan),
            (Plan, Yolo, Plan),
            (Guarded, Edit, Edit),
            (Edit, Guarded, Edit),
            (Auto, Plan, Auto),
            (Build, Auto, Build),
            (Build, Build, Build),
        ];
        for (parent, child, expected) in cases {
            assert_eq!(restrict_permission_mode(parent, child), expected);
        }
    }

    #[test]
    fn steer_result_is_tagged_by_kind() {
        let value = json!({"kind": "rejected", "reason": "no_active_turn"});
        let result: TurnSteerResult = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&result).unwrap(), value);
        let value = json!({
            "kind": "queued", "pendingInputId": "p1", "queueLength": 2, "turnId": "turn_1"
        });
        let result: TurnSteerResult = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&result).unwrap(), value);
    }

    #[test]
    fn port_error_converts_cancellation() {
        let error = PortError::from(RtError::Cancelled(CancelReason::User));
        assert!(error.is_cancelled());
        assert_eq!(PortError::failed("boom").message(), "boom");
        assert_eq!(
            PortError::Unsupported {
                method: "commitForkBundle"
            }
            .to_string(),
            "commitForkBundle is not supported"
        );
    }
}
