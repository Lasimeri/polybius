//! Port of `apps/zcode-cli/packages/core/src/tool/executor/types.ts` (254 lines): the options,
//! dependencies and interface of the tool executor.
//!
//! Mapping (PORTING.md sections 4 and 5): every port is an `Arc<dyn Port>`; the permission
//! service, the registry and the hook runner are shared as `Arc`; the read-file state is the
//! `Arc<Mutex<ReadFileStateMap>>` the tool contexts hold; `emitEvent` is
//! [`ToolExecutorEmitEvent`] (a rejected promise is `Err(RuntimeError)`); the function-typed
//! fields are shared closures; `signal?: AbortSignal` is `Option<CancelToken>`; the two
//! literal unions `"desktop-continuous" | "web-remote-replayable"` are the runtime's
//! [`RuntimeClientMode`]. `ToolBatchExecuteOptions extends ToolExecuteOptions` holds its base
//! and dereferences to it. The optional interface method `authorizeAppTool?` is a trait method
//! whose default answers `None` (the method is absent). The async generator of
//! `executeSchedule` is a [`ToolScheduleRun`]: `next` yields the events, `finish` returns the
//! generator's value.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};
use zc_contracts::events::session_events::{BackgroundResultOriginMeta, SessionEvent};
use zc_contracts::interfaces::automation_port::AutomationPort;
use zc_contracts::interfaces::browser_control_port::BrowserControlPort;
use zc_contracts::interfaces::coordinator_response_port::CoordinatorResponsePort;
use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunPort;
use zc_contracts::interfaces::dynamic_workflow_snippet_port::DynamicWorkflowSnippetPort;
use zc_contracts::interfaces::execution_port::{
    EmbeddedSearchBackend, ExecutionPort, ExecutionShellSelection,
};
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::model_catalog_port::ModelCatalogPort;
use zc_contracts::interfaces::off_peak_port::OffPeakPort;
use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
use zc_contracts::interfaces::permission_port::PermissionBrokerPort;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::interfaces::session_store_port::SessionStorePort;
use zc_contracts::interfaces::shared::{SessionId, TurnId};
use zc_contracts::interfaces::subagent_port::{SubagentModelOverride, SubagentPort};
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::interfaces::topic_resource_port::TopicResourcePort;
use zc_contracts::interfaces::workflow_escalate_port::WorkflowEscalatePort;
use zc_contracts::interfaces::workflow_port::WorkflowPort;
use zc_contracts::interfaces::workflow_submit_port::WorkflowSubmitPort;
use zc_contracts::logging::logger::Logger;
use zc_contracts::model::model::Model;
use zc_contracts::skills::index::SkillPort;
use zc_contracts::telemetry::agent_execution::{
    AgentExecutionTelemetryPort, AgentTelemetryActorKind,
};
use zc_contracts::tools::plan_mode::SessionModePort;
use zc_contracts::tools::tool_search::ToolSearchExecutionContext;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

use crate::hooks::types::HookRunner;
use crate::permission::service::PermissionService;
use crate::runtime::types::{RuntimeClientMode, RuntimeError};
use crate::runtime_task::registry::RuntimeTaskRegistry;
use crate::tool::registry::ToolRegistry;
use crate::tool::scheduler::ToolSchedule;
use crate::tool::types::{
    BackgroundTaskControlPort, ExecutableToolCall, ReadFileStateMap, ToolBatchEvent, ToolEntry,
    ToolExecutionResult, ToolRuntimeScope,
};

/// `BackgroundTaskNotificationCommand`.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundTaskNotificationCommand {
    /// The origin of the background result.
    pub origin_meta: Option<BackgroundResultOriginMeta>,
    /// The task.
    pub task_id: Option<String>,
    /// The notification text.
    pub text: String,
    /// The tool that started the task.
    pub tool_name: Option<String>,
    /// The trace of the notification.
    pub trace_context: TraceContext,
}

