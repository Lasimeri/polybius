//! Port of `apps/zcode-cli/packages/core/src/runtime/internal-turn-methods.ts` (445 lines): the
//! signatures of the runtime's turn methods (`AgentRuntimeTurnMethods`).
//!
//! Mapping: the rules of internal_methods.rs (trait implemented by `AgentRuntime`, blocking
//! methods returning `Result<T, RuntimeError>`, named inline types, `&mut Vec<SessionEvent>`
//! for the event arrays the original pushes into, `Option<&CancelToken>` for `abortSignal`).
//! `TurnState["attachments"]` is `Vec<TurnAttachment>`; `Parameters<SessionStorePort[..]>` are
//! the contracts' `MessageInfo` / `MessagePart` / `CopyFrom`; a `Map<MessageId, ..>` result is an
//! insertion-ordered `Vec` of pairs; `Date` overrides are epoch milliseconds; `unknown` is a
//! `Value`; the `ConversationRewindResult | WorkspaceRewindResult` union is [`RewindResult`].
//!
//! Every method compiles: the four compaction methods and their types were unwrapped in the
//! fourth run (methods/turn_loop_state.rs is done), `stopBackgroundTask` in the fifth
//! (methods/background.rs holds its option and result types).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::compact::index::{
    CompactBoundaryPayload, CompactTimelinePayload, CompactTimelineStatus,
};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType, TurnExecutionKind};
use zc_contracts::interfaces::execution_port::BackgroundExecutionSnapshot;
use zc_contracts::interfaces::permission_port::PermissionBrokerRequest;
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_contracts::interfaces::session_port::{
    BackgroundTaskCancelResult, BackgroundTaskInfo, BackgroundTaskInfoStatus, SessionProjection,
    TurnInputIntentMetadata,
};
use zc_contracts::interfaces::session_store_port::{
    CopyFrom, MessageInfo, MessagePart, MessageVisibility, MessageWithParts,
    SyntheticUserMessageSource, TimelinePartDraft, TokenUsageInfo,
};
use zc_contracts::interfaces::shared::{MessageId, PartId, SessionId, ToolCallId, TurnId};
use zc_contracts::model::index::{
    ModelNetworkStatusEvent, ModelStatusSink, ModelStreamRecoveryStatus,
};
use zc_contracts::model::model::Model;
use zc_contracts::rewind::index::{
    CheckpointCreatedPayload, RewindScope, RewindTargetEvaluation, WorkspaceCheckpointArtifact,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;
use zc_shared::background_bash_output::BackgroundBashOutputResult;
use zc_shared::model_selection::ModelSelection;

use super::methods::turn_loop_state::{
    AutoCompactLoopContext, AutoCompactOutcome, CompactAttemptOutcome, ReactiveCompactLoopContext,
    TurnRequestState,
};
use super::types::{
    ActiveTurnStartReservation, CompactTimelineContext, ConversationBeforeInputForkOptions,
    ConversationRewindResult, ExecuteToolsOptions, ExecuteToolsResult, ExecuteTurnOptions,
    ParsedRewindCommand, PermissionDecisionResult, PromptAdmissionOptions, PromptAdmissionReceipt,
    ResolvedTurnAttachment, RuntimeError, SelectionSideChatCreateOptions,
    StableConversationForkOptions, TurnResult, WorkspaceCheckpointSummary,
    WorkspaceFileRewindApplyResult, WorkspaceFileRewindPreview, WorkspaceForkResult,
    WorkspaceRewindRestoredFile, WorkspaceRewindResult,
};
use crate::agent::message_history::RuntimeMessageEntry;
use crate::agent::turn_state::{ToolCall, TurnAttachment};
use crate::tool::scheduler::ToolSchedule;
use crate::tool::types::ToolExecutionResult;

/// The optional trailing parameters `abortSignal?, inputId?, model?` of `executeManualCompact`.
#[derive(Clone, Copy, Default)]
pub struct ManualCompactTail<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<&'a CancelToken>,
    /// `inputId`.
    pub input_id: Option<&'a str>,
    /// `model`.
    pub model: Option<&'a Arc<dyn Model>>,
}

/// The `context` of `microcompactIfNeeded`.
pub struct MicrocompactContext<'a> {
    /// `model`.
    pub model: Arc<dyn Model>,
    /// `modelStepIndex`.
    pub model_step_index: usize,
    /// `phase`.
    pub phase: zc_contracts::compact::index::CompactPhase,
    /// `turnRequestState`.
    pub turn_request_state: &'a mut TurnRequestState,
}

