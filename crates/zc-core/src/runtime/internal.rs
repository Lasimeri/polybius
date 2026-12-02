//! Port of `apps/zcode-cli/packages/core/src/runtime/internal.ts` (175 lines): the runtime's
//! state, every field of `AgentRuntimeInternal` in the original's order.
//!
//! WAITS ON: `ToolRegistry` (tool/registry.rs, lane t3), `ToolExecutor` (tool/executor/types.rs,
//! lane t5, which waits on lane t3 / t7 items), `MessageHistory` (agent/message_history.rs, lane
//! t5, which waits on lane t3), `WorkspaceHookRuntimeAdmissionPort`
//! (hooks/workspace_hook_runtime_admission.rs, lane t7), `MemoryRecallState`
//! (memory/recall/index.rs, lane t3), `WorkflowBlockedReminderClock`
//! (runtime_task/workflow_blocked_reminder.rs, lane t3), `ProjectMemoryRecallPrefetch`,
//! `ProjectMemoryExtractionScheduler`, `ProjectMemoryUpdate` (runtime/helpers/project_memory_*,
//! lane t6), `DynamicWorkflowActivationSource` (runtime/methods/dynamic_workflow_activation.rs,
//! lane t5 part 2). Written, not compiled.
//!
//! Mapping (lanes/t5/STATUS.md section 2): this struct is the state only; the original's
//! `extends AgentRuntimeCoreMethods, AgentRuntimeTurnMethods, AgentRuntimeHookMethods` is the
//! three traits of internal_*_methods.rs, implemented by `AgentRuntime` (agent_runtime.rs),
//! which holds this struct inside its one lock. Ports are `Arc<dyn Port>`; the `Set` of event
//! sinks and the `Map` of input reservations are insertion-ordered `Vec`s (identity of a sink is
//! `Arc::ptr_eq`); `now: () => Date` returns epoch milliseconds; `mcpStartupPromise` is a shared
//! `Deferred`. Not ported (PORTING.md section 7, telemetry): `agentTelemetry`
//! (`RuntimeTelemetryFacade`).

#[cfg(any())]
mod unverified {
    use std::sync::Arc;

    use zc_contracts::events::event_reducer::EventReducer;
    use zc_contracts::interfaces::browser_control_port::BrowserControlPort;
    use zc_contracts::interfaces::context_source_port::{ContextSourcePort, ContextSourceSnapshot};
    use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunPort;
    use zc_contracts::interfaces::execution_port::ExecutionPort;
    use zc_contracts::interfaces::file_system_port::FileSystemPort;
    use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
    use zc_contracts::interfaces::mcp_port::{McpConnectionSnapshot, McpPort};
    use zc_contracts::interfaces::model_catalog_port::ModelCatalogPort;
    use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
    use zc_contracts::interfaces::permission_port::PermissionBrokerPort;
    use zc_contracts::interfaces::session_mailbox_port::SessionMailboxPort;
    use zc_contracts::interfaces::session_port::{SessionEventSink, SessionEventStorePort};
    use zc_contracts::interfaces::session_store_port::SessionStorePort;
    use zc_contracts::interfaces::shared::{MessageId, SessionId, TurnId};
    use zc_contracts::interfaces::skill_port::SkillPort;
    use zc_contracts::interfaces::subagent_port::SubagentPort;
    use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
    use zc_contracts::logging::logger::Logger;
    use zc_contracts::model::index::{ModelRequestAdmission, ModelToolContract};
    use zc_contracts::skills::index::SkillLoadOutcome;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::{CancelToken, Deferred};
    use zc_shared::model_selection::ModelSelection;