/// `EnqueueBackgroundTaskNotification`: `(notification) => undefined`.
pub type EnqueueBackgroundTaskNotification =
    Arc<dyn Fn(BackgroundTaskNotificationCommand) + Send + Sync>;

/// `BackgroundTaskNotificationPolicyInput`.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundTaskNotificationPolicyInput {
    /// The scope of the runtime that runs the tool.
    pub runtime_scope: ToolRuntimeScope,
    /// The task's status.
    pub status: String,
    /// The task.
    pub task_id: String,
    /// The tool that started the task.
    pub tool_name: String,
    /// The trace of the task.
    pub trace_context: TraceContext,
}

/// `ShouldEnqueueBackgroundTaskNotification`.
pub type ShouldEnqueueBackgroundTaskNotification =
    Arc<dyn Fn(&BackgroundTaskNotificationPolicyInput) -> bool + Send + Sync>;

/// `emitEvent: (event: SessionEvent) => Promise<void>`.
pub type ToolExecutorEmitEvent =
    Arc<dyn Fn(SessionEvent) -> Result<(), RuntimeError> + Send + Sync>;

/// `hasLoadedSkill: (skillName: string) => boolean`.
pub type HasLoadedSkill = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// `getBashShellSelection: () => ExecutionShellSelection | undefined`.
pub type GetBashShellSelection = Arc<dyn Fn() -> Option<ExecutionShellSelection> + Send + Sync>;

/// `() => string`.
pub type GetString = Arc<dyn Fn() -> String + Send + Sync>;

/// `setWorkingDirectory: (cwd: string) => Promise<void> | void`.
pub type SetWorkingDirectory = Arc<dyn Fn(&str) -> Result<(), RuntimeError> + Send + Sync>;

/// `getMemoryRoot: () => string | undefined`.
pub type GetMemoryRoot = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// `getMode: () => CollaborationMode`.
pub type GetMode = Arc<dyn Fn() -> CollaborationMode + Send + Sync>;