/// `compactContextTelemetry.tokenSource`: `"estimate" | "provider_usage"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompactTokenSource {
    /// `"estimate"`
    Estimate,
    /// `"provider_usage"`
    ProviderUsage,
}

/// `compactContextTelemetry` of `compactActiveConversation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactContextTelemetry {
    /// `inputTokens`.
    pub input_tokens: i64,
    /// `policyContextWindowTokens`.
    pub policy_context_window_tokens: i64,
    /// `thresholdTokens`.
    pub threshold_tokens: Option<i64>,
    /// `tokenSource`.
    pub token_source: CompactTokenSource,
}

/// `getContinuationTools: () => readonly ModelToolContract[]`.
pub type GetContinuationTools =
    Arc<dyn Fn() -> Vec<zc_contracts::model::index::ModelToolContract> + Send + Sync>;

/// The `options` of `compactActiveConversation`.
#[derive(Clone, Default)]
pub struct CompactActiveConversationOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `compactContextTelemetry`.
    pub compact_context_telemetry: Option<CompactContextTelemetry>,
    /// `autoCompactThreshold`.
    pub auto_compact_threshold: Option<i64>,
    /// `compactReason`.
    pub compact_reason: Option<zc_contracts::compact::index::CompactReason>,
    /// `initialPromptTooLongCause`.
    pub initial_prompt_too_long_cause: Option<RuntimeError>,
    /// `phase`.
    pub phase: Option<zc_contracts::compact::index::CompactPhase>,
    /// `sourceCommandId`.
    pub source_command_id: Option<String>,
    /// `trigger`.
    pub trigger: Option<zc_contracts::compact::index::CompactTrigger>,
    /// `model`.
    pub model: Option<Arc<dyn Model>>,
    /// `agentListingTools` (their `name`s).
    pub agent_listing_tools: Option<Vec<String>>,
    /// `activeEntries`.
    pub active_entries: Option<Vec<RuntimeMessageEntry>>,
    /// `getContinuationTools`.
    pub get_continuation_tools: Option<GetContinuationTools>,
}

/// The result of `compactActiveConversation`.
pub struct CompactActiveConversationResult {
    /// `displayText`.
    pub display_text: String,
    /// `entries`.
    pub entries: Vec<RuntimeMessageEntry>,
    /// `outcome`: `"compacted"` or `"skipped"`.
    pub outcome: CompactAttemptOutcome,
    /// `tokenCount`.
    pub token_count: i64,
}

/// The `options` of `rewindWorkspaceToCheckpoint`.
#[derive(Debug)]
pub struct RewindWorkspaceToCheckpointOptions<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<&'a CancelToken>,
    /// `events`.
    pub events: &'a mut Vec<SessionEvent>,
    /// `targetCheckpointId`.
    pub target_checkpoint_id: Option<String>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `rewindToMessage`, `rewindCascadeToMessage` and `rewindWorkspaceToMessage`.
#[derive(Debug)]
pub struct RewindToMessageOptions<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<&'a CancelToken>,
    /// `events`.
    pub events: &'a mut Vec<SessionEvent>,
    /// `scope`.
    pub scope: RewindScope,
    /// `targetMessageId`.
    pub target_message_id: MessageId,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `rewindConversationToMessage`.
#[derive(Debug)]
pub struct RewindConversationToMessageOptions<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<&'a CancelToken>,
    /// `events`.
    pub events: &'a mut Vec<SessionEvent>,
    /// `targetMessageId`.
    pub target_message_id: MessageId,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `scope`.
    pub scope: Option<RewindScope>,
}

/// `ConversationRewindResult | WorkspaceRewindResult`.
#[derive(Debug, Clone)]
pub enum RewindResult {
    /// A conversation rewind.
    Conversation(Box<ConversationRewindResult>),
    /// A workspace rewind.
    Workspace(Box<WorkspaceRewindResult>),
}

/// The `options` of `finishUnavailableRewind`.
#[derive(Debug)]
pub struct FinishUnavailableRewindOptions<'a> {
    /// `checkpoint`.
    pub checkpoint: Option<CheckpointCreatedPayload>,
    /// `evaluation`.
    pub evaluation: Option<RewindTargetEvaluation>,
    /// `events`.
    pub events: &'a mut Vec<SessionEvent>,
    /// `reason`.
    pub reason: String,
    /// `rewindId`.
    pub rewind_id: String,
    /// `scope`.
    pub scope: Option<RewindScope>,
    /// `targetCheckpointId`.
    pub target_checkpoint_id: Option<String>,
    /// `targetMessageId`.
    pub target_message_id: Option<MessageId>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `copySessionMessagesForFork`.
