//! Port of `apps/zcode-cli/packages/core/src/runtime/internal-methods.ts` (377 lines): the
//! signatures of the runtime's core methods (`AgentRuntimeCoreMethods`).
//!
//! Mapping (lanes/t5/STATUS.md section 2, rule 5): the interface is a trait that
//! `AgentRuntime` implements (methods/index.rs, part 10); every method takes `&self` and locks
//! per stretch; an `async` method is blocking and returns `Result<T, RuntimeError>`.
//! `signal?: AbortSignal` is `Option<&CancelToken>`. An inline object parameter is a named
//! struct (`FooOptions` / `FooInput`); an intersection `Payload & { traceContext? }` holds the
//! payload as `base` and dereferences to it; a literal union is an enum; `string |
//! TurnSteerInput` is [`SteerInputArg`]; `T | null` is `Option<T>`, and an optional `T | null`
//! is `Option<Option<T>>` (absent, null, value). The `events: SessionEvent[]` arrays the
//! original pushes into are `&mut Vec<SessionEvent>`. An `ActiveTurnSteeringState` argument is
//! identified by its `turn_id`; the method works on the state held in
//! `AgentRuntimeInternal.active_turn` (the original passes the same object). `subscribeEvents`
//! returns its unsubscribe closure; `startMcpStartup` returns the stored startup promise (a
//! `SharedPromise`: the original's promise never rejects, its failures resolve an empty
//! snapshot);
//! `trackResidencyBlockingWork<T>(work: Promise<T>)` takes the work as a closure that runs
//! while it is tracked. All 112 methods compile (`resumeFromStore` unwrapped in the fourth
//! run).

use std::ops::Deref;
use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::events::session_events::{
    ContextUsageBreakdownItem, DynamicWorkflowRunProgressPayload, ModelSelectionOrigin,
    ModelStreamingPayload, SessionEvent, TargetChangedPayload,
    UserInputAutoResolutionUpdatedPayload,
};
use zc_contracts::interfaces::context_source_port::ContextSourceSnapshot;
use zc_contracts::interfaces::execution_port::ExecutionShellSelection;
use zc_contracts::interfaces::mcp_port::McpConnectionSnapshot;
use zc_contracts::interfaces::session_port::{
    CollaborationMode, SessionEventSink, TurnInputIntentMetadata, TurnSteerInput,
    TurnSteerRejectReason, TurnSteerResult,
};
use zc_contracts::interfaces::shared::{MessageId, ProjectId, TurnId};
use zc_contracts::interfaces::subagent_port::SubagentPort;
use zc_contracts::model::index::{ModelToolCall, ModelToolContract, ModelUsageSummary};
use zc_contracts::model::model::Model;
use zc_contracts::skills::index::SkillLoadOutcome;
use zc_contracts::tools::target::SessionGoal;
use zc_contracts::tools::todo::TodoItem;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;
use zc_shared::model_selection::ModelSelection;
use zc_shared::zcode_protocol_v4::workflow_row_meta::BackgroundResultOriginMeta;

use super::command_queue::{RuntimeCommand, RuntimeCommandId};
use super::types::{
    AcquireForegroundPromotionLeaseResult, ActiveTurnInfo, ActiveTurnKind, ActiveTurnSteeringState,
    AgentRuntimeDeps, ContextUsageCategory, ContextUsageCategorySource, ContextUsageConfidence,
    ContextUsageMessageRoleBreakdown, ContextUsageMetric, ContextUsageSkillDetail,
    ContextUsageToolDetail, ContinueActiveTargetLoopOptions, DrainedPendingInputDiagnostics,
    EnqueueSubagentMessageInput, ForegroundPromotionLeaseMode, RunModelTextRequestOptions,
    RuntimeContextBuilder, RuntimeError, RuntimeModelTextResult,
    SealBackgroundTaskNotificationsInput, SharedPromise, StopActiveForegroundExecutionOptions,
    StopActiveForegroundExecutionResult, TurnResult,
};
use crate::agent::message_history::{ModelInputMessage, RuntimeMessageEntry};
use crate::agent::turn_state::ToolScheduleState;
use crate::context::types::OutputStylePromptConfig;
use crate::tool::executor::types::ToolExecutor;
use crate::tool::registry::ToolRegistry;
use crate::tool::scheduler::ToolSchedule;

/// `Pick<AgentRuntimeConfig, "mode" | "planEnabled" | "language" | "outputStyle">`.
#[derive(Debug, Clone, Default)]
pub struct AgentRuntimeConfigUpdate {
    /// `mode`.
    pub mode: Option<CollaborationMode>,
    /// `planEnabled`.
    pub plan_enabled: Option<bool>,
    /// `language`.
    pub language: Option<String>,
    /// `outputStyle`. The original tests `"outputStyle" in patch`: `None` is a patch without
    /// the key, `Some(None)` the key written as `undefined` (clears the style).
    pub output_style: Option<Option<OutputStylePromptConfig>>,
}