/// `ToolExecutorOptions`.
#[derive(Clone)]
pub struct ToolExecutorOptions {
    /// The agent telemetry (types only; telemetry has no behaviour in this port).
    pub agent_telemetry: Option<Arc<dyn AgentExecutionTelemetryPort>>,
    /// The kind of actor the telemetry names.
    pub agent_telemetry_actor_kind: Option<AgentTelemetryActorKind>,
    /// The tool registry.
    pub registry: Arc<dyn ToolRegistry>,
    /// The permission service.
    pub permission_service: Arc<PermissionService>,
    /// The permission broker.
    pub permission_broker: Option<Arc<dyn PermissionBrokerPort>>,
    /// Emits a session event.
    pub emit_event: ToolExecutorEmitEvent,
    /// Enqueues a background task notification.
    pub enqueue_background_task_notification: Option<EnqueueBackgroundTaskNotification>,
    /// Decides whether a background task notification is enqueued.
    pub should_enqueue_background_task_notification:
        Option<ShouldEnqueueBackgroundTaskNotification>,
    /// The session.
    pub session_id: SessionId,
    /// The turn.
    pub turn_id: Option<TurnId>,
    /// The default tool timeout.
    pub default_timeout_ms: Option<i64>,
    /// The permission timeout.
    pub permission_timeout_ms: Option<i64>,
    /// The logger.
    pub logger: Option<Arc<dyn Logger>>,
    /// Controls background tasks.
    pub background_task_control_port: Option<Arc<dyn BackgroundTaskControlPort>>,
    /// Runs commands.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// R-T18-15: the Bash background lifecycle of the execution port, when it has one (the
    /// original tests `executionPort` itself; see `AgentRuntimeConfig::bash_background_lifecycle`).
    pub bash_background_lifecycle: Option<
        Arc<dyn crate::tool::handlers::bash_background_lifecycle::BashBackgroundLifecycleExecutionPort>,
    >,
    /// Controls the browser.
    pub browser_control_port: Option<Arc<dyn BrowserControlPort>>,
    /// The browser documentation directory.
    pub browser_documentation_root: Option<String>,
    /// The file system.
    pub file_system_port: Option<Arc<dyn FileSystemPort>>,
    /// The HTTP client.
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    /// The image processor.
    pub image_processor_port: Option<Arc<dyn ImageProcessorPort>>,
    /// The PDF reader.
    pub pdf_document_port: Option<Arc<dyn PdfDocumentPort>>,
    /// The model of the turn.
    pub model: Option<Arc<dyn Model>>,
    /// The embedded search backend.
    pub embedded_search_backend: Option<EmbeddedSearchBackend>,
    /// Whether the native search enhancements are on.
    pub native_search_enhancements_enabled: Option<bool>,
    /// The host's embedded-search switch (R-T18-7, `AgentRuntimeConfig::
    /// embedded_search_branch_enabled`); `None` keeps the original's constant. The original's
    /// executor has no such field: it carries `nativeSearchEnhancementsEnabled` this way, on
    /// both options and deps, and so does this value.
    pub embedded_search_branch_enabled: Option<bool>,
    /// The skills.
    pub skill_port: Option<Arc<dyn SkillPort>>,
    /// The subagents.
    pub subagent_port: Option<Arc<dyn SubagentPort>>,
    /// The coordinator's response port.
    pub coordinator_response_port: Option<Arc<dyn CoordinatorResponsePort>>,
    /// The workflow submit port.
    pub workflow_submit_port: Option<Arc<dyn WorkflowSubmitPort>>,
    /// The actor's escalation port; when present, escalate is registered for the session.
    pub workflow_escalate_port: Option<Arc<dyn WorkflowEscalatePort>>,
    /// The artifact store.
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    /// The automation port.
    pub automation_port: Option<Arc<dyn AutomationPort>>,
    /// The off-peak port.
    pub off_peak_port: Option<Arc<dyn OffPeakPort>>,
    /// The topic resources.
    pub topic_resource_port: Option<Arc<dyn TopicResourcePort>>,
    /// The session store.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
    /// The session mode port.
    pub session_mode_port: Option<Arc<dyn SessionModePort>>,
    /// The workflow port.
    pub workflow_port: Option<Arc<dyn WorkflowPort>>,
    /// The workflow run port; the background lifecycle provider of CreateWorkflow when tools
    /// are looked up by name.
    pub dynamic_workflow_run_port: Option<Arc<dyn DynamicWorkflowRunPort>>,
    /// The workflow snippet port.
    pub dynamic_workflow_snippet_port: Option<Arc<dyn DynamicWorkflowSnippetPort>>,
    /// The model catalog; absent, ListModels reports the capability missing and CreateWorkflow
    /// rejects `subagent_model`.
    pub model_catalog_port: Option<Arc<dyn ModelCatalogPort>>,
    /// The runtime task registry.
    pub runtime_task_registry: Option<Arc<dyn RuntimeTaskRegistry>>,
    /// The read-file state.
    pub read_file_state: Option<Arc<Mutex<ReadFileStateMap>>>,
    /// The probe of the skill gate (`ToolInputResolutionContext.hasLoadedSkill`); the runtime
    /// answers from the provider-visible history.
    pub has_loaded_skill: Option<HasLoadedSkill>,
    /// The limit of a subagent's background bash.
    pub subagent_background_bash_max_ms: Option<i64>,
    /// The bash shell.
    pub bash_shell_selection: Option<ExecutionShellSelection>,
    /// Reads the bash shell.
    pub get_bash_shell_selection: Option<GetBashShellSelection>,
    /// The working directory.
    pub working_directory: Option<String>,
    /// The workspace root.
    pub workspace_root: Option<String>,
    /// The workspace identity.
    pub workspace_identity: Option<String>,
    /// The remote session.
    pub remote_session_id: Option<String>,
    /// The client mode.
    pub client_mode: Option<RuntimeClientMode>,
    /// The delivery kind.
    pub delivery_kind: Option<RuntimeClientMode>,
    /// The scope of the runtime.
    pub runtime_scope: Option<ToolRuntimeScope>,
    /// Reads the working directory.
    pub get_working_directory: Option<GetString>,
    /// Sets the working directory.
    pub set_working_directory: Option<SetWorkingDirectory>,
    /// Reads the workspace root.
    pub get_workspace_root: Option<GetString>,
    /// Reads the memory root.
    pub get_memory_root: Option<GetMemoryRoot>,
    /// The trace.
    pub trace_context: Option<TraceContext>,
    /// The collaboration mode.
    pub mode: Option<CollaborationMode>,
    /// Reads the collaboration mode.
    pub get_mode: Option<GetMode>,
    /// The maximum concurrency.
    pub max_concurrency: Option<usize>,
    /// The hook runner.
    pub hook_runner: Option<Arc<dyn HookRunner>>,
}