#[derive(Debug, Clone)]
pub struct CopySessionMessagesForForkOptions {
    /// `forkedSessionId`.
    pub forked_session_id: SessionId,
    /// `messages`.
    pub messages: Vec<MessageWithParts>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The result of `copySessionMessagesForFork`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopiedSessionMessages {
    /// `copiedMessageCount`.
    pub copied_message_count: usize,
    /// `messageIdMap`, in insertion order.
    pub message_id_map: Vec<(MessageId, MessageId)>,
}

/// The `options` of `emitFileMutationCheckpoint`.
#[derive(Debug)]
pub struct EmitFileMutationCheckpointOptions<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<&'a CancelToken>,
    /// `events`.
    pub events: &'a mut Vec<SessionEvent>,
    /// `messageId`.
    pub message_id: MessageId,
    /// `result`.
    pub result: &'a ToolExecutionResult,
    /// `toolMessageId`.
    pub tool_message_id: Option<MessageId>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `cancelBackgroundTask`.
#[derive(Debug, Clone, Default)]
pub struct CancelBackgroundTaskOptions {
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// `reason: "subagent_cancelled"` of `cancelRunningRuntimeBackgroundTasks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CancelRunningBackgroundTasksReason {
    /// `"subagent_cancelled"`
    SubagentCancelled,
}

/// The `input` of `cancelRunningRuntimeBackgroundTasks`.
#[derive(Debug, Clone)]
pub struct CancelRunningRuntimeBackgroundTasksInput {
    /// `reason`.
    pub reason: CancelRunningBackgroundTasksReason,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// The `options` of `listWorkspaceCheckpoints`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListWorkspaceCheckpointsOptions {
    /// `limit`.
    pub limit: Option<usize>,
}

/// The `options` of `forkWorkspaceFromCheckpoint`.
#[derive(Debug, Clone, Default)]
pub struct ForkWorkspaceFromCheckpointOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `forkedSessionId`.
    pub forked_session_id: Option<SessionId>,
    /// `targetCheckpointId`.
    pub target_checkpoint_id: Option<String>,
    /// `targetMessageId`.
    pub target_message_id: Option<MessageId>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// The `options` of `previewWorkspaceFileRewind`.
#[derive(Debug, Clone, Default)]
pub struct PreviewWorkspaceFileRewindOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `targetCheckpointId`.
    pub target_checkpoint_id: Option<String>,
    /// `targetMessageId`.
    pub target_message_id: Option<MessageId>,
    /// `targetMessageIds`.
    pub target_message_ids: Option<Vec<MessageId>>,
    /// `targetTurnId`.
    pub target_turn_id: Option<TurnId>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
}

/// `commitAfterApply: () => Promise<void>`.
pub type CommitAfterApply = Arc<dyn Fn() -> Result<(), RuntimeError> + Send + Sync>;

/// The `options` of `applyWorkspaceFileRewind`.
#[derive(Clone, Default)]
pub struct ApplyWorkspaceFileRewindOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `targetCheckpointId`.
    pub target_checkpoint_id: Option<String>,
    /// `targetMessageId`.
    pub target_message_id: Option<MessageId>,
    /// `targetMessageIds`.
    pub target_message_ids: Option<Vec<MessageId>>,
    /// `targetTurnId`.
    pub target_turn_id: Option<TurnId>,
    /// `traceContext`.
    pub trace_context: Option<TraceContext>,
    /// `commitAfterApply`.
    pub commit_after_apply: Option<CommitAfterApply>,
}

/// `onStatus: (event: ModelNetworkStatusEvent) => void`.
pub type OnModelStatus = Arc<dyn Fn(&ModelNetworkStatusEvent) + Send + Sync>;

/// The `options` of `createModelStatusSink`.
#[derive(Clone, Default)]
pub struct CreateModelStatusSinkOptions {
    /// `persist`.
    pub persist: Option<bool>,
    /// `onStatus`.
    pub on_status: Option<OnModelStatus>,
    /// `streamRecovery`.
    pub stream_recovery: Option<ModelStreamRecoveryStatus>,
}