/// `ExecutionShellSelection | (() => ExecutionShellSelection)`.
pub enum ShellSelectionArg {
    /// A selection.
    Value(ExecutionShellSelection),
    /// A function that produces it.
    Lazy(Box<dyn FnOnce() -> ExecutionShellSelection + Send>),
}

/// The `input` of `setExecutionState`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetExecutionStateInput {
    /// `mode`.
    pub mode: Option<String>,
    /// `planEnabled`.
    pub plan_enabled: Option<bool>,
}

/// The `options` of `ensureSessionPersistedForExternalActivity`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EnsureSessionPersistedOptions {
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// The `options` of `maybeStartSessionTitleGenerationFromExternalInput`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionTitleFromExternalInputOptions {
    /// `goalSummaryTargetID`.
    pub goal_summary_target_id: Option<String>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// The `input` of `setCustomSessionTitle`.
#[derive(Debug, Clone, PartialEq)]
pub struct SetCustomSessionTitleInput {
    /// `title`.
    pub title: String,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `UserInputAutoResolutionUpdatedPayload & { traceContext?: TraceContext }`.
#[derive(Debug, Clone, PartialEq)]
pub struct UserInputAutoResolutionUpdateInput {
    /// The payload.
    pub base: UserInputAutoResolutionUpdatedPayload,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

impl Deref for UserInputAutoResolutionUpdateInput {
    type Target = UserInputAutoResolutionUpdatedPayload;

    fn deref(&self) -> &UserInputAutoResolutionUpdatedPayload {
        &self.base
    }
}

/// `DynamicWorkflowRunProgressPayload & { traceContext?: TraceContext }`.
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicWorkflowRunProgressInput {
    /// The payload.
    pub base: DynamicWorkflowRunProgressPayload,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

impl Deref for DynamicWorkflowRunProgressInput {
    type Target = DynamicWorkflowRunProgressPayload;

    fn deref(&self) -> &DynamicWorkflowRunProgressPayload {
        &self.base
    }
}

/// The `options` of `maybeStartGoalSummaryTitleGeneration`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GoalSummaryTitleOptions {
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// The `options` of `recordExternalUserPrompt`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecordExternalUserPromptOptions {
    /// `goalSummaryTargetID`.
    pub goal_summary_target_id: Option<String>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// `intent`.
    pub intent: Option<TurnInputIntentMetadata>,
}

/// `string | TurnSteerInput`.
#[derive(Debug, Clone, PartialEq)]
pub enum SteerInputArg {
    /// A text.
    Text(String),
    /// A structured input (boxed: clippy large_enum_variant).
    Input(Box<TurnSteerInput>),
}

/// The `options` of `beginActiveTurn`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BeginActiveTurnOptions {
    /// `inputId`.
    pub input_id: Option<String>,
}

/// The `options` of `rejectTurnSteer`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RejectTurnSteerOptions<'a> {
    /// `activeTurn`.
    pub active_turn: Option<&'a ActiveTurnSteeringState>,
    /// `expectedTurnId`.
    pub expected_turn_id: Option<TurnId>,
    /// `inputPreview`.
    pub input_preview: Option<String>,
    /// `inputSize`.
    pub input_size: Option<usize>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// `"guide.noToolBoundary" | "guide.turnInterrupted"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuideFallbackReasonCode {
    /// `"guide.noToolBoundary"`
    NoToolBoundary,
    /// `"guide.turnInterrupted"`
    TurnInterrupted,
}

impl GuideFallbackReasonCode {
    /// The original's string.
    pub fn as_str(self) -> &'static str {
        match self {
            GuideFallbackReasonCode::NoToolBoundary => "guide.noToolBoundary",
            GuideFallbackReasonCode::TurnInterrupted => "guide.turnInterrupted",
        }
    }
}

/// The `options` of `fallbackPendingGuidesToQueue`.
#[derive(Debug)]
pub struct FallbackPendingGuidesToQueueOptions<'a> {
    /// `activeTurn`.
    pub active_turn: &'a ActiveTurnSteeringState,
    /// `events`.
    pub events: Option<&'a mut Vec<SessionEvent>>,
    /// `reasonCode`.
    pub reason_code: GuideFallbackReasonCode,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `drainPendingInput`.
#[derive(Debug)]
pub struct DrainPendingInputOptions<'a> {
    /// `activeTurn`.
    pub active_turn: &'a ActiveTurnSteeringState,
    /// `events`.
    pub events: &'a mut Vec<SessionEvent>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `acquireForegroundPromotionLease`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcquireForegroundPromotionLeaseOptions {
    /// `leaseId`.
    pub lease_id: String,
    /// `mode`.
    pub mode: ForegroundPromotionLeaseMode,
    /// `promotedInputId`.
    pub promoted_input_id: String,
}

/// The `notification` of `enqueueBackgroundTaskNotification`.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundTaskNotificationInput {
    /// `originMeta`.
    pub origin_meta: Option<BackgroundResultOriginMeta>,
    /// `taskId`.
    pub task_id: Option<String>,
    /// `text`.
    pub text: String,
    /// `toolName`.
    pub tool_name: Option<String>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The result of `drainPendingRuntimeCommandsForActiveLoop`.