    use super::command_queue::RuntimeCommandQueue;
    use super::helpers::project_memory_dream::ProjectMemoryUpdate;
    use super::helpers::project_memory_extraction::ProjectMemoryExtractionScheduler;
    use super::helpers::project_memory_recall::ProjectMemoryRecallPrefetch;
    use super::methods::dynamic_workflow_activation::DynamicWorkflowActivationSource;
    use super::types::{
        ActiveForegroundExecutionState, ActiveTurnStartReservation, ActiveTurnSteeringState,
        AgentRuntimeConfig, BackgroundTaskNotificationSealReason, ForegroundPromotionLeaseState,
        MainTurnCacheHitAggregate, PendingModelChangeTimeline, ProviderRuntimeHeadersPort,
        RuntimeError, RuntimeModelFactory, RuntimeTurnFileChangeMap,
    };
    use crate::agent::message_history::MessageHistory;
    use crate::context::builder::ContextBuilder;
    use crate::context::types::ContextBuildResult;
    use crate::hooks::types::HookRunner;
    use crate::hooks::workspace_hook_runtime_admission::WorkspaceHookRuntimeAdmissionPort;
    use crate::memory::recall::index::MemoryRecallState;
    use crate::permission::service::PermissionService;
    use crate::runtime_task::registry::RuntimeTaskRegistry;
    use crate::runtime_task::workflow_blocked_reminder::WorkflowBlockedReminderClock;
    use crate::subagent::definitions::GetAgentDefinitions;
    use crate::tool::executor::types::ToolExecutor;
    use crate::tool::registry::ToolRegistry;
    use crate::tool::scheduler::ToolScheduler;
    use crate::tool::types::ReadFileStateMap;

    /// The input of `prepareAgentDefinitions`.
    #[derive(Clone)]
    pub struct PrepareAgentDefinitionsInput {
        /// Cancels the preparation.
        pub signal: CancelToken,
        /// The trace.
        pub trace_context: TraceContext,
    }

    /// The type of `prepareAgentDefinitions`.
    pub type PrepareAgentDefinitions =
        Arc<dyn Fn(PrepareAgentDefinitionsInput) -> Result<(), RuntimeError> + Send + Sync>;