/// The `overrides` of `buildBackgroundTaskPayload`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BackgroundTaskPayloadOverrides {
    /// `cancelRequestedAt`.
    pub cancel_requested_at: Option<i64>,
    /// `cancellable`.
    pub cancellable: Option<bool>,
    /// `completedAt`.
    pub completed_at: Option<i64>,
    /// `status`.
    pub status: Option<BackgroundTaskInfoStatus>,
}

/// The `update` of `buildCompactTimelinePayload`.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactTimelineUpdate {
    /// `attempt`.
    pub attempt: Option<u32>,
    /// `boundaryId`.
    pub boundary_id: Option<String>,
    /// `endedAt`.
    pub ended_at: Option<i64>,
    /// `maxAttempts`.
    pub max_attempts: Option<u32>,
    /// `postCompactTokenCount`.
    pub post_compact_token_count: Option<i64>,
    /// `reason`.
    pub reason: Option<String>,
    /// `replace`.
    pub replace: Option<bool>,
    /// `status`.
    pub status: CompactTimelineStatus,
    /// `summaryMessageId`.
    pub summary_message_id: Option<MessageId>,
    /// `tailStartMessageId`.
    pub tail_start_message_id: Option<MessageId>,
    /// `truePostCompactTokenCount`.
    pub true_post_compact_token_count: Option<i64>,
}

/// The `options` of `finishCompactTimelineFailure`.
#[derive(Debug)]
pub struct FinishCompactTimelineFailureOptions<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<&'a CancelToken>,
    /// `attempt`.
    pub attempt: Option<u32>,
    /// `error`.
    pub error: &'a RuntimeError,
    /// `events`.
    pub events: &'a mut Vec<SessionEvent>,
    /// `maxAttempts`.
    pub max_attempts: Option<u32>,
    /// `timeline`.
    pub timeline: &'a CompactTimelineContext,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The `options` of `persistCompactSummary`.
#[derive(Clone, Default)]
pub struct PersistCompactSummaryOptions {
    /// `model`.
    pub model: Option<Arc<dyn Model>>,
    /// `operationId`.
    pub operation_id: Option<String>,
    /// `postCompactReminderEntries`.
    pub post_compact_reminder_entries: Option<Vec<RuntimeMessageEntry>>,
}

/// `steerDelivery: "guide" | "queue"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SteerDelivery {
    /// `"guide"`
    Guide,
    /// `"queue"`
    Queue,
}

/// The `options` of `persistUserPrompt`.
#[derive(Debug, Clone, Default)]
pub struct PersistUserPromptOptions {
    /// `steerDelivery`.
    pub steer_delivery: Option<SteerDelivery>,
    /// `inputPresentation`.
    pub input_presentation: Option<RuntimeInputPresentation>,
    /// `sessionInputId`.
    pub session_input_id: Option<String>,
    /// `sourceCommandId`.
    pub source_command_id: Option<String>,
    /// `clientId`.
    pub client_id: Option<String>,
    /// `intent`.
    pub intent: Option<TurnInputIntentMetadata>,
    /// `executionKind`.
    pub execution_kind: Option<TurnExecutionKind>,
    /// `epilogueStart`.
    pub epilogue_start: Option<usize>,
}

/// The `input` of `recordPendingModelChange`.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingModelChangeInput {
    /// `fromModel`.
    pub from_model: Option<ModelSelection>,
    /// `fromModelLabel`.
    pub from_model_label: Option<String>,
    /// `toModel`.
    pub to_model: ModelSelection,
    /// `toModelLabel`.
    pub to_model_label: String,
}

/// The `options` of `persistSyntheticUserNoticeForSession`.
#[derive(Debug, Clone)]
pub struct PersistSyntheticUserNoticeForSessionOptions {
    /// `messageID`.
    pub message_id: MessageId,
    /// `sessionId`.
    pub session_id: SessionId,
    /// `source`.
    pub source: SyntheticUserMessageSource,
    /// `text`.
    pub text: String,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `metadata`.
    pub metadata: Option<Map<String, Value>>,
    /// `visibility`.
    pub visibility: Option<MessageVisibility>,
}