#[derive(Debug, Clone, PartialEq)]
pub struct DrainedActiveLoopRuntimeCommands {
    /// `backgroundSubagentResultConsumed`.
    pub background_subagent_result_consumed: bool,
    /// `workflowResultConsumed`.
    pub workflow_result_consumed: bool,
    /// `consumedCommandIds`.
    pub consumed_command_ids: Vec<RuntimeCommandId>,
    /// `drained`.
    pub drained: usize,
    /// `messageIds`.
    pub message_ids: Vec<MessageId>,
    /// `runtimeEntries`.
    pub runtime_entries: Vec<RuntimeMessageEntry>,
}

/// `"turn_cancelled" | "turn_failed" | "session_resumed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiscardPendingInputReason {
    /// `"turn_cancelled"`
    TurnCancelled,
    /// `"turn_failed"`
    TurnFailed,
    /// `"session_resumed"`
    SessionResumed,
}

/// The `options` of `discardPendingInput`.
#[derive(Debug)]
pub struct DiscardPendingInputOptions<'a> {
    /// `activeTurn`.
    pub active_turn: &'a ActiveTurnSteeringState,
    /// `events`.
    pub events: Option<&'a mut Vec<SessionEvent>>,
    /// `reason`.
    pub reason: DiscardPendingInputReason,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `"user_removed" | "promoted"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PendingInputRemovalReason {
    /// `"user_removed"`
    UserRemoved,
    /// `"promoted"`
    Promoted,
}

/// The `options` of `removePendingInputById`.
#[derive(Debug, Clone, PartialEq)]
pub struct RemovePendingInputByIdOptions {
    /// `pendingInputId`.
    pub pending_input_id: String,
    /// `reason`.
    pub reason: PendingInputRemovalReason,
    /// `reservationId`.
    pub reservation_id: Option<String>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `reservePendingInputById`, `markPendingInputPromoting` and
/// `releasePendingInputReservation` (the same three fields).
#[derive(Debug, Clone, PartialEq)]
pub struct PendingInputReservationOptions {
    /// `pendingInputId`.
    pub pending_input_id: String,
    /// `reservationId`.
    pub reservation_id: String,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `editPendingInputById`.
#[derive(Debug, Clone, PartialEq)]
pub struct EditPendingInputByIdOptions {
    /// `pendingInputId`.
    pub pending_input_id: String,
    /// `newText`.
    pub new_text: String,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `reorderPendingInput`.
#[derive(Debug, Clone, PartialEq)]
pub struct ReorderPendingInputOptions {
    /// `pendingInputId`.
    pub pending_input_id: String,
    /// `beforePendingInputId` (`null`: to the end).
    pub before_pending_input_id: Option<String>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `setQueueAutoDrain`.
#[derive(Debug, Clone, PartialEq)]
pub struct SetQueueAutoDrainOptions {
    /// `autoDrain`.
    pub auto_drain: bool,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `"queue" | "guide"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FollowupMode {
    /// `"queue"`
    Queue,
    /// `"guide"`
    Guide,
}

/// The `options` of `setFollowupMode`.
#[derive(Debug, Clone, PartialEq)]
pub struct SetFollowupModeOptions {
    /// `mode`.
    pub mode: FollowupMode,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `emitModelSelected`.
#[derive(Clone)]
pub struct EmitModelSelectedOptions {
    /// `modelSelection`.
    pub model_selection: ModelSelection,
    /// `model`.
    pub model: Option<Arc<dyn Model>>,
    /// `effectiveReasoningLevel`.
    pub effective_reasoning_level: Option<String>,
    /// `previousModelSelection` (absent, `null`, or a selection).
    pub previous_model_selection: Option<Option<ModelSelection>>,
    /// `origin`.
    pub origin: Option<ModelSelectionOrigin>,
    /// `supportedThoughtLevels`.
    pub supported_thought_levels: Option<Vec<String>>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `emitModeChanged`.
#[derive(Debug, Clone, PartialEq)]
pub struct EmitModeChangedOptions {
    /// `mode`.
    pub mode: CollaborationMode,
    /// `previousMode`.
    pub previous_mode: CollaborationMode,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `createContextBuilderFromSnapshot`.
#[derive(Clone, Default)]
pub struct ContextBuilderFromSnapshotOptions {
    /// `memoryIndexContent`.
    pub memory_index_content: Option<String>,
    /// `model`.
    pub model: Option<Arc<dyn Model>>,
    /// `persistEnvInfo`.
    pub persist_env_info: Option<bool>,
}

/// The `options` of `logModelRequestSteeringContext`.
#[derive(Debug, Clone, Copy)]
pub struct ModelRequestSteeringContextOptions<'a> {
    /// `activeTurn`.
    pub active_turn: Option<&'a ActiveTurnSteeringState>,
    /// `drained`.
    pub drained: Option<&'a DrainedPendingInputDiagnostics>,
    /// `messages`.
    pub messages: &'a [ModelInputMessage],
    /// `modelStepCount`.
    pub model_step_count: usize,
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
}

/// `Pick<ContextUsageMetric, "chars" | "tokens">`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContextUsageMetricSize {
    /// `chars`.
    pub chars: u64,
    /// `tokens`.
    pub tokens: u64,
}

/// `TargetChangedPayload & { traceContext: TraceContext }`.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordTargetChangedInput {
    /// The payload.
    pub base: TargetChangedPayload,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

impl Deref for RecordTargetChangedInput {
    type Target = TargetChangedPayload;