/// The generator `executeSchedule` returns (`AsyncGenerator<ToolBatchEvent,
/// ToolExecutionResult[], void>`).
pub trait ToolScheduleRun: Send {
    /// The next event; `None` when the generator is done.
    fn next(&mut self, cancel: &CancelToken) -> Result<Option<ToolBatchEvent>, RuntimeError>;
    /// The generator's return value, after `next` answered `None`.
    fn finish(self: Box<Self>) -> Result<Vec<ToolExecutionResult>, RuntimeError>;
}

/// `ToolExecutor`.
pub trait ToolExecutor: Send + Sync {
    /// `authorizeAppTool?(toolCall, entry, options?)`: the same permission chain for an MCP
    /// App; returns the approved input, runs no handler and makes no model result projection.
    /// `None`: the executor has no such method.
    fn authorize_app_tool(
        &self,
        _tool_call: &ExecutableToolCall,
        _entry: &ToolEntry,
        _options: Option<&ToolExecuteOptions>,
    ) -> Option<Result<Value, RuntimeError>> {
        None
    }

    /// `execute(toolCall, options?)`.
    fn execute(
        &self,
        tool_call: &ExecutableToolCall,
        options: Option<&ToolExecuteOptions>,
    ) -> Result<ToolExecutionResult, RuntimeError>;

    /// `executeBatch(toolCalls, options?)`.
    fn execute_batch(
        &self,
        tool_calls: &[ExecutableToolCall],
        options: Option<&ToolBatchExecuteOptions>,
    ) -> Result<Vec<ToolExecutionResult>, RuntimeError>;

    /// `executeSchedule(toolCalls, schedule, options?)`.
    fn execute_schedule(
        &self,
        tool_calls: Vec<ExecutableToolCall>,
        schedule: ToolSchedule,
        options: Option<ToolBatchExecuteOptions>,
    ) -> Box<dyn ToolScheduleRun>;

    /// `trackExternalBackgroundTask(toolCall, output, traceContext, turnId?)`: takes a
    /// background task that **no tool call of this turn started** into tracking (the resume
    /// re-arm of a dwf run). `toolCall` is a descriptor the caller synthesizes (id = the
    /// original toolCallId, the name picks the per-tool lifecycle); the tracker reads only its
    /// id, name and input and needs no real call in flight. The effect is the submit path's:
    /// runtime-task registration (the session reclaim guard), BackgroundTaskStarted (the
    /// backgroundWorks panel, cancellable), the polling and final waiters, the settlement
    /// notification. A repeated call with the same taskId is deduplicated by the tracker's
    /// poller (idempotent).
    fn track_external_background_task(
        &self,
        tool_call: &ExecutableToolCall,
        output: &Map<String, Value>,
        trace_context: &TraceContext,
        turn_id: Option<&TurnId>,
    ) -> Result<(), RuntimeError>;
}