/// The `options` of `persistAssistantTimelinePartForSession`.
#[derive(Debug, Clone)]
pub struct PersistAssistantTimelinePartOptions {
    /// `sessionId`.
    pub session_id: SessionId,
    /// `messageID`.
    pub message_id: Option<MessageId>,
    /// `partID`.
    pub part_id: Option<PartId>,
    /// `parentID`.
    pub parent_id: Option<MessageId>,
    /// `created`.
    pub created: Option<i64>,
    /// `completed`.
    pub completed: Option<i64>,
    /// `finish`.
    pub finish: Option<String>,
    /// `timeline`.
    pub timeline: TimelinePartDraft,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// The result of `persistAssistantTimelinePartForSession`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedTimelinePart {
    /// `messageID`.
    pub message_id: MessageId,
    /// `partID`.
    pub part_id: PartId,
}

/// `error: { name: string; data?: Record<string, unknown> }` of an assistant update.
#[derive(Debug, Clone, PartialEq)]
pub struct AssistantMessageUpdateError {
    /// `name`.
    pub name: String,
    /// `data`.
    pub data: Option<Map<String, Value>>,
}

/// The `update` of `persistAssistantMessage`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AssistantMessageUpdate {
    /// `completed`.
    pub completed: Option<i64>,
    /// `error`.
    pub error: Option<AssistantMessageUpdateError>,
    /// `finish`.
    pub finish: Option<String>,
    /// `tokens` (`ReturnType<typeof toTokenUsageInfo>`).
    pub tokens: Option<TokenUsageInfo>,
}