    /// `AgentRuntimeInternal`: the runtime's state.
    pub struct AgentRuntimeInternal {
        /// `sessionId`.
        pub session_id: SessionId,
        /// `turnNumber`.
        pub turn_number: i64,
        /// `config`.
        pub config: AgentRuntimeConfig,
        /// `permissionService`.
        pub permission_service: Arc<PermissionService>,
        /// `permissionBroker`.
        pub permission_broker: Arc<dyn PermissionBrokerPort>,
        /// `toolScheduler`.
        pub tool_scheduler: Arc<ToolScheduler>,
        /// `eventReducer`.
        pub event_reducer: EventReducer,
        /// `eventStore`.
        pub event_store: Arc<dyn SessionEventStorePort>,
        /// `rootTraceContext`.
        pub root_trace_context: TraceContext,
        /// `appVersion`.
        pub app_version: String,
        /// `logger`.
        pub logger: Option<Arc<dyn Logger>>,
        /// `eventSinks` (a `Set`, in insertion order).
        pub event_sinks: Vec<Arc<dyn SessionEventSink>>,
        /// `now` (epoch milliseconds).
        pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
        /// `isRemoteWorkspace`.
        pub is_remote_workspace: Arc<dyn Fn() -> bool + Send + Sync>,
        /// `registry`.
        pub registry: Arc<ToolRegistry>,
        /// `executor`.
        pub executor: Arc<dyn ToolExecutor>,
        /// `hookRunner`.
        pub hook_runner: Option<Arc<dyn HookRunner>>,
        /// `workspaceHookAdmission`.
        pub workspace_hook_admission: Option<Arc<dyn WorkspaceHookRuntimeAdmissionPort>>,
        /// `modelFactory`.
        pub model_factory: RuntimeModelFactory,
        /// `modelIoDir`.
        pub model_io_dir: Option<String>,
        /// `providerRuntimeHeadersPort`.
        pub provider_runtime_headers_port: Option<Arc<dyn ProviderRuntimeHeadersPort>>,
        /// `browserControlPort`.
        pub browser_control_port: Option<Arc<dyn BrowserControlPort>>,
        /// `modelRequestAdmission`.
        pub model_request_admission: Option<Arc<dyn ModelRequestAdmission>>,
        /// `sessionModelSelection`.
        pub session_model_selection: Option<ModelSelection>,
        /// `messageHistory`.
        pub message_history: Box<dyn MessageHistory>,
        /// `readFileState`.
        pub read_file_state: ReadFileStateMap,
        /// `cachedTools` (`null` is `None`).
        pub cached_tools: Option<Vec<ModelToolContract>>,
        /// Whether the workflow tool surface is registered (launch.md, "On demand:
        /// activation"); a session that is not on-demand is born with `true`.
        pub dynamic_workflow_tools_activated: bool,
        /// `dynamicWorkflowActivationSource`.
        pub dynamic_workflow_activation_source: Option<DynamicWorkflowActivationSource>,
        /// `contextBuilder` (`null` is `None`).
        pub context_builder: Option<ContextBuilder>,
        /// `contextInitialized`.
        pub context_initialized: bool,
        /// `contextSourceSnapshot`.
        pub context_source_snapshot: Option<ContextSourceSnapshot>,
        /// `latestContextBuildResult`.
        pub latest_context_build_result: Option<ContextBuildResult>,
        /// `memoryRoot`.
        pub memory_root: Option<String>,
        /// `memoryIndexContent`.
        pub memory_index_content: Option<String>,
        /// `memoryRecallState`.
        pub memory_recall_state: MemoryRecallState,
        /// `memoryRecallPrefetch`.
        pub memory_recall_prefetch: Option<ProjectMemoryRecallPrefetch>,
        /// `memoryExtractionScheduler`.
        pub memory_extraction_scheduler: Option<ProjectMemoryExtractionScheduler>,
        /// `memoryDreamLastScanAtMs`.
        pub memory_dream_last_scan_at_ms: i64,
        /// `pendingMemoryUpdate`.
        pub pending_memory_update: Option<ProjectMemoryUpdate>,
        /// `contextSourcePort`.
        pub context_source_port: Option<Arc<dyn ContextSourcePort>>,
        /// `skillPort`.
        pub skill_port: Option<Arc<dyn SkillPort>>,
        /// `mcpPort`.
        pub mcp_port: Option<Arc<dyn McpPort>>,
        /// `mcpStartupPromise`.
        pub mcp_startup_promise: Option<Deferred<Result<McpConnectionSnapshot, RuntimeError>>>,
        /// `residencyBlockingWorkCount`.
        pub residency_blocking_work_count: i64,
        /// `mcpInitialized`.
        pub mcp_initialized: bool,
        /// `mcpToolsRegistered`.
        pub mcp_tools_registered: bool,
        /// The MCP tool names registered at initialization or at the last refresh.
        pub registered_mcp_tool_names: Option<Vec<String>>,
        /// The signature of that set.
        pub mcp_tools_signature: Option<String>,
        /// `mcpToolListRevision`.
        pub mcp_tool_list_revision: Option<i64>,
        /// `subagentPort`.
        pub subagent_port: Option<Arc<dyn SubagentPort>>,
        /// `getAgentDefinitions`.
        pub get_agent_definitions: GetAgentDefinitions,
        /// `prepareAgentDefinitions`.
        pub prepare_agent_definitions: PrepareAgentDefinitions,
        /// `dynamicWorkflowRunPort`.
        pub dynamic_workflow_run_port: Option<Arc<dyn DynamicWorkflowRunPort>>,
        /// `modelCatalogPort`.
        pub model_catalog_port: Option<Arc<dyn ModelCatalogPort>>,
        /// `runtimeTaskRegistry`.
        pub runtime_task_registry: Arc<dyn RuntimeTaskRegistry>,
        /// The reminder clock for "a run still owes a decision while the main agent idles"
        /// (methods/dynamic-workflow-blocked-reminder.ts). Always present on a real runtime;
        /// optional only so that hand-written partial runtime stubs need not carry it.
        pub workflow_blocked_reminder: Option<Arc<WorkflowBlockedReminderClock>>,
        /// `branchGeneration`.
        pub branch_generation: i64,
        /// `artifactStore`.
        pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
        /// `executionPort`.
        pub execution_port: Option<Arc<dyn ExecutionPort>>,
        /// `fileSystemPort`.
        pub file_system_port: Option<Arc<dyn FileSystemPort>>,
        /// `imageProcessorPort`.
        pub image_processor_port: Option<Arc<dyn ImageProcessorPort>>,
        /// `pdfDocumentPort`.
        pub pdf_document_port: Option<Arc<dyn PdfDocumentPort>>,
        /// `skillLoadOutcome`.
        pub skill_load_outcome: Option<SkillLoadOutcome>,
        /// `workingDirectory`.
        pub working_directory: String,
        /// `workspaceRoot`.
        pub workspace_root: String,
        /// `sessionStore`.
        pub session_store: Option<Arc<dyn SessionStorePort>>,
        /// `sessionMailboxPort`.
        pub session_mailbox_port: Option<Arc<dyn SessionMailboxPort>>,
        /// `sessionPersisted`.
        pub session_persisted: bool,
        /// `needsPlanModeExitReminder`.
        pub needs_plan_mode_exit_reminder: bool,
        /// `latestConversationMessageId`.
        pub latest_conversation_message_id: Option<MessageId>,
        /// `latestAssistantMessageId`.
        pub latest_assistant_message_id: Option<MessageId>,
        /// `latestAssistantTurnId`.
        pub latest_assistant_turn_id: Option<TurnId>,
        /// `mainTurnCacheHitAggregate`.
        pub main_turn_cache_hit_aggregate: MainTurnCacheHitAggregate,
        /// `currentTurnFileChanges`.
        pub current_turn_file_changes: RuntimeTurnFileChangeMap,
        /// `lastAssistantCompletedAtMs`.
        pub last_assistant_completed_at_ms: Option<i64>,
        /// `lastEmittedLocalDate`.
        pub last_emitted_local_date: Option<String>,
        /// `autoCompactConsecutiveFailures`.
        pub auto_compact_consecutive_failures: i64,
        /// `runtimeCommandQueue`.
        pub runtime_command_queue: RuntimeCommandQueue,
        /// `runtimeCommandDrainActive`.
        pub runtime_command_drain_active: bool,
        /// `activeForegroundExecution`.
        pub active_foreground_execution: Option<ActiveForegroundExecutionState>,
        /// `foregroundPromotionLease`.
        pub foreground_promotion_lease: Option<ForegroundPromotionLeaseState>,
        /// `activeTurn`.
        pub active_turn: Option<ActiveTurnSteeringState>,
        /// `activeTurnStartReservation`.
        pub active_turn_start_reservation: Option<ActiveTurnStartReservation>,
        /// `pendingInputSequence`.
        pub pending_input_sequence: i64,
        /// `pendingInputReservations` (a `Map`, in insertion order).
        pub pending_input_reservations: Vec<(String, String)>,
        /// `permissionFullAccessPending`.
        pub permission_full_access_pending: Option<bool>,
        /// `pendingInputDrains`.
        pub pending_input_drains: Option<i64>,
        /// `lastPermissionGrantId`.
        pub last_permission_grant_id: Option<String>,
        /// `queueAutoDrain`.
        pub queue_auto_drain: bool,
        /// `queueExternalDrainActive`.
        pub queue_external_drain_active: bool,
        /// `shuttingDown`.
        pub shutting_down: bool,
        /// `backgroundTaskNotificationsSealed`.
        pub background_task_notifications_sealed: bool,
        /// `backgroundTaskNotificationSealReason`.
        pub background_task_notification_seal_reason: Option<BackgroundTaskNotificationSealReason>,
        /// `pendingModelChangeTimeline`.
        pub pending_model_change_timeline: Option<PendingModelChangeTimeline>,
        /// `sessionStartHookRan`.
        pub session_start_hook_ran: bool,
        /// `sessionTitleGenerationAttempted`.
        pub session_title_generation_attempted: bool,
    }
}