/// `ToolExecuteOptions`.
#[derive(Clone, Default)]
pub struct ToolExecuteOptions {
    /// The ToolSearch context of the call.
    pub tool_search: Option<ToolSearchExecutionContext>,
    /// The call runs in an automation turn.
    pub automation_turn: Option<bool>,
    /// The call runs in an off-peak turn.
    pub off_peak_turn: Option<bool>,
    /// Cancels the call.
    pub signal: Option<CancelToken>,
    /// The trace.
    pub trace_context: Option<TraceContext>,
    /// `SubagentRunOptions["modelOverride"]`.
    pub subagent_model_override: Option<SubagentModelOverride>,
    /// The model of the call.
    pub model: Option<Arc<dyn Model>>,
}

/// `ToolBatchExecuteOptions extends ToolExecuteOptions`.
#[derive(Clone, Default)]
pub struct ToolBatchExecuteOptions {
    /// The `ToolExecuteOptions` part.
    pub base: ToolExecuteOptions,
    /// The maximum concurrency.
    pub max_concurrency: Option<usize>,
}

impl Deref for ToolBatchExecuteOptions {
    type Target = ToolExecuteOptions;

    fn deref(&self) -> &ToolExecuteOptions {
        &self.base
    }
}

impl DerefMut for ToolBatchExecuteOptions {
    fn deref_mut(&mut self) -> &mut ToolExecuteOptions {
        &mut self.base
    }
}