/// `AgentRuntimeTurnMethods`.
pub trait AgentRuntimeTurnMethods {
    /// `admitPrompt(input, attachments?, options?)`.
    fn admit_prompt(
        &self,
        input: &str,
        attachments: Option<Vec<TurnAttachment>>,
        options: Option<PromptAdmissionOptions>,
    ) -> Result<PromptAdmissionReceipt, RuntimeError>;
    /// `executeTurn(input, attachments?, options?)`.
    fn execute_turn(
        &self,
        input: &str,
        attachments: Option<Vec<TurnAttachment>>,
        options: Option<ExecuteTurnOptions>,
    ) -> Result<TurnResult, RuntimeError>;
    /// `executeTurnCommand(input, attachments?, options?, startReservation?)`.
    fn execute_turn_command(
        &self,
        input: &str,
        attachments: Option<Vec<TurnAttachment>>,
        options: Option<ExecuteTurnOptions>,
        start_reservation: Option<ActiveTurnStartReservation>,
    ) -> Result<TurnResult, RuntimeError>;
    /// `executeManualCompact(input, customInstructions, turnId, turnTraceContext,
    /// abortSignal?, inputId?, model?)`; the three optional trailing parameters are
    /// [`ManualCompactTail`] (clippy too_many_arguments, no `allow`).
    fn execute_manual_compact(
        &self,
        input: &str,
        custom_instructions: Option<&str>,
        turn_id: &TurnId,
        turn_trace_context: &TraceContext,
        tail: ManualCompactTail<'_>,
    ) -> Result<TurnResult, RuntimeError>;
    /// `executeRewindCommand(input, command, turnId, turnTraceContext, abortSignal?,
    /// inputId?)`.
    fn execute_rewind_command(
        &self,
        input: &str,
        command: &ParsedRewindCommand,
        turn_id: &TurnId,
        turn_trace_context: &TraceContext,
        abort_signal: Option<&CancelToken>,
        input_id: Option<&str>,
    ) -> Result<TurnResult, RuntimeError>;
    /// `formatRewindStatus()`.
    fn format_rewind_status(&self) -> Result<String, RuntimeError>;
    /// `rewindWorkspaceToCheckpoint(options)`.
    fn rewind_workspace_to_checkpoint(
        &self,
        options: RewindWorkspaceToCheckpointOptions<'_>,
    ) -> Result<WorkspaceRewindResult, RuntimeError>;
    /// `rewindToMessage(options)`.
    fn rewind_to_message(
        &self,
        options: RewindToMessageOptions<'_>,
    ) -> Result<RewindResult, RuntimeError>;
    /// `rewindCascadeToMessage(options)`.
    fn rewind_cascade_to_message(
        &self,
        options: RewindToMessageOptions<'_>,
    ) -> Result<RewindResult, RuntimeError>;
    /// `rewindConversationToMessage(options)`.
    fn rewind_conversation_to_message(
        &self,
        options: RewindConversationToMessageOptions<'_>,
    ) -> Result<ConversationRewindResult, RuntimeError>;
    /// `rewindWorkspaceToMessage(options)`.
    fn rewind_workspace_to_message(
        &self,
        options: RewindToMessageOptions<'_>,
    ) -> Result<WorkspaceRewindResult, RuntimeError>;
    /// `finishUnavailableRewind(options)`.
    fn finish_unavailable_rewind(
        &self,
        options: FinishUnavailableRewindOptions<'_>,
    ) -> Result<WorkspaceRewindResult, RuntimeError>;
    /// `restoreWorkspaceCheckpointArtifact(artifact, traceContext, abortSignal?)`.
    fn restore_workspace_checkpoint_artifact(
        &self,
        artifact: &WorkspaceCheckpointArtifact,
        trace_context: &TraceContext,
        abort_signal: Option<&CancelToken>,
    ) -> Result<Vec<WorkspaceRewindRestoredFile>, RuntimeError>;
    /// `copySessionMessagesForFork(options)`.
    fn copy_session_messages_for_fork(
        &self,
        options: CopySessionMessagesForForkOptions,
    ) -> Result<CopiedSessionMessages, RuntimeError>;
    /// `autoCompactIfNeeded(turnTraceContext, events, abortSignal, context)`.
    fn auto_compact_if_needed(
        &self,
        turn_trace_context: &TraceContext,
        events: &mut Vec<SessionEvent>,
        abort_signal: Option<&CancelToken>,
        context: &mut AutoCompactLoopContext,
    ) -> Result<AutoCompactOutcome, RuntimeError>;
    /// `microcompactIfNeeded(turnTraceContext, events, abortSignal, context)`.
    fn microcompact_if_needed(
        &self,
        turn_trace_context: &TraceContext,
        events: &mut Vec<SessionEvent>,
        abort_signal: Option<&CancelToken>,
        context: MicrocompactContext<'_>,
    ) -> Result<(), RuntimeError>;
    /// `reactiveCompactAfterContextExceeded(originalError, turnTraceContext, events,
    /// abortSignal, context)`.
    fn reactive_compact_after_context_exceeded(
        &self,
        original_error: &RuntimeError,
        turn_trace_context: &TraceContext,
        events: &mut Vec<SessionEvent>,
        abort_signal: Option<&CancelToken>,
        context: &mut ReactiveCompactLoopContext,
    ) -> Result<CompactAttemptOutcome, RuntimeError>;
    /// `compactActiveConversation(customInstructions, turnTraceContext, events, options?)`.
    fn compact_active_conversation(
        &self,
        custom_instructions: Option<&str>,
        turn_trace_context: &TraceContext,
        events: &mut Vec<SessionEvent>,
        options: Option<CompactActiveConversationOptions>,
    ) -> Result<CompactActiveConversationResult, RuntimeError>;
    /// `scheduleTools(toolCalls)`.
    fn schedule_tools(&self, tool_calls: &[ToolCall]) -> Result<ToolSchedule, RuntimeError>;
    /// `executeTools(toolCalls, schedule, options?)`.
    fn execute_tools(
        &self,
        tool_calls: &[ToolCall],
        schedule: &ToolSchedule,
        options: Option<ExecuteToolsOptions>,
    ) -> Result<ExecuteToolsResult, RuntimeError>;
    /// `emitToolScheduledEvents(toolCalls, schedule, assistantMessageId, traceContext)`.
    fn emit_tool_scheduled_events(
        &self,
        tool_calls: &[ToolCall],
        schedule: &ToolSchedule,
        assistant_message_id: &MessageId,
        trace_context: &TraceContext,
    ) -> Result<Vec<SessionEvent>, RuntimeError>;
    /// `emitFileMutationCheckpoint(options)`.
    fn emit_file_mutation_checkpoint(
        &self,
        options: EmitFileMutationCheckpointOptions<'_>,
    ) -> Result<(), RuntimeError>;
    /// `emitPermissionRequest(toolCallId, toolName, riskLevel)`.
    fn emit_permission_request(
        &self,
        tool_call_id: &ToolCallId,
        tool_name: &str,
        risk_level: &str,
    ) -> Result<(), RuntimeError>;
    /// `resolvePermission(toolCallId, decision)`.
    fn resolve_permission(
        &self,
        tool_call_id: &ToolCallId,
        decision: PermissionDecisionResult,
    ) -> Result<(), RuntimeError>;
    /// `getPendingPermissionRequests()`.
    fn get_pending_permission_requests(&self) -> Vec<PermissionBrokerRequest>;
    /// `getProjection()`.
    fn get_projection(&self) -> Result<SessionProjection, RuntimeError>;
    /// `readBackgroundBashOutput(workId, sessionId?)`.
    fn read_background_bash_output(
        &self,
        work_id: &str,
        session_id: Option<&SessionId>,
    ) -> Result<BackgroundBashOutputResult, RuntimeError>;
    /// `cancelBackgroundTask(taskId, options?)`.
    fn cancel_background_task(
        &self,
        task_id: &str,
        options: Option<CancelBackgroundTaskOptions>,
    ) -> Result<BackgroundTaskCancelResult, RuntimeError>;
    /// `stopBackgroundTask(taskId, options)`.
    fn stop_background_task(
        &self,
        task_id: &str,
        options: super::methods::background::RuntimeBackgroundStopOptions,
    ) -> Result<super::methods::background::RuntimeBackgroundStopResult, RuntimeError>;
    /// `cancelRunningRuntimeBackgroundTasks(input)`.
    fn cancel_running_runtime_background_tasks(
        &self,
        input: CancelRunningRuntimeBackgroundTasksInput,
    ) -> Result<(), RuntimeError>;
    /// `hasRunningBackgroundTasks()`.
    fn has_running_background_tasks(&self) -> bool;
    /// `getSessionId()`.
    fn get_session_id(&self) -> SessionId;
    /// `listWorkspaceCheckpoints(options?)`.
    fn list_workspace_checkpoints(
        &self,
        options: Option<ListWorkspaceCheckpointsOptions>,
    ) -> Result<Vec<WorkspaceCheckpointSummary>, RuntimeError>;
    /// `forkWorkspaceFromCheckpoint(options?)`.
    fn fork_workspace_from_checkpoint(
        &self,
        options: Option<ForkWorkspaceFromCheckpointOptions>,
    ) -> Result<WorkspaceForkResult, RuntimeError>;
    /// `forkStableConversationAtMessage(options)`.
    fn fork_stable_conversation_at_message(
        &self,
        options: StableConversationForkOptions,
    ) -> Result<WorkspaceForkResult, RuntimeError>;
    /// `createSelectionSideConversation(options)`.
    fn create_selection_side_conversation(
        &self,
        options: SelectionSideChatCreateOptions,
    ) -> Result<WorkspaceForkResult, RuntimeError>;
    /// `forkConversationBeforeMessage(options)`.
    fn fork_conversation_before_message(
        &self,
        options: ConversationBeforeInputForkOptions,
    ) -> Result<WorkspaceForkResult, RuntimeError>;
    /// `previewWorkspaceFileRewind(options?)`.
    fn preview_workspace_file_rewind(
        &self,
        options: Option<PreviewWorkspaceFileRewindOptions>,
    ) -> Result<WorkspaceFileRewindPreview, RuntimeError>;
    /// `applyWorkspaceFileRewind(options?)`.
    fn apply_workspace_file_rewind(
        &self,
        options: Option<ApplyWorkspaceFileRewindOptions>,
    ) -> Result<WorkspaceFileRewindApplyResult, RuntimeError>;
    /// `loadCheckpointMessagePreviews()`, in insertion order.
    fn load_checkpoint_message_previews(&self) -> Result<Vec<(MessageId, String)>, RuntimeError>;
    /// `createModelStatusSink(traceContext, events, options?)`. `events` is shared: the sink
    /// pushes into the caller's array on every later `publish` (R-T10-3).
    fn create_model_status_sink(
        &self,
        trace_context: &TraceContext,
        events: &Arc<std::sync::Mutex<Vec<SessionEvent>>>,
        options: Option<CreateModelStatusSinkOptions>,
    ) -> Arc<dyn ModelStatusSink>;
    /// `logModelNetworkStatus(statusEvent, traceContext)`.
    fn log_model_network_status(
        &self,
        status_event: &ModelNetworkStatusEvent,
        trace_context: &TraceContext,
    );
    /// `buildBackgroundTaskPayload(taskId, existing, snapshot, overrides)`. The interface
    /// writes `overrides?`, but the function (methods/background.ts) declares it required and
    /// reads `overrides.status` unguarded (a call without it throws a `TypeError`); every call
    /// of the original passes it. The function's declaration decides: required here.
    fn build_background_task_payload(
        &self,
        task_id: &str,
        existing: Option<&BackgroundTaskInfo>,
        snapshot: Option<&BackgroundExecutionSnapshot>,
        overrides: BackgroundTaskPayloadOverrides,
    ) -> BackgroundTaskInfo;
    /// `createEvent(type, payload, traceContext)`.
    fn create_event(
        &self,
        type_: SessionEventType,
        payload: Value,
        trace_context: &TraceContext,
    ) -> SessionEvent;
    /// `appendEvent(event, traceContext)`.
    fn append_event(
        &self,
        event: SessionEvent,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError>;
    /// `notifyEventSinks(event, traceContext)`.
    fn notify_event_sinks(
        &self,
        event: &SessionEvent,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError>;
    /// `ensureSessionPersisted(input, traceContext)`.
    fn ensure_session_persisted(
        &self,
        input: &str,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError>;
    /// `buildCompactTimelinePayload(timeline, update)`.
    fn build_compact_timeline_payload(
        &self,
        timeline: &CompactTimelineContext,
        update: CompactTimelineUpdate,
    ) -> CompactTimelinePayload;
    /// `persistCompactTimeline(payload, traceContext)`.
    fn persist_compact_timeline(
        &self,
        payload: &CompactTimelinePayload,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError>;
    /// `finishCompactTimelineFailure(options)`.
    fn finish_compact_timeline_failure(
        &self,
        options: FinishCompactTimelineFailureOptions<'_>,
    ) -> Result<(), RuntimeError>;
    /// `recoverInterruptedCompactTimelines(messages, traceContext)`. `&mut`: the original
    /// assigns the recovered state into the caller's parts (compact_persistence.rs).
    fn recover_interrupted_compact_timelines(
        &self,
        messages: &mut [MessageWithParts],
        trace_context: &TraceContext,
    ) -> Result<usize, RuntimeError>;
    /// `persistCompactSummary(messageID, content, summary, compactBoundary, traceContext,
    /// options?)`.
    fn persist_compact_summary(
        &self,
        message_id: &MessageId,
        content: &str,
        summary: &str,
        compact_boundary: &CompactBoundaryPayload,
        trace_context: &TraceContext,
        options: Option<PersistCompactSummaryOptions>,
    ) -> Result<(), RuntimeError>;
    /// `persistUserPrompt(messageID, input, attachments, traceContext, options?)`.
    fn persist_user_prompt(
        &self,
        message_id: &MessageId,
        input: &str,
        attachments: Option<&[ResolvedTurnAttachment]>,
        trace_context: &TraceContext,
        options: Option<PersistUserPromptOptions>,
    ) -> Result<(), RuntimeError>;
    /// `recordPendingModelChange(input)`.
    fn record_pending_model_change(&self, input: PendingModelChangeInput);
    /// `persistPendingModelChangeTimeline(traceContext)`.
    fn persist_pending_model_change_timeline(
        &self,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError>;
    /// `persistSyntheticUserNotice(messageID, text, traceContext)`.
    fn persist_synthetic_user_notice(
        &self,
        message_id: &MessageId,
        text: &str,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError>;
    /// `persistSyntheticUserNoticeForSession(options)`.
    fn persist_synthetic_user_notice_for_session(
        &self,
        options: PersistSyntheticUserNoticeForSessionOptions,
    ) -> Result<(), RuntimeError>;
    /// `persistAssistantTimelinePartForSession(options)`.
    fn persist_assistant_timeline_part_for_session(
        &self,
        options: PersistAssistantTimelinePartOptions,
    ) -> Result<PersistedTimelinePart, RuntimeError>;
    /// `persistAssistantMessage(messageID, parentID, created, update, traceContext, model?)`.
    fn persist_assistant_message(
        &self,
        message_id: &MessageId,
        parent_id: &MessageId,
        created: i64,
        update: Option<AssistantMessageUpdate>,
        trace_context: &TraceContext,
        model: Option<&Arc<dyn Model>>,
    ) -> Result<(), RuntimeError>;
    /// `persistMessage(input, traceContext, copyFrom?)`.
    fn persist_message(
        &self,
        input: &MessageInfo,
        trace_context: &TraceContext,
        copy_from: Option<&CopyFrom>,
    ) -> Result<(), RuntimeError>;
    /// `persistPart(input, traceContext, copyFrom?)`.
    fn persist_part(
        &self,
        input: &MessagePart,
        trace_context: &TraceContext,
        copy_from: Option<&CopyFrom>,
    ) -> Result<(), RuntimeError>;
    /// `rebuildProjection()`.
    fn rebuild_projection(&self) -> Result<SessionProjection, RuntimeError>;
}