    fn deref(&self) -> &TargetChangedPayload {
        &self.base
    }
}

/// The `input` of `recordGoalStateChangeReminder`.
#[derive(Debug, Clone, PartialEq)]
pub struct GoalStateChangeReminderInput {
    /// `text`.
    pub text: String,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// The `options` of `continueActiveTargetIfIdle`.
#[derive(Debug, Clone, Default)]
pub struct ContinueActiveTargetIfIdleOptions {
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `inputId`.
    pub input_id: Option<String>,
    /// `intent`.
    pub intent: Option<TurnInputIntentMetadata>,
    /// `verifyBeforeContinue`.
    pub verify_before_continue: Option<bool>,
}

/// The `input` of `accountTargetTurnCompletion`.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountTargetTurnCompletionInput {
    /// `inputID`.
    pub input_id: String,
    /// `startedAtMs`.
    pub started_at_ms: i64,
    /// `startedTarget`.
    pub started_target: Option<SessionGoal>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `usage`.
    pub usage: Option<ModelUsageSummary>,
}

/// The `input` of `startTargetTurnAccounting`.
#[derive(Debug, Clone, PartialEq)]
pub struct StartTargetTurnAccountingInput {
    /// `inputID`.
    pub input_id: String,
    /// `startedAtMs`.
    pub started_at_ms: i64,
    /// `startedTarget`.
    pub started_target: Option<SessionGoal>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `input` of `heartbeatTargetTurnAccounting`.
#[derive(Debug, Clone, PartialEq)]
pub struct HeartbeatTargetTurnAccountingInput {
    /// `inputID`.
    pub input_id: String,
    /// `seenAtMs`.
    pub seen_at_ms: i64,
    /// `startedTarget`.
    pub started_target: Option<SessionGoal>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `status?: "paused"` of `finishTargetTurnAccounting`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetTurnAccountingStatus {
    /// `"paused"`
    Paused,
}

/// The `input` of `finishTargetTurnAccounting`.
#[derive(Debug, Clone, PartialEq)]
pub struct FinishTargetTurnAccountingInput {
    /// `inputID`.
    pub input_id: String,
    /// `endedAtMs`.
    pub ended_at_ms: i64,
    /// `startedTarget`.
    pub started_target: Option<SessionGoal>,
    /// `status`.
    pub status: Option<TargetTurnAccountingStatus>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The unsubscribe function `subscribeEvents` returns.
pub type Unsubscribe = Box<dyn FnOnce() + Send>;

/// `AgentRuntimeCoreMethods`.
pub trait AgentRuntimeCoreMethods {
    /// `updateConfig(patch)`. `Result`: the original is synchronous but a throw of its
    /// `rebuildContextPrefix` (context builder) leaves it.
    fn update_config(&self, patch: AgentRuntimeConfigUpdate) -> Result<(), RuntimeError>;
    /// `initializeSessionShellEnvironmentIfNeeded(selection)`. `Result`: the original is
    /// synchronous but a throw of its `rebuildContextPrefix` (context builder) leaves it.
    fn initialize_session_shell_environment_if_needed(
        &self,
        selection: ShellSelectionArg,
    ) -> Result<bool, RuntimeError>;
    /// `getSessionShellSelection()`.
    fn get_session_shell_selection(&self) -> Option<ExecutionShellSelection>;
    /// `getMode()`.
    fn get_mode(&self) -> CollaborationMode;
    /// `getPlanEnabled()`.
    fn get_plan_enabled(&self) -> bool;
    /// `grantPermissionFullAccess(interactionId, signal?)`.
    fn grant_permission_full_access(
        &self,
        interaction_id: &str,
        signal: Option<&CancelToken>,
    ) -> Result<String, RuntimeError>;
    /// `setExecutionState(input, traceContext?)`.
    fn set_execution_state(
        &self,
        input: SetExecutionStateInput,
        trace_context: Option<&TraceContext>,
    ) -> Result<(), RuntimeError>;
    /// `getSessionModelSelection()`.
    fn get_session_model_selection(&self) -> Option<ModelSelection>;
    /// `setSessionModelSelection(selection)`.
    fn set_session_model_selection(&self, selection: Option<ModelSelection>);
    /// `getProjectId()`.
    fn get_project_id(&self) -> ProjectId;
    /// `setWorkingDirectory(cwd)`.
    fn set_working_directory(&self, cwd: &str);
    /// `ensureSessionPersistedForExternalActivity(input, options?)`.
    fn ensure_session_persisted_for_external_activity(
        &self,
        input: &str,
        options: Option<EnsureSessionPersistedOptions>,
    ) -> Result<(), RuntimeError>;
    /// `maybeStartSessionTitleGenerationFromExternalInput(input, options?)`.
    fn maybe_start_session_title_generation_from_external_input(
        &self,
        input: &str,
        options: Option<SessionTitleFromExternalInputOptions>,
    );
    /// `setCustomSessionTitle(input)`.
    fn set_custom_session_title(
        &self,
        input: SetCustomSessionTitleInput,
    ) -> Result<(), RuntimeError>;
    /// `recordUserInputAutoResolutionUpdate(input)`.
    fn record_user_input_auto_resolution_update(
        &self,
        input: UserInputAutoResolutionUpdateInput,
    ) -> Result<(), RuntimeError>;
    /// `recordDynamicWorkflowRunProgress(input)`.
    fn record_dynamic_workflow_run_progress(
        &self,
        input: DynamicWorkflowRunProgressInput,
    ) -> Result<(), RuntimeError>;
    /// `maybeStartGoalSummaryTitleGeneration(input, targetID, options?)`.
    fn maybe_start_goal_summary_title_generation(
        &self,
        input: &str,
        target_id: &str,
        options: Option<GoalSummaryTitleOptions>,
    ) -> bool;
    /// `recordExternalUserPrompt(input, options?)`.
    fn record_external_user_prompt(
        &self,
        input: &str,
        options: Option<RecordExternalUserPromptOptions>,
    ) -> Result<MessageId, RuntimeError>;
    /// `getActiveTurnInfo()`.
    fn get_active_turn_info(&self) -> Option<ActiveTurnInfo>;
    /// `enqueueDeferredInput(input)`.
    fn enqueue_deferred_input(&self, input: SteerInputArg)
    -> Result<TurnSteerResult, RuntimeError>;
    /// `steerTurn(input)`.
    fn steer_turn(&self, input: SteerInputArg) -> Result<TurnSteerResult, RuntimeError>;
    /// `beginActiveTurn(turnId, traceContext, kind, steerable, options?)`.
    fn begin_active_turn(
        &self,
        turn_id: &TurnId,
        trace_context: &TraceContext,
        kind: ActiveTurnKind,
        steerable: bool,
        options: Option<BeginActiveTurnOptions>,
    ) -> Result<ActiveTurnSteeringState, RuntimeError>;
    /// `reserveTurnStart(turnId, traceContext, kind)`. Both throw `createTurnInProgressError`
    /// (R-T11-3).
    fn reserve_turn_start(
        &self,
        turn_id: &TurnId,
        trace_context: &TraceContext,
        kind: ActiveTurnKind,
    ) -> Result<(), RuntimeError>;
    /// `releaseTurnStart(turnId)`.
    fn release_turn_start(&self, turn_id: &TurnId);
    /// `finishActiveTurn(activeTurn)`.
    fn finish_active_turn(&self, active_turn: Option<&ActiveTurnSteeringState>);
    /// `createPendingInputId(turnId)`.
    fn create_pending_input_id(&self, turn_id: &TurnId) -> String;
    /// `rejectTurnSteer(reason, options)`.
    fn reject_turn_steer(
        &self,
        reason: TurnSteerRejectReason,
        options: RejectTurnSteerOptions<'_>,
    ) -> Result<TurnSteerResult, RuntimeError>;
    /// `hasPendingInput(activeTurn)`.
    fn has_pending_input(&self, active_turn: &ActiveTurnSteeringState) -> bool;
    /// `hasInlineGuidePendingInput(activeTurn)`.
    fn has_inline_guide_pending_input(&self, active_turn: &ActiveTurnSteeringState) -> bool;
    /// `fallbackPendingGuidesToQueue(options)`.
    fn fallback_pending_guides_to_queue(
        &self,
        options: FallbackPendingGuidesToQueueOptions<'_>,
    ) -> Result<usize, RuntimeError>;
    /// `drainPendingInput(options)`.
    fn drain_pending_input(
        &self,
        options: DrainPendingInputOptions<'_>,
    ) -> Result<Option<DrainedPendingInputDiagnostics>, RuntimeError>;
    /// `enqueueRuntimeCommand(command)`.
    fn enqueue_runtime_command(&self, command: RuntimeCommand);
    /// `drainRuntimeCommandQueue()`.
    fn drain_runtime_command_queue(&self) -> Result<(), RuntimeError>;
    /// `hasActiveOrQueuedTurnWork()`.
    fn has_active_or_queued_turn_work(&self) -> bool;
    /// `hasResidencyBlockingWork()`.
    fn has_residency_blocking_work(&self) -> bool;
    /// `trackResidencyBlockingWork(work)`.
    fn track_residency_blocking_work<T>(
        &self,
        work: impl FnOnce() -> Result<T, RuntimeError>,
    ) -> Result<T, RuntimeError>;
    /// `getActiveForegroundExecutionId()`.
    fn get_active_foreground_execution_id(&self) -> Option<String>;
    /// `acquireForegroundPromotionLease(options)`.
    fn acquire_foreground_promotion_lease(
        &self,
        options: AcquireForegroundPromotionLeaseOptions,
    ) -> AcquireForegroundPromotionLeaseResult;
    /// `releaseForegroundPromotionLease(leaseId)`.
    fn release_foreground_promotion_lease(&self, lease_id: &str) -> bool;
    /// `stopActiveForegroundExecution(options?)`.
    fn stop_active_foreground_execution(
        &self,
        options: Option<StopActiveForegroundExecutionOptions>,
    ) -> StopActiveForegroundExecutionResult;
    /// `enqueueBackgroundTaskNotification(notification)`.
    fn enqueue_background_task_notification(&self, notification: BackgroundTaskNotificationInput);
    /// `enqueueSubagentMessage(input)`.
    fn enqueue_subagent_message(&self, input: EnqueueSubagentMessageInput);
    /// `drainPendingRuntimeCommandsForActiveLoop()`.
    fn drain_pending_runtime_commands_for_active_loop(
        &self,
    ) -> Result<DrainedActiveLoopRuntimeCommands, RuntimeError>;
    /// `sealBackgroundTaskNotifications(input)`.
    fn seal_background_task_notifications(&self, input: SealBackgroundTaskNotificationsInput);
    /// `discardPendingInput(options)`.
    fn discard_pending_input(
        &self,
        options: DiscardPendingInputOptions<'_>,
    ) -> Result<(), RuntimeError>;
    /// `removePendingInputById(options)`.
    fn remove_pending_input_by_id(
        &self,
        options: RemovePendingInputByIdOptions,
    ) -> Result<bool, RuntimeError>;
    /// `reservePendingInputById(options)`.
    fn reserve_pending_input_by_id(
        &self,
        options: PendingInputReservationOptions,
    ) -> Result<bool, RuntimeError>;
    /// `markPendingInputPromoting(options)`.
    fn mark_pending_input_promoting(
        &self,
        options: PendingInputReservationOptions,
    ) -> Result<bool, RuntimeError>;
    /// `releasePendingInputReservation(options)`.
    fn release_pending_input_reservation(
        &self,
        options: PendingInputReservationOptions,
    ) -> Result<bool, RuntimeError>;
    /// `editPendingInputById(options)`.
    fn edit_pending_input_by_id(
        &self,
        options: EditPendingInputByIdOptions,
    ) -> Result<bool, RuntimeError>;
    /// `reorderPendingInput(options)`.
    fn reorder_pending_input(
        &self,
        options: ReorderPendingInputOptions,
    ) -> Result<bool, RuntimeError>;
    /// `setQueueAutoDrain(options)`.
    fn set_queue_auto_drain(&self, options: SetQueueAutoDrainOptions) -> Result<(), RuntimeError>;
    /// `completeExternalQueueDrain()`.
    fn complete_external_queue_drain(&self);
    /// `setFollowupMode(options)`.
    fn set_followup_mode(&self, options: SetFollowupModeOptions) -> Result<(), RuntimeError>;
    /// `emitModelSelected(options)`.
    fn emit_model_selected(&self, options: EmitModelSelectedOptions) -> Result<(), RuntimeError>;
    /// `emitModeChanged(options)`.
    fn emit_mode_changed(&self, options: EmitModeChangedOptions) -> Result<(), RuntimeError>;
    /// `discardPersistedPendingSteerInputs(traceContext)`.
    fn discard_persisted_pending_steer_inputs(
        &self,
        trace_context: &TraceContext,
    ) -> Result<usize, RuntimeError>;
    /// `discardHeldPendingInputById(pendingInputId, traceContext, reservationId?, reason?)`.
    fn discard_held_pending_input_by_id(
        &self,
        pending_input_id: &str,
        trace_context: &TraceContext,
        reservation_id: Option<&str>,
        reason: Option<PendingInputRemovalReason>,
    ) -> Result<bool, RuntimeError>;
    /// `clearAllPendingInputs(traceContext)`.
    fn clear_all_pending_inputs(&self, trace_context: &TraceContext)
    -> Result<usize, RuntimeError>;
    /// `createDefaultSubagentPort(deps)`.
    fn create_default_subagent_port(
        &self,
        deps: &AgentRuntimeDeps,
    ) -> Option<Arc<dyn SubagentPort>>;
    /// `getTools(model?)`. `Result`: the original throws what `resolveToolSearchMode` throws.
    fn get_tools(
        &self,
        model: Option<&Arc<dyn Model>>,
    ) -> Result<Vec<ModelToolContract>, RuntimeError>;
    /// `invalidateToolCache()`.
    fn invalidate_tool_cache(&self);
    /// `getToolRegistry()`.
    fn get_tool_registry(&self) -> Arc<dyn ToolRegistry>;
    /// `getToolExecutor()`.
    fn get_tool_executor(&self) -> Arc<dyn ToolExecutor>;
    /// `subscribeEvents(sink)`.
    fn subscribe_events(&self, sink: Arc<dyn SessionEventSink>) -> Unsubscribe;
    /// `getContextBuilder()`. `Result`: the original throws what
    /// `createContextBuilderFromSnapshot` throws (its `getTools`).
    fn get_context_builder(&self) -> Result<RuntimeContextBuilder, RuntimeError>;
    /// `ensureContextInitialized(traceContext, model?)`.
    fn ensure_context_initialized(
        &self,
        trace_context: &TraceContext,
        model: Option<&Arc<dyn Model>>,
    ) -> Result<(), RuntimeError>;
    /// `getSkillCatalog(traceContext)`.
    fn get_skill_catalog(
        &self,
        trace_context: &TraceContext,
    ) -> Result<SkillLoadOutcome, RuntimeError>;
    /// `createContextBuilderFromSnapshot(snapshot, memoryRoot?, options?)`: `Err` is what
    /// `getTools` / `resolveGenUiOutputDirectory` throw inside it.
    fn create_context_builder_from_snapshot(
        &self,
        snapshot: &ContextSourceSnapshot,
        memory_root: Option<&str>,
        options: Option<ContextBuilderFromSnapshotOptions>,
    ) -> Result<RuntimeContextBuilder, RuntimeError>;
    /// `loadProjectMemoryRoot(traceContext)`.
    fn load_project_memory_root(
        &self,
        trace_context: &TraceContext,
    ) -> Result<Option<String>, RuntimeError>;
    /// `logMemorySkipped(traceContext, reason, context?)`.
    fn log_memory_skipped(
        &self,
        trace_context: &TraceContext,
        reason: &str,
        context: Option<&Map<String, Value>>,
    );
    /// `injectPluginReferenceReminderFromTurn(userInput, traceContext, toolDisallowlist?)`.
    fn inject_plugin_reference_reminder_from_turn(
        &self,
        user_input: &str,
        trace_context: &TraceContext,
        tool_disallowlist: Option<&[String]>,
    ) -> Result<(), RuntimeError>;
    /// `startMcpStartup(traceContext)`.
    fn start_mcp_startup(
        &self,
        trace_context: &TraceContext,
    ) -> Option<SharedPromise<McpConnectionSnapshot>>;
    /// `initializeMcp(traceContext)`.
    fn initialize_mcp(&self, trace_context: &TraceContext) -> Result<(), RuntimeError>;
    /// `refreshMcpToolsIfChanged(traceContext)`.
    fn refresh_mcp_tools_if_changed(
        &self,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError>;
    /// `discoverSkillsForContext(traceContext)`.
    fn discover_skills_for_context(
        &self,
        trace_context: &TraceContext,
    ) -> Result<Option<SkillLoadOutcome>, RuntimeError>;
    /// `createConfigOnlyContextSnapshot(workingDirectory)`.
    fn create_config_only_context_snapshot(&self, working_directory: &str)
    -> ContextSourceSnapshot;
    /// `initializeMessageHistoryFromContext(contextBuilder, traceContext)`: `Err` when the
    /// builder's `build()` fails (the original throws from it).
    fn initialize_message_history_from_context(
        &self,
        context_builder: &RuntimeContextBuilder,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError>;
    /// `extractToolCallsFromResult(result)`.
    fn extract_tool_calls_from_result(&self, result: &Value) -> Vec<ModelToolCall>;
    /// `shouldStreamModelText()`.
    fn should_stream_model_text(&self) -> bool;
    /// `runModelTextRequest(options)`.
    fn run_model_text_request(
        &self,
        options: RunModelTextRequestOptions,
    ) -> Result<RuntimeModelTextResult, RuntimeError>;
    /// `logContextUsageSnapshot(options, snapshot?)`.
    fn log_context_usage_snapshot(
        &self,
        options: &RunModelTextRequestOptions,
        snapshot: Option<&Map<String, Value>>,
    );
    /// `logModelRequestSteeringContext(options)`.
    fn log_model_request_steering_context(&self, options: ModelRequestSteeringContextOptions<'_>);
    /// `buildModelMessageTailDiagnostics(messages, limit?)`.
    fn build_model_message_tail_diagnostics(
        &self,
        messages: &[ModelInputMessage],
        limit: Option<&Value>,
    ) -> Vec<Map<String, Value>>;
    /// `buildContextUsageSnapshot(options)`.
    fn build_context_usage_snapshot(
        &self,
        options: &RunModelTextRequestOptions,
    ) -> Map<String, Value>;
    /// `buildContextUsageBreakdownFromSnapshot(snapshot)`.
    fn build_context_usage_breakdown_from_snapshot(
        &self,
        snapshot: &Map<String, Value>,
    ) -> Vec<ContextUsageBreakdownItem>;
    /// `buildContextUsageCategory(name, source, metric)`.
    fn build_context_usage_category(
        &self,
        name: &str,
        source: ContextUsageCategorySource,
        metric: ContextUsageMetric,
    ) -> ContextUsageCategory;
    /// `buildToolUsageDetail(tool)`.
    fn build_tool_usage_detail(&self, tool: &ModelToolContract) -> ContextUsageToolDetail;
    /// `buildSkillUsageDetails()`.
    fn build_skill_usage_details(&self) -> Vec<ContextUsageSkillDetail>;
    /// `buildMessageRoleBreakdown(messages)`.
    fn build_message_role_breakdown(
        &self,
        messages: &[ModelInputMessage],
    ) -> Vec<ContextUsageMessageRoleBreakdown>;
    /// `estimatedMetric(content, confidence)`.
    fn estimated_metric(
        &self,
        content: &str,
        confidence: ContextUsageConfidence,
    ) -> ContextUsageMetric;
    /// `estimatedMetricFromKnown(chars, tokens, confidence)`.
    fn estimated_metric_from_known(
        &self,
        chars: u64,
        tokens: u64,
        confidence: ContextUsageConfidence,
    ) -> ContextUsageMetric;
    /// `sumMetrics(values, confidence)`.
    fn sum_metrics(
        &self,
        values: &[ContextUsageMetricSize],
        confidence: ContextUsageConfidence,
    ) -> ContextUsageMetric;
    /// `emitModelStreamingEvent(payload, traceContext, events)`.
    fn emit_model_streaming_event(
        &self,
        payload: ModelStreamingPayload,
        trace_context: &TraceContext,
        events: &mut Vec<SessionEvent>,
    ) -> Result<(), RuntimeError>;
    /// `isProjectMemoryEnabled()`.
    fn is_project_memory_enabled(&self) -> bool;
    /// `drainMemoryExtractions(timeoutMs?)` (absent, `null`, or a timeout). No `Result`: the
    /// scheduler's `drain()` awaits its running extraction, whose failures it settles itself.
    fn drain_memory_extractions(&self, timeout_ms: Option<Option<i64>>);
    /// `toScheduleState(schedule)`.
    fn to_schedule_state(&self, schedule: &ToolSchedule) -> ToolScheduleState;
    /// `resumeFromStore(options?)`.
    fn resume_from_store(
        &self,
        options: Option<super::types::ResumeSessionOptions>,
    ) -> Result<super::types::ResumeSessionResult, RuntimeError>;
    /// `readSessionTodosForContext(traceContext)`.
    fn read_session_todos_for_context(
        &self,
        trace_context: &TraceContext,
    ) -> Result<Vec<TodoItem>, RuntimeError>;
    /// `readSessionTargetForContext(traceContext)`.
    fn read_session_target_for_context(
        &self,
        trace_context: &TraceContext,
    ) -> Result<Option<SessionGoal>, RuntimeError>;
    /// `injectTargetStateIntoMessageHistory(target)`.
    fn inject_target_state_into_message_history(&self, target: Option<&SessionGoal>);
    /// `recordTargetChanged(input)`.
    fn record_target_changed(&self, input: RecordTargetChangedInput) -> Result<(), RuntimeError>;
    /// `recordGoalStateChangeReminder(input)`.
    fn record_goal_state_change_reminder(
        &self,
        input: GoalStateChangeReminderInput,
    ) -> Result<(), RuntimeError>;
    /// `continueActiveTargetIfIdle(options?)`.
    fn continue_active_target_if_idle(
        &self,
        options: Option<ContinueActiveTargetIfIdleOptions>,
    ) -> Result<Option<TurnResult>, RuntimeError>;
    /// `continueActiveTargetLoop(options)`.
    fn continue_active_target_loop(
        &self,
        options: ContinueActiveTargetLoopOptions,
    ) -> Result<Option<TurnResult>, RuntimeError>;
    /// `targetContinuationCandidate(traceContext)`.
    fn target_continuation_candidate(
        &self,
        trace_context: &TraceContext,
    ) -> Result<Option<SessionGoal>, RuntimeError>;
    /// `accountTargetTurnCompletion(input)`. No `Result`: the original's body after its two
    /// guards stands in one try/catch that logs and swallows, so its promise never rejects.
    fn account_target_turn_completion(&self, input: AccountTargetTurnCompletionInput);
    /// `startTargetTurnAccounting(input)`. No `Result` (try/catch logs, returns the given goal).
    fn start_target_turn_accounting(
        &self,
        input: StartTargetTurnAccountingInput,
    ) -> Option<SessionGoal>;
    /// `heartbeatTargetTurnAccounting(input)`. No `Result` (try/catch logs at debug).
    fn heartbeat_target_turn_accounting(&self, input: HeartbeatTargetTurnAccountingInput);
    /// `finishTargetTurnAccounting(input)`. No `Result` (try/catch logs, returns the given goal).
    fn finish_target_turn_accounting(
        &self,
        input: FinishTargetTurnAccountingInput,
    ) -> Option<SessionGoal>;
    /// `pauseActiveTargetForCancellation(traceContext)`.
    fn pause_active_target_for_cancellation(
        &self,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError>;
    /// `activatePausedTargetAfterResume(traceContext)`.
    fn activate_paused_target_after_resume(
        &self,
        trace_context: &TraceContext,
    ) -> Result<Option<SessionGoal>, RuntimeError>;
}