/// `ToolExecutorDeps`.
#[derive(Clone)]
pub struct ToolExecutorDeps {
    /// The agent telemetry (types only; telemetry has no behaviour in this port).
    pub agent_telemetry: Option<Arc<dyn AgentExecutionTelemetryPort>>,
    /// The kind of actor the telemetry names.
    pub agent_telemetry_actor_kind: Option<AgentTelemetryActorKind>,
    /// The tool registry.
    pub registry: Arc<dyn ToolRegistry>,
    /// The permission service.
    pub permission_service: Arc<PermissionService>,
    /// The permission broker.
    pub permission_broker: Arc<dyn PermissionBrokerPort>,
    /// Emits a session event.
    pub emit_event: ToolExecutorEmitEvent,
    /// Enqueues a background task notification.
    pub enqueue_background_task_notification: Option<EnqueueBackgroundTaskNotification>,
    /// Decides whether a background task notification is enqueued.
    pub should_enqueue_background_task_notification:
        Option<ShouldEnqueueBackgroundTaskNotification>,
    /// The session.
    pub session_id: SessionId,
    /// The turn.
    pub turn_id: Option<TurnId>,
    /// The default tool timeout.
    pub default_timeout_ms: i64,
    /// The permission timeout.
    pub permission_timeout_ms: Option<i64>,
    /// The logger.
    pub logger: Option<Arc<dyn Logger>>,
    /// Controls background tasks.
    pub background_task_control_port: Option<Arc<dyn BackgroundTaskControlPort>>,
    /// Runs commands.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// R-T18-15: the Bash background lifecycle of the execution port, when it has one (the
    /// original tests `executionPort` itself; see `AgentRuntimeConfig::bash_background_lifecycle`).
    pub bash_background_lifecycle: Option<
        Arc<dyn crate::tool::handlers::bash_background_lifecycle::BashBackgroundLifecycleExecutionPort>,
    >,
    /// Controls the browser.
    pub browser_control_port: Option<Arc<dyn BrowserControlPort>>,
    /// The browser documentation directory.
    pub browser_documentation_root: Option<String>,
    /// The file system.
    pub file_system_port: Option<Arc<dyn FileSystemPort>>,
    /// The HTTP client.
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    /// The image processor.
    pub image_processor_port: Option<Arc<dyn ImageProcessorPort>>,
    /// The PDF reader.
    pub pdf_document_port: Option<Arc<dyn PdfDocumentPort>>,
    /// The model of the turn.
    pub model: Option<Arc<dyn Model>>,
    /// The embedded search backend.
    pub embedded_search_backend: Option<EmbeddedSearchBackend>,
    /// Whether the native search enhancements are on.
    pub native_search_enhancements_enabled: Option<bool>,
    /// The host's embedded-search switch (R-T18-7, `AgentRuntimeConfig::
    /// embedded_search_branch_enabled`); `None` keeps the original's constant. The original's
    /// executor has no such field: it carries `nativeSearchEnhancementsEnabled` this way, on
    /// both options and deps, and so does this value.
    pub embedded_search_branch_enabled: Option<bool>,
    /// The skills.
    pub skill_port: Option<Arc<dyn SkillPort>>,
    /// The subagents.
    pub subagent_port: Option<Arc<dyn SubagentPort>>,
    /// The coordinator's response port.
    pub coordinator_response_port: Option<Arc<dyn CoordinatorResponsePort>>,
    /// The workflow submit port.
    pub workflow_submit_port: Option<Arc<dyn WorkflowSubmitPort>>,
    /// The actor's escalation port; when present, escalate is registered for the session.
    pub workflow_escalate_port: Option<Arc<dyn WorkflowEscalatePort>>,
    /// The artifact store.
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    /// The automation port.
    pub automation_port: Option<Arc<dyn AutomationPort>>,
    /// The off-peak port.
    pub off_peak_port: Option<Arc<dyn OffPeakPort>>,
    /// The topic resources.
    pub topic_resource_port: Option<Arc<dyn TopicResourcePort>>,
    /// The session store.
    pub session_store: Option<Arc<dyn SessionStorePort>>,
    /// The session mode port.
    pub session_mode_port: Option<Arc<dyn SessionModePort>>,
    /// The workflow port.
    pub workflow_port: Option<Arc<dyn WorkflowPort>>,
    /// The workflow run port; the background lifecycle provider of CreateWorkflow when tools
    /// are looked up by name.
    pub dynamic_workflow_run_port: Option<Arc<dyn DynamicWorkflowRunPort>>,
    /// The workflow snippet port.
    pub dynamic_workflow_snippet_port: Option<Arc<dyn DynamicWorkflowSnippetPort>>,
    /// The model catalog; absent, ListModels reports the capability missing and CreateWorkflow
    /// rejects `subagent_model`.
    pub model_catalog_port: Option<Arc<dyn ModelCatalogPort>>,
    /// The runtime task registry.
    pub runtime_task_registry: Option<Arc<dyn RuntimeTaskRegistry>>,
    /// The read-file state.
    pub read_file_state: Arc<Mutex<ReadFileStateMap>>,
    /// The probe of the skill gate.
    pub has_loaded_skill: Option<HasLoadedSkill>,
    /// The limit of a subagent's background bash.
    pub subagent_background_bash_max_ms: Option<i64>,
    /// The bash shell.
    pub bash_shell_selection: Option<ExecutionShellSelection>,
    /// Reads the bash shell.
    pub get_bash_shell_selection: Option<GetBashShellSelection>,
    /// Reads the working directory.
    pub get_working_directory: GetString,
    /// Sets the working directory.
    pub set_working_directory: Option<SetWorkingDirectory>,
    /// Reads the workspace root.
    pub get_workspace_root: GetString,
    /// The workspace identity.
    pub workspace_identity: Option<String>,
    /// The remote session.
    pub remote_session_id: Option<String>,
    /// The client mode.
    pub client_mode: Option<RuntimeClientMode>,
    /// The delivery kind.
    pub delivery_kind: Option<RuntimeClientMode>,
    /// Reads the memory root.
    pub get_memory_root: Option<GetMemoryRoot>,
    /// The scope of the runtime.
    pub runtime_scope: ToolRuntimeScope,
    /// The trace.
    pub trace_context: Option<TraceContext>,
    /// Reads the collaboration mode.
    pub get_mode: GetMode,
    /// The maximum concurrency.
    pub max_concurrency: usize,
    /// The hook runner.
    pub hook_runner: Option<Arc<dyn HookRunner>>,
}
