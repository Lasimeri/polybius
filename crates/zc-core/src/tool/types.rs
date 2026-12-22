//! Port of `apps/zcode-cli/packages/core/src/tool/types.ts`: the core types of the tool registry
//! and executor.
//!
//! Differences (threads, not async; docs/PORTING.md section 5):
//! - A handler is a blocking closure `Fn(&Value, &ToolExecutionContext) -> Result<Value,
//!   CoreError>`; the abort signal of the context is `cancel: CancelToken`.
//! - `ToolEntry extends ToolContractDeclaration` holds the declaration as its `declaration` field;
//!   the TypeScript's duplicated `inputSchema`, `timeout` and `cancellation` are the declaration's.
//! - `ReadFileStateMap` is a JavaScript `Map` (insertion ordered, a key that is set again keeps
//!   its place), shared by the tools of a session behind a mutex.
//! - Context ports that no ported tool reads yet (browser, PDF, image, subagent, workflow,
//!   automation, off-peak, topic, MCP presentation) are not fields yet; each joins the context
//!   with the first ported tool that needs it. Status: lanes/t1/STATUS.md.
//! - `sessionStore` is the [`ToolSessionStore`] port: the two `SessionStorePort` methods the
//!   ported tools call (TodoRead, TodoWrite), so that a host can keep a session's todo list
//!   without the whole store. `sessionModePort` is the contracts' `SessionModePort`,
//!   `httpClientPort` the contracts' `HttpClientPort`; `model` is the [`ToolModelPort`]: the
//!   part of the model the ported tools call (WebFetch's prompt processing).
//! - The background task control (`BackgroundTaskControlStopOptions`,
//!   `BackgroundTaskControlStopResult` with its reason as [`BackgroundTaskControlStopFailure`],
//!   `BackgroundTaskControlPort`) has the shapes `tool/handlers/task_stop.rs` gave it while this
//!   file lacked it, so that file can re-export these.
//! - `{ result: true; input } | ToolHandlerFailure` results are enums (`Resolved` / `Adjusted`
//!   or `Failed`), like [`ToolInputValidationResult`]. `ToolBatchEvent`'s `error: Error` is a
//!   [`ToolError`]; its `tool_complete` result and the `ask` gate's display are boxed (large
//!   variants).
//! - Not fields yet: the members of the original's `ToolMetadata` (`mcpPresentation`),
//!   `ToolExecutionContext`, `ToolEntry`, `ToolExecutionResult` (`display`,
//!   `readFileStateMetadata`, `serialization`, `performance`), its `error.stack`,
//!   `ExecutableToolCall.modelCallWrapper` and `ToolInputValidationContext.runtimeTaskRegistry`
//!   that the ported structs lack: a new field breaks every struct literal of the type in other
//!   lanes' files. They are listed with their Rust types in request R-T8-1
//!   (lanes/t8/REQUESTS.md).

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_contracts::errors::index::CoreError;
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::automation_port::AutomationPort;
use zc_contracts::interfaces::browser_control_port::BrowserControlPort;
use zc_contracts::interfaces::coordinator_response_port::CoordinatorResponsePort;
use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunPort;
use zc_contracts::interfaces::dynamic_workflow_snippet_port::DynamicWorkflowSnippetPort;
use zc_contracts::interfaces::execution_port::EmbeddedSearchBackend;
use zc_contracts::interfaces::execution_port::{ExecutionPort, ExecutionShellSelection};
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::model_catalog_port::ModelCatalogPort;
use zc_contracts::interfaces::off_peak_port::OffPeakPort;
use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
use zc_contracts::interfaces::permission_port::{
    PermissionBrokerReasonSource, PermissionCapabilityGroup,
};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::interfaces::session_store_port::{MessageWithParts, SessionInfo};
use zc_contracts::interfaces::subagent_port::{SubagentModelOverride, SubagentPort};
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::interfaces::topic_resource_port::TopicResourcePort;
use zc_contracts::interfaces::workflow_escalate_port::WorkflowEscalatePort;
use zc_contracts::interfaces::workflow_port::WorkflowPort;
use zc_contracts::interfaces::workflow_submit_port::WorkflowSubmitPort;
use zc_contracts::model::index::{
    JsonSchema, ModelInputMessage, ModelMessageContent, ModelToolSideEffectScope,
};
use zc_contracts::model::model::Model;
use zc_contracts::skills::index::{SkillPort, SkillTelemetryMetadata};
use zc_contracts::telemetry::agent_execution::ToolExecutionSpanWriter;
use zc_contracts::tools::contract::{ToolContractDeclaration, ToolResultBudgetStrategy};
use zc_contracts::tools::deferred_tool_call::ModelCallWrapper;
use zc_contracts::tools::performance::ToolExecutionTelemetry;
use zc_contracts::tools::plan_mode::SessionModePort;
use zc_contracts::tools::todo::TodoItem;
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;
use zc_contracts::tools::tool_search::ToolSearchExecutionContext;
use zc_contracts::tracing::tracer::TraceContext;
use zc_shared::mcp_apps::contract::McpToolUiDescriptor;

use crate::runtime::types::RuntimeError;
use crate::runtime_task::registry::{RuntimeTaskRegistry, RuntimeTaskStopInitiator};
use crate::tool::handlers::bash_background_lifecycle::BashBackgroundLifecycleExecutionPort;
use crate::tool::read_file_state_metadata::PersistedReadFileStateMetadata;
use zc_rt::CancelToken;
use zc_schema::schema::Schema;

// -----------------------------------------------
// Tool Metadata
// -----------------------------------------------

/// What the registry knows about a tool besides its contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolMetadata {
    /// The tool is deferred behind tool search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub should_defer: Option<bool>,
    /// The tool is always loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_load: Option<bool>,
    /// A hint for tool search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_hint: Option<String>,
    /// The registered name.
    pub name: String,
    /// The provider-visible description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Extra instructions for the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_instructions: Option<Vec<String>>,
    /// Allowed in plan mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_in_plan_mode: Option<bool>,
    /// Changes nothing.
    pub read_only: bool,
    /// May destroy data.
    pub destructive: bool,
    /// May run beside other concurrent-safe calls.
    pub concurrent_safe: bool,
    /// Needs the user to answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_user_interaction: Option<bool>,
    /// The default timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
    /// The output limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_bytes: Option<i64>,
    /// What a call may touch.
    pub side_effect_scope: ModelToolSideEffectScope,
    /// The risk.
    pub risk_level: RiskLevel,
    /// A call needs approval.
    pub needs_approval: bool,
    /// The tool is offered to the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_visible: Option<bool>,
    /// A successful result ends the turn: the executor attaches a turn control to the result.
    /// A capability the tool declares (like `concurrentSafe`), read by the executor instead of
    /// guessing from the tool name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_turn_on_success: Option<bool>,
    /// How an MCP tool is presented (`mcpPresentation`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_presentation: Option<ToolMetadataMcpPresentation>,
}

/// The `mcpPresentation` of [`ToolMetadata`]: the server and tool an MCP tool came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolMetadataMcpPresentation {
    /// The MCP server.
    pub server_name: String,
    /// The tool's name on that server.
    pub tool_name: String,
    /// The tool's description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The server is an official one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub official: Option<bool>,
    /// The plugin that provides the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// The tool's MCP app UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<McpToolUiDescriptor>,
}

// -----------------------------------------------
// Tool Execution Context
// -----------------------------------------------

/// `"main" | "subagent"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolRuntimeScope {
    /// The main agent.
    #[serde(rename = "main")]
    Main,
    /// A subagent.
    #[serde(rename = "subagent")]
    Subagent,
}

/// How a stop is asked for (`BackgroundTaskControlStopOptions`).
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundTaskControlStopOptions {
    /// Who stops it: TaskStop says `Model`; the terminal notification words itself by it.
    pub initiator: Option<RuntimeTaskStopInitiator>,
    /// Always `true` (a task that already ended is a failure, not a success).
    pub strict: bool,
    /// The trace.
    pub trace_context: Option<TraceContext>,
}

/// Why a stop failed (`BackgroundTaskControlStopResult.reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundTaskControlStopFailure {
    /// `"background_task_cancel_not_supported"`
    CancelNotSupported,
    /// `"background_task_not_found"`
    NotFound,
    /// `"background_task_not_running"`
    NotRunning,
}

impl BackgroundTaskControlStopFailure {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            BackgroundTaskControlStopFailure::CancelNotSupported => {
                "background_task_cancel_not_supported"
            }
            BackgroundTaskControlStopFailure::NotFound => "background_task_not_found",
            BackgroundTaskControlStopFailure::NotRunning => "background_task_not_running",
        }
    }
}

/// What a stop did (`BackgroundTaskControlStopResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundTaskControlStopResult {
    /// The task's command (or an agent's description).
    pub command: Option<String>,
    /// The stop was accepted.
    pub ok: bool,
    /// Why not.
    pub reason: Option<BackgroundTaskControlStopFailure>,
    /// The task's status.
    pub status: Option<String>,
    /// The task.
    pub task_id: String,
    /// The task's type.
    pub type_: Option<String>,
}

/// Stops background tasks of the runtime (`BackgroundTaskControlPort`).
pub trait BackgroundTaskControlPort: Send + Sync {
    /// `stopBackgroundTask(taskId, options)` (blocking).
    fn stop_background_task(
        &self,
        task_id: &str,
        options: &BackgroundTaskControlStopOptions,
    ) -> Result<BackgroundTaskControlStopResult, ToolError>;
}

/// What a tool's runtime permission resolvers see besides the input
/// (`ToolRuntimePermissionCapabilityContext`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolRuntimePermissionCapabilityContext {
    /// The session's collaboration mode (guarded mode looks for dangerous commands).
    pub mode: Option<zc_contracts::interfaces::session_port::CollaborationMode>,
    /// The shell the command will run in.
    pub bash_shell_selection: Option<ExecutionShellSelection>,
    /// Main agent or subagent.
    pub runtime_scope: Option<ToolRuntimeScope>,
    /// The directory the call starts in.
    pub working_directory: Option<String>,
    /// The workspace root.
    pub workspace_root: Option<String>,
}

/// What a tool's runtime reading of one input changes in its declared capability
/// (`ToolRuntimePermissionCapability`; Bash: a read-only command, a dangerous command's guarded
/// rule).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRuntimePermissionCapability {
    /// The guarded-mode rule of a dangerous command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_approval_rule: Option<String>,
    /// Allowed in plan mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_in_plan_mode: Option<bool>,
    /// Destructive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
    /// Asks by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_approval: Option<bool>,
    /// Read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// Needs the user's interaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_user_interaction: Option<bool>,
    /// The risk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_level: Option<RiskLevel>,
    /// What the call may touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_effect_scope: Option<ModelToolSideEffectScope>,
    /// Overrides of the permission spec.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<crate::permission::service::PermissionCapabilitySpec>,
}

/// Receives the session events a handler publishes while it runs.
pub type ToolEventEmitter = Arc<dyn Fn(SessionEvent) + Send + Sync>;

/// What a tool asks of the session's model (`context.model`: `optionSpecs.maxOutputTokens.max`
/// and `generateText` without tools at the lowest reasoning level, as `auxiliaryModelOptions`
/// sets it). WebFetch answers its prompt from a page with it.
///
/// The original's `context.model` is the session's `Model` itself; [`ToolModelPort::model`]
/// hands it out (`properties`, `providerId`/`modelId`, `streamText`: CronCreate, WebSearch,
/// the Read PDF image check). A port that wraps no session model (a test double, a host without
/// one) keeps the default `None`, and those readers take the original's branch for a context
/// without that property.
pub trait ToolModelPort: Send + Sync {
    /// The session's model (`context.model` as a `Model`), when the port wraps one.
    fn model(&self) -> Option<Arc<dyn Model>> {
        None
    }
    /// The largest output the model allows.
    fn max_output_tokens(&self) -> i64;
    /// The text of one completion of `messages`, or the error's message.
    fn generate_text(
        &self,
        messages: &[ModelInputMessage],
        max_output_tokens: i64,
        cancel: &CancelToken,
    ) -> Result<String, String>;
}

/// The part of `SessionStorePort` the ported tools call through `context.sessionStore`: the
/// session's todo list (`readTodos`, `updateTodos`; TodoRead, TodoWrite) and a saved session
/// with its messages (`getSession`, `messages`; ReadSessionContext).
pub trait ToolSessionStore: Send + Sync {
    /// The todo list of `session_id` (empty when none was written).
    fn read_todos(&self, session_id: &str) -> Result<Vec<TodoItem>, PortError>;
    /// Replaces the todo list of `session_id`.
    fn update_todos(&self, session_id: &str, todos: &[TodoItem]) -> Result<(), PortError>;
    /// The saved session `session_id`, if there is one.
    fn get_session(&self, session_id: &str) -> Result<Option<SessionInfo>, PortError>;
    /// The saved messages of `session_id`.
    fn messages(&self, session_id: &str) -> Result<Vec<MessageWithParts>, PortError>;
}

/// Everything a handler may use for one call.
#[derive(Clone)]
pub struct ToolExecutionContext {
    /// The tool search state of the call (`toolSearch`).
    pub tool_search: Option<ToolSearchExecutionContext>,
    /// The call.
    pub tool_call_id: String,
    /// The span writer of the call (`telemetry`).
    pub telemetry: Option<Arc<dyn ToolExecutionSpanWriter>>,
    /// The turn is an automation run (`automationTurn`).
    pub automation_turn: Option<bool>,
    /// The turn is an off-peak run (`offPeakTurn`).
    pub off_peak_turn: Option<bool>,
    /// The trace context of the call (`traceContext`).
    pub trace_context: Option<TraceContext>,
    /// The trace.
    pub trace_id: String,
    /// The span of the call.
    pub span_id: Option<String>,
    /// The parent span.
    pub parent_span_id: Option<String>,
    /// Fires when the call is to stop (`abortSignal`).
    pub cancel: CancelToken,
    /// Stops background tasks (`backgroundTaskControlPort`).
    pub background_task_control_port: Option<Arc<dyn BackgroundTaskControlPort>>,
    /// Publishes a session event while the call runs (`emitEvent`; Bash sends its output as
    /// `tool_call_progress` events through it).
    pub emit_event: Option<ToolEventEmitter>,
    /// Runs child processes.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// The same port, when it can hand a Bash command to the background.
    pub bash_background_lifecycle: Option<Arc<dyn BashBackgroundLifecycleExecutionPort>>,
    /// Drives the browser (`browserControlPort`).
    pub browser_control_port: Option<Arc<dyn BrowserControlPort>>,
    /// Where the browser documentation lives (`browserDocumentationRoot`).
    pub browser_documentation_root: Option<String>,
    /// Reads and writes files.
    pub file_system_port: Option<Arc<dyn FileSystemPort>>,
    /// The network client (`httpClientPort`: WebFetch).
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    /// Processes images (`imageProcessorPort`).
    pub image_processor_port: Option<Arc<dyn ImageProcessorPort>>,
    /// Reads PDF documents (`pdfDocumentPort`).
    pub pdf_document_port: Option<Arc<dyn PdfDocumentPort>>,
    /// The session's model (`model`: WebFetch's prompt processing).
    pub model: Option<Arc<dyn ToolModelPort>>,
    /// The model a subagent runs on (`subagentModelOverride`).
    pub subagent_model_override: Option<SubagentModelOverride>,
    /// The skills (`skillPort`: the Skill tool).
    pub skill_port: Option<Arc<dyn SkillPort>>,
    /// The child agents (`subagentPort`: SendMessage).
    pub subagent_port: Option<Arc<dyn SubagentPort>>,
    /// The parent of a subagent (`coordinatorResponsePort`: RespondToCoordinator).
    pub coordinator_response_port: Option<Arc<dyn CoordinatorResponsePort>>,
    /// Submits a workflow (`workflowSubmitPort`).
    pub workflow_submit_port: Option<Arc<dyn WorkflowSubmitPort>>,
    /// Escalates a workflow (`workflowEscalatePort`).
    pub workflow_escalate_port: Option<Arc<dyn WorkflowEscalatePort>>,
    /// Stores tool artifacts (`artifactStore`).
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    /// The automations (`automationPort`).
    pub automation_port: Option<Arc<dyn AutomationPort>>,
    /// The off-peak runs (`offPeakPort`).
    pub off_peak_port: Option<Arc<dyn OffPeakPort>>,
    /// The topic of the bot conversation the task came from (`topicResourcePort`:
    /// ReplyToChannel).
    pub topic_resource_port: Option<Arc<dyn TopicResourcePort>>,
    /// The session's todo list (`sessionStore`).
    pub session_store: Option<Arc<dyn ToolSessionStore>>,
    /// The session's mode switch (`sessionModePort`: EnterPlanMode, ExitPlanMode).
    pub session_mode_port: Option<Arc<dyn SessionModePort>>,
    /// The workflows (`workflowPort`).
    pub workflow_port: Option<Arc<dyn WorkflowPort>>,
    /// Runs dynamic workflows (`dynamicWorkflowRunPort`).
    pub dynamic_workflow_run_port: Option<Arc<dyn DynamicWorkflowRunPort>>,
    /// Evaluates dynamic workflow snippets (`dynamicWorkflowSnippetPort`).
    pub dynamic_workflow_snippet_port: Option<Arc<dyn DynamicWorkflowSnippetPort>>,
    /// The model catalog (`modelCatalogPort`).
    pub model_catalog_port: Option<Arc<dyn ModelCatalogPort>>,
    /// The runtime's tasks (`runtimeTaskRegistry`).
    pub runtime_task_registry: Option<Arc<dyn RuntimeTaskRegistry>>,
    /// What the session's tools have read.
    pub read_file_state: Option<Arc<Mutex<ReadFileStateMap>>>,
    /// Takes the read-file state a Read, Write or Edit records for its saved tool part
    /// (`recordReadFileStateMetadata`; the call runner keeps the last one for the result).
    /// `None`: nothing is recorded.
    pub record_read_file_state_metadata: Option<ReadFileStateMetadataRecorder>,
    /// Takes the telemetry metadata of a loaded skill (`recordSkillTelemetryMetadata`).
    pub record_skill_telemetry_metadata: Option<SkillTelemetryMetadataRecorder>,
    /// The shell the Bash commands of the session run in, once it is chosen.
    pub bash_shell_selection: Option<ExecutionShellSelection>,
    /// The embedded search of the call (`embeddedSearch`).
    pub embedded_search: Option<ToolEmbeddedSearchContext>,
    /// Changes the working directory of later calls.
    pub set_working_directory: Option<WorkingDirectorySetter>,
    /// The working directory.
    pub working_directory: String,
    /// The workspace root.
    pub workspace_root: String,
    /// The identity of the workspace (`workspaceIdentity`).
    pub workspace_identity: Option<String>,
    /// The remote session (`remoteSessionId`).
    pub remote_session_id: Option<String>,
    /// The client's mode (`clientMode`).
    pub client_mode: Option<ToolExecutionDeliveryKind>,
    /// How results are delivered (`deliveryKind`).
    pub delivery_kind: Option<ToolExecutionDeliveryKind>,
    /// The memory directory.
    pub memory_root: Option<String>,
    /// Main agent or subagent.
    pub runtime_scope: Option<ToolRuntimeScope>,
    /// The tool names the model can see.
    pub provider_visible_tool_names: Option<Vec<String>>,
    /// The session.
    pub session_id: String,
    /// The turn.
    pub turn_id: Option<String>,
    /// Fields the user adjusted in the confirmation window and that were applied to this call's
    /// input; a handler tells the model that what ran is not what it sent.
    pub input_adjustments: Option<Map<String, Value>>,
}

impl ToolExecutionContext {
    /// A context for one call with no ports and no session state.
    pub fn new(
        tool_call_id: impl Into<String>,
        session_id: impl Into<String>,
        working_directory: impl Into<String>,
        workspace_root: impl Into<String>,
        cancel: CancelToken,
    ) -> Self {
        ToolExecutionContext {
            tool_search: None,
            tool_call_id: tool_call_id.into(),
            telemetry: None,
            automation_turn: None,
            off_peak_turn: None,
            trace_context: None,
            trace_id: String::new(),
            span_id: None,
            parent_span_id: None,
            cancel,
            background_task_control_port: None,
            emit_event: None,
            execution_port: None,
            bash_background_lifecycle: None,
            browser_control_port: None,
            browser_documentation_root: None,
            file_system_port: None,
            http_client_port: None,
            image_processor_port: None,
            pdf_document_port: None,
            model: None,
            subagent_model_override: None,
            skill_port: None,
            subagent_port: None,
            coordinator_response_port: None,
            workflow_submit_port: None,
            workflow_escalate_port: None,
            artifact_store: None,
            automation_port: None,
            off_peak_port: None,
            topic_resource_port: None,
            session_store: None,
            session_mode_port: None,
            workflow_port: None,
            dynamic_workflow_run_port: None,
            dynamic_workflow_snippet_port: None,
            model_catalog_port: None,
            runtime_task_registry: None,
            read_file_state: None,
            record_read_file_state_metadata: None,
            record_skill_telemetry_metadata: None,
            bash_shell_selection: None,
            embedded_search: None,
            set_working_directory: None,
            working_directory: working_directory.into(),
            workspace_root: workspace_root.into(),
            workspace_identity: None,
            remote_session_id: None,
            client_mode: None,
            delivery_kind: None,
            memory_root: None,
            runtime_scope: None,
            provider_visible_tool_names: None,
            session_id: session_id.into(),
            turn_id: None,
            input_adjustments: None,
        }
    }
}

impl std::fmt::Debug for ToolExecutionContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolExecutionContext")
            .field("tool_call_id", &self.tool_call_id)
            .field("session_id", &self.session_id)
            .field("working_directory", &self.working_directory)
            .field("workspace_root", &self.workspace_root)
            .field("cancelled", &self.cancel.is_cancelled())
            .finish()
    }
}

/// The `clientMode` and `deliveryKind` of a call (`"desktop-continuous" |
/// "web-remote-replayable"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolExecutionDeliveryKind {
    /// `"desktop-continuous"`
    #[serde(rename = "desktop-continuous")]
    DesktopContinuous,
    /// `"web-remote-replayable"`
    #[serde(rename = "web-remote-replayable")]
    WebRemoteReplayable,
}

/// The embedded search of a call (`ToolEmbeddedSearchContext`).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolEmbeddedSearchContext {
    /// How Bash-level find, grep and rg run.
    pub backend: Option<EmbeddedSearchBackend>,
    /// Embedded search is on.
    pub enabled: bool,
    /// The find and grep commands go through it too.
    pub find_and_grep_enabled: Option<bool>,
}

/// Which tool read a file (`PersistedReadFileStateTool`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReadFileStateTool {
    /// Read.
    Read,
    /// Write.
    Write,
    /// Edit.
    Edit,
    /// Bash.
    Bash,
    /// CreateWorkflow: the inline draft the tool wrote.
    CreateWorkflow,
    /// AmendWorkflow.
    AmendWorkflow,
    /// FillWorkflowHole.
    FillWorkflowHole,
}

/// What a tool saw of a file.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadFileStateEntry {
    /// The file.
    pub path: String,
    /// The content seen.
    pub content: String,
    /// The first line of a range read.
    pub offset: Option<i64>,
    /// The line count of a range read.
    pub limit: Option<i64>,
    /// The model saw a view the tool cut short.
    pub is_partial_view: bool,
    /// When (epoch ms).
    pub read_at: i64,
    /// Which tool.
    pub source_tool: Option<ReadFileStateTool>,
    /// The revision seen.
    pub revision_id: Option<String>,
    /// The modification time seen (whole milliseconds).
    pub mtime_ms: Option<f64>,
    /// The size seen.
    pub size_bytes: Option<i64>,
}

/// `Map<string, ReadFileStateEntry>` with JavaScript `Map` order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadFileStateMap {
    entries: Vec<(String, ReadFileStateEntry)>,
}

impl ReadFileStateMap {
    /// An empty map.
    pub fn new() -> Self {
        ReadFileStateMap::default()
    }

    /// The entry of `key`.
    pub fn get(&self, key: &str) -> Option<&ReadFileStateEntry> {
        self.entries
            .iter()
            .find(|(existing, _)| existing == key)
            .map(|(_, entry)| entry)
    }

    /// Sets `key`; an existing key keeps its place.
    pub fn set(&mut self, key: String, entry: ReadFileStateEntry) {
        match self
            .entries
            .iter_mut()
            .find(|(existing, _)| *existing == key)
        {
            Some(slot) => slot.1 = entry,
            None => self.entries.push((key, entry)),
        }
    }

    /// Removes `key`.
    pub fn delete(&mut self, key: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|(existing, _)| existing != key);
        self.entries.len() != before
    }

    /// The entries in insertion order.
    pub fn values(&self) -> impl Iterator<Item = &ReadFileStateEntry> {
        self.entries.iter().map(|(_, entry)| entry)
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

// -----------------------------------------------
// Tool Handler
// -----------------------------------------------

/// The shape a handler uses for an expected business failure; a successful output never uses
/// it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolHandlerFailure {
    /// Always `false`.
    pub result: bool,
    /// The failure code.
    pub error_code: i64,
    /// The message.
    pub message: String,
}

/// What `validateInput` sees besides the input.
#[derive(Clone, Default)]
pub struct ToolInputValidationContext {
    /// The runtime's tasks (`runtimeTaskRegistry`).
    pub runtime_task_registry: Option<Arc<dyn RuntimeTaskRegistry>>,
}

impl std::fmt::Debug for ToolInputValidationContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolInputValidationContext")
            .field(
                "runtime_task_registry",
                &self.runtime_task_registry.is_some(),
            )
            .finish()
    }
}

/// `{ result: true } | ToolHandlerFailure`.
#[derive(Debug, Clone, PartialEq)]
pub enum ToolInputValidationResult {
    /// The input is acceptable.
    Valid,
    /// It is not.
    Invalid(ToolHandlerFailure),
}

/// What `resolveInput` sees besides the input (`ToolInputResolutionContext`). Narrowed to what
/// resolution really needs: the working directory is the only way in to where the project's
/// things live; more would turn a normalization hook into a second execution entry.
#[derive(Clone, Default)]
pub struct ToolInputResolutionContext {
    /// The directory the call starts in.
    pub working_directory: Option<String>,
    /// The runtime's background tasks.
    pub runtime_task_registry: Option<Arc<dyn RuntimeTaskRegistry>>,
    /// The workflow run port and this session's id: AmendWorkflow resolves `run_id` into the
    /// facts "is the predecessor this session's, is it still running" with them. Still read-only:
    /// the normalization hook does not become a second execution entry through it.
    pub dynamic_workflow_run_port: Option<Arc<dyn DynamicWorkflowRunPort>>,
    /// The model catalog: CreateWorkflow and AmendWorkflow resolve `subagent_model` into its
    /// canonical form with it, and refuse one they cannot resolve as a business failure before
    /// the confirmation window. Synchronous and read-only, here for the same reason as
    /// `dynamic_workflow_run_port`. Absent: a given field is refused, never a string the host
    /// cannot resolve passed through silently.
    pub model_catalog_port: Option<Arc<dyn ModelCatalogPort>>,
    /// The session.
    pub session_id: Option<String>,
    /// The probe "does this session have that skill loaded right now"
    /// (handlers/workflow-skill-gate.ts), answered by the runtime from the provider-visible
    /// history (agent/loaded-skills.ts), so after a compaction the answer turns back to no with
    /// the history. Absent: the session has no Skill tool or the caller takes no part (a context
    /// built by a unit test); the gate does not apply.
    pub has_loaded_skill: Option<LoadedSkillProbe>,
}

/// `hasLoadedSkill(skillName)` of [`ToolInputResolutionContext`].
pub type LoadedSkillProbe = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// `{ result: true; input } | ToolHandlerFailure` (`ToolInputResolutionResult`), plus the
/// rejected promise of an async `resolveInput` as [`ToolInputResolutionResult::Rejected`].
#[derive(Debug, Clone)]
pub enum ToolInputResolutionResult {
    /// The input as it will run.
    Resolved {
        /// The resolved input.
        input: Value,
    },
    /// A business failure, answered before the hooks.
    Failed(ToolHandlerFailure),
    /// `resolveInput` threw (its promise rejected, for instance a port's `getTask` failing):
    /// the executor does not catch it, so `execute` rejects with this value (no result, no
    /// event; probe lanes/t7/fill_resolve_execute_probe.ts).
    Rejected(RuntimeError),
}

/// Two rejections are equal when the thrown values have the same `name` and `message`
/// (`RuntimeError` has no equality of its own).
impl PartialEq for ToolInputResolutionResult {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Resolved { input: left }, Self::Resolved { input: right }) => left == right,
            (Self::Failed(left), Self::Failed(right)) => left == right,
            (Self::Rejected(left), Self::Rejected(right)) => {
                left.name() == right.name() && left.message() == right.message()
            }
            _ => false,
        }
    }
}

/// A thrown value that is not one of the runtime's own errors (a port's plain `Error`), carried
/// through a [`ToolError`]: the error is a `CoreError` whose `cause` is this marker, and the call
/// runner rethrows the inner [`RuntimeError`] so that the result's `error.type` is the thrown
/// value's `name` and `error.message` its message, as the original's `createErrorResult` gives
/// for a non-`CoreError` (probe lanes/t7/port_error_probe.ts). The original's `error.stack` is a
/// JavaScript stack, which cannot exist in Rust: the key is left out.
#[derive(Debug, Clone)]
pub struct ForeignThrownError(pub RuntimeError);

impl std::fmt::Display for ForeignThrownError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}

impl std::error::Error for ForeignThrownError {}

/// The [`ToolError`] of a thrown foreign value (see [`ForeignThrownError`]).
pub fn foreign_thrown_tool_error(thrown: RuntimeError) -> ToolError {
    let message = thrown.message();
    Box::new(zc_contracts::errors::index::create_core_error(
        zc_contracts::errors::index::CoreErrorType::ToolExecutionFailed,
        &message,
        Some(zc_contracts::errors::index::CreateCoreErrorOptions {
            cause: Some(Arc::new(ForeignThrownError(thrown))),
            ..Default::default()
        }),
    ))
}

/// The thrown value a [`foreign_thrown_tool_error`] carries, if `error` is one.
pub fn foreign_thrown_of(error: &CoreError) -> Option<&RuntimeError> {
    error
        .cause
        .as_deref()
        .and_then(|cause| cause.downcast_ref::<ForeignThrownError>())
        .map(|foreign| &foreign.0)
}

/// A failed port call (`PortError::Failed`: the original's port promise rejected with an
/// `Error`) as the value that port throws, with its class name and message. `None` for a
/// cancellation and an absent method, which each caller maps as before.
pub fn port_error_thrown(error: &PortError) -> Option<RuntimeError> {
    match error {
        PortError::Failed { name, message } => Some(RuntimeError::named(name, message)),
        PortError::Cancelled(_) | PortError::Unsupported { .. } => None,
    }
}

/// The result of `applyInputAdjustments` (`ToolInputAdjustmentResult`): the adjusted input and
/// the part of the adjustments that really took effect (keyed by input field; a change equal to
/// the input's own value does not count). No `applied`: nothing changed.
#[derive(Debug, Clone, PartialEq)]
pub enum ToolInputAdjustmentResult {
    /// The adjusted input.
    Adjusted {
        /// The input after the adjustments.
        input: Value,
        /// The adjustments that took effect.
        applied: Option<Map<String, Value>>,
    },
    /// The adjustments cannot apply: the tool fails and its handler does not run.
    Failed(ToolHandlerFailure),
}

/// A handler: blocking, cancelled through `context.cancel`.
pub type ToolHandler =
    Arc<dyn Fn(&Value, &ToolExecutionContext) -> Result<Value, ToolError> + Send + Sync>;

/// The error of a handler: the thrown `CoreError`, boxed (it is large, and every `Result` of
/// the tool path carries it).
pub type ToolError = Box<CoreError>;

/// `setWorkingDirectory`.
pub type WorkingDirectorySetter = Arc<dyn Fn(&str) + Send + Sync>;

/// `recordSkillTelemetryMetadata`.
pub type SkillTelemetryMetadataRecorder = Arc<dyn Fn(SkillTelemetryMetadata) + Send + Sync>;

/// What `retainExecution` returns: the call's cancel token and the release of the hold.
#[derive(Clone)]
pub struct ToolRetainedExecution {
    /// Fires when the retained call is to stop (`signal`).
    pub cancel: CancelToken,
    /// Ends the hold (`release()`).
    pub release: Arc<dyn Fn() + Send + Sync>,
}

/// `retainExecution`: keeps a call's execution alive past its handler.
pub type ToolExecutionRetainer = Arc<dyn Fn(&str) -> ToolRetainedExecution + Send + Sync>;

/// `resolveInput`.
pub type ToolInputResolver =
    Arc<dyn Fn(&Value, &ToolInputResolutionContext) -> ToolInputResolutionResult + Send + Sync>;

/// `applyInputAdjustments`.
pub type ToolInputAdjustmentApplier = Arc<
    dyn Fn(&Value, &Map<String, Value>, &ToolInputResolutionContext) -> ToolInputAdjustmentResult
        + Send
        + Sync,
>;

/// `formatPersistedModelContent`.
pub type ToolPersistedModelContentFormatter =
    Arc<dyn Fn(&ToolPersistedModelContentInput) -> Option<ModelMessageContent> + Send + Sync>;

/// `resolvePermissionCapability`.
pub type ToolPermissionCapabilityResolver = Arc<
    dyn Fn(
            &Value,
            Option<&ToolRuntimePermissionCapabilityContext>,
        ) -> Option<ToolRuntimePermissionCapability>
        + Send
        + Sync,
>;

/// `resolvePermissionRulePolicy`.
pub type ToolPermissionRulePolicyResolver = Arc<
    dyn Fn(
            &Value,
            Option<&ToolRuntimePermissionCapabilityContext>,
        ) -> Option<Arc<dyn ToolPermissionRulePolicy>>
        + Send
        + Sync,
>;

/// `prepareApproval`.
pub type ToolApprovalPreparer = Arc<dyn Fn(&Value) -> ToolApprovalGate + Send + Sync>;

/// `recordReadFileStateMetadata`.
pub type ReadFileStateMetadataRecorder = Arc<
    dyn Fn(crate::tool::read_file_state_metadata::PersistedReadFileStateMetadata) + Send + Sync,
>;

/// A tool's own reading of the permission rules that name it (`ToolPermissionRulePolicy`,
/// returned by `resolvePermissionRulePolicy`): whether the rules of one behaviour apply to the
/// call, and the rules an approval offers to remember.
pub trait ToolPermissionRulePolicy: Send + Sync {
    /// True when `rules` (all of `behavior`, all naming the tool) apply to the call.
    fn evaluate_rules(
        &self,
        behavior: zc_contracts::interfaces::permission_port::PermissionRuleBehavior,
        rules: &[zc_contracts::interfaces::permission_port::PermissionRuleValue],
    ) -> bool;
    /// The rules an approval of the call offers to remember.
    fn suggested_permission_updates(
        &self,
    ) -> Vec<zc_contracts::interfaces::permission_port::PermissionUpdate>;
}

/// A semantic input check that runs before hooks and permissions.
pub type ToolInputValidator =
    Arc<dyn Fn(&Value, &ToolInputValidationContext) -> ToolInputValidationResult + Send + Sync>;

/// Turns a handler's output into what the model reads.
pub type ToolModelContentFormatter = Arc<dyn Fn(&Value) -> ModelMessageContent + Send + Sync>;

/// The provider descriptor of the current turn's model (`resolveModelContract`).
pub type ToolModelContractResolver =
    Arc<dyn Fn(&ToolExecutionModelContext) -> ToolModelContract + Send + Sync>;

/// The timeout budget of one call (`resolveTimeoutBudgetMs`).
pub type ToolTimeoutBudgetResolver =
    Arc<dyn Fn(&Value, Option<&ToolExecutionModelContext>) -> Option<i64> + Send + Sync>;

/// What `resolveModelContract` returns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolModelContract {
    /// The description.
    pub description: Option<String>,
    /// The input schema.
    pub input_schema: Option<JsonSchema>,
}

/// The model context of a tool call (`ToolExecutionModelContext`): the model's capabilities that
/// shape the provider descriptor. Only PDF input support is read by the ported tools.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolExecutionModelContext {
    /// The model accepts PDF documents.
    pub supports_pdf: bool,
}

// -----------------------------------------------
// Tool Entry
// -----------------------------------------------

/// A registered tool.
#[derive(Clone)]
pub struct ToolEntry {
    /// The contract (`ToolEntry extends ToolContractDeclaration`).
    pub declaration: ToolContractDeclaration,
    /// Keeps a call's execution alive past its handler (`retainExecution`).
    pub retain_execution: Option<ToolExecutionRetainer>,
    /// Other names the tool answers to.
    pub aliases: Vec<String>,
    /// The protection kind of the model content (`modelContentProtection`,
    /// `ModelContentProtection["kind"]`).
    pub model_content_protection: Option<String>,
    /// A provider-visible character threshold for tools whose upstream contract budgets UTF-16
    /// characters rather than UTF-8 bytes.
    pub max_model_chars: Option<usize>,
    /// The content type of a result artifact (`resultArtifactContentType`).
    pub result_artifact_content_type: Option<String>,
    /// The registry metadata.
    pub metadata: ToolMetadata,
    /// The permission capability group (`permissionCapabilityGroup`).
    pub permission_capability_group: Option<PermissionCapabilityGroup>,
    /// The handler.
    pub handler: ToolHandler,
    /// The descriptor of the current turn's model.
    pub resolve_model_contract: Option<ToolModelContractResolver>,
    /// The semantic input check.
    pub validate_input: Option<ToolInputValidator>,
    /// Resolves the input before hooks and permissions (`resolveInput`).
    pub resolve_input: Option<ToolInputResolver>,
    /// Applies the user's adjustments to the input (`applyInputAdjustments`).
    pub apply_input_adjustments: Option<ToolInputAdjustmentApplier>,
    /// The model content of an output.
    pub format_model_content: Option<ToolModelContentFormatter>,
    /// The model content of a persisted output (`formatPersistedModelContent`).
    pub format_persisted_model_content: Option<ToolPersistedModelContentFormatter>,
    /// The timeout budget of a call.
    pub resolve_timeout_budget_ms: Option<ToolTimeoutBudgetResolver>,
    /// The permission capability of a call (`resolvePermissionCapability`).
    pub resolve_permission_capability: Option<ToolPermissionCapabilityResolver>,
    /// The tool's own reading of its permission rules (`resolvePermissionRulePolicy`).
    pub resolve_permission_rule_policy: Option<ToolPermissionRulePolicyResolver>,
    /// The last word of the tool on an `ask` decision (`prepareApproval`).
    pub prepare_approval: Option<ToolApprovalPreparer>,
    /// The runtime input schema (the zod schema).
    pub runtime_input_schema: Option<Schema>,
    /// The runtime output schema.
    pub runtime_output_schema: Option<Schema>,
}

impl std::fmt::Debug for ToolEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolEntry")
            .field("name", &self.metadata.name)
            .finish()
    }
}

/// The last word of a tool on an `ask` decision (`ToolApprovalGate`, returned by
/// `prepareApproval`): pass the call, or ask with an optional preview.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "gate")]
pub enum ToolApprovalGate {
    /// `{ gate: "proceed" }`
    #[serde(rename = "proceed")]
    Proceed,
    /// `{ gate: "ask"; display? }`
    #[serde(rename = "ask")]
    Ask {
        /// The preview shown with the question (boxed: it is large).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        display: Option<Box<ToolResultDisplayPayload>>,
    },
}

/// What `formatPersistedModelContent` reads (`ToolPersistedModelContentInput`).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolPersistedModelContentInput {
    /// The handler's output.
    pub output: Value,
    /// The preview text.
    pub content: String,
    /// Where the whole output was saved.
    pub persisted_path: String,
    /// UTF-8 bytes of the whole output.
    pub original_bytes: usize,
}

// -----------------------------------------------
// Execution Results
// -----------------------------------------------

/// Why a turn stops after a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolExecutionTurnControlReason {
    /// The automation create limit was reached.
    #[serde(rename = "automation_create_limit")]
    AutomationCreateLimit,
    /// The user denied leaving plan mode.
    #[serde(rename = "plan_exit_denied")]
    PlanExitDenied,
    /// A subagent finished terminally.
    #[serde(rename = "subagent_terminal")]
    SubagentTerminal,
}

/// A turn control attached to a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolExecutionTurnControl {
    /// Why.
    pub reason: ToolExecutionTurnControlReason,
    /// The turn stops after this result.
    pub stop_turn_after_result: bool,
}

/// The error of a failed call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolExecutionError {
    /// The error type (`CoreErrorType` string or error name).
    #[serde(rename = "type")]
    pub type_: String,
    /// The message.
    pub message: String,
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Where a denial's reason came from (plan or workflow feedback only; `createErrorResult`
    /// keeps the message unshortened for these).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_source: Option<PermissionBrokerReasonSource>,
    /// The stack of the thrown error (`stack`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
}

/// User input a result hands to the turn (`ToolExecutionFollowUpUserInput`): the runtime steers
/// it into the turn as a real user message before the next request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolExecutionFollowUpUserInput {
    /// The text.
    pub input: String,
    /// Where it came from.
    pub reason_source: PermissionBrokerReasonSource,
}

/// The result of one call.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolExecutionResult {
    /// The call.
    pub tool_call_id: String,
    /// The tool.
    pub tool_name: String,
    /// Whether it succeeded.
    pub success: bool,
    /// The handler's output (`null` on failure).
    pub output: Value,
    /// A turn control.
    pub turn_control: Option<ToolExecutionTurnControl>,
    /// User input the turn takes in after this result.
    pub follow_up_user_input: Option<ToolExecutionFollowUpUserInput>,
    /// What the user sees of the result (`display`).
    pub display: Option<ToolResultDisplayPayload>,
    /// What the model reads, when it is not derived from the output.
    pub model_content: Option<ModelMessageContent>,
    /// The read-file state recorded for the saved tool part (`readFileStateMetadata`).
    pub read_file_state_metadata: Option<PersistedReadFileStateMetadata>,
    /// What the model reads under the tool's result budget (`serialization`).
    pub serialization: Option<ToolResultSerialization>,
    /// The call's performance telemetry (`performance`).
    pub performance: Option<ToolExecutionTelemetry>,
    /// The error of a failed call.
    pub error: Option<ToolExecutionError>,
    /// Milliseconds the call took.
    pub duration_ms: i64,
    /// When it started (epoch ms).
    pub started_at: i64,
    /// When it ended (epoch ms).
    pub completed_at: i64,
}

/// What the model reads of a result under the tool's result budget (`ToolResultSerialization`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultSerialization {
    /// The serialized text.
    pub content: String,
    /// The content the model reads, when it is not the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_content: Option<ModelMessageContent>,
    /// UTF-8 bytes of the whole text.
    pub original_bytes: usize,
    /// The bytes that really go into the model request. For a protected CUA structured frame
    /// the serialized text renders an image block as a short placeholder while the real base64
    /// raster is sent as it is, so this is the serialized text's bytes plus the real media
    /// payload: cost and usage observation must not count the images short. This aggregate is
    /// the only public measured state.
    pub returned_bytes: usize,
    /// The model reads less than the whole text.
    pub truncated: bool,
    /// The budget's strategy.
    pub budget_strategy: ToolResultBudgetStrategy,
    /// The artifact holding the whole text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_path: Option<String>,
}

/// The results of one call's batch (`ToolBatchResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolBatchResult {
    /// The call.
    pub tool_call_id: String,
    /// The results.
    pub results: Vec<ToolExecutionResult>,
    /// Every result succeeded.
    pub all_succeeded: bool,
}

// -----------------------------------------------
// Executable Tool Call
// -----------------------------------------------

/// A tool call to execute.
#[derive(Debug, Clone, PartialEq)]
pub struct ExecutableToolCall {
    /// The wrapper the model called the tool through (`modelCallWrapper`).
    pub model_call_wrapper: Option<ModelCallWrapper>,
    /// The call id.
    pub id: String,
    /// The tool name.
    pub name: String,
    /// The input.
    pub input: Value,
}

// -----------------------------------------------
// Batch Events
// -----------------------------------------------

/// What a batch run reports while it runs (`ToolBatchEvent`).
#[derive(Debug, Clone)]
pub enum ToolBatchEvent {
    /// `{ type: "batch_start" }`: a parallel group starts.
    BatchStart {
        /// The group.
        parallel_group_index: usize,
        /// Its calls.
        tool_call_ids: Vec<String>,
    },
    /// `{ type: "batch_complete" }`: a parallel group ended.
    BatchComplete {
        /// The group.
        parallel_group_index: usize,
        /// Its results.
        results: Vec<ToolExecutionResult>,
    },
    /// `{ type: "tool_start" }`
    ToolStart {
        /// The call.
        tool_call_id: String,
    },
    /// `{ type: "tool_complete" }`
    ToolComplete {
        /// The call's result.
        result: Box<ToolExecutionResult>,
    },
    /// `{ type: "error" }`
    Error {
        /// The error.
        error: ToolError,
        /// The call, when the error belongs to one.
        tool_call_id: Option<String>,
    },
}

/// A [`ToolModelPort`] over a session model, for the tests of the tools that read
/// `context.model` as a `Model`.
#[cfg(test)]
pub(crate) mod test_model {
    use std::sync::Arc;

    use zc_contracts::model::index::{
        ModelId, ModelInputMessage, ModelProtocolError, ModelProviderId,
    };
    use zc_contracts::model::invocation_context::ModelInvocationContext;
    use zc_contracts::model::model::{
        Model, ModelEventStream, ModelOptionSpecs, ModelOptions, ModelProperties, ModelRequest,
        ModelResult,
    };
    use zc_rt::CancelToken;
    use zc_shared::model_selection::ModelSelection;

    use super::ToolModelPort;
    use crate::runtime::agent_runtime::test_support::TestRuntimeModel;

    /// The port of a test model `provider_id`/`model_id` (image and PDF input, no native web
    /// search).
    pub(crate) struct SessionModelPort(pub Arc<dyn Model>);

    impl SessionModelPort {
        pub(crate) fn new(provider_id: &str, model_id: &str) -> SessionModelPort {
            SessionModelPort(Arc::new(TestRuntimeModel::new(&ModelSelection {
                provider_id: provider_id.to_string(),
                model_id: model_id.to_string(),
                options: None,
            })))
        }

        /// The test model `p`/`m` with its properties changed by `change`.
        pub(crate) fn with_properties(change: impl FnOnce(&mut ModelProperties)) -> Self {
            let base = SessionModelPort::new("p", "m").0;
            let mut properties = *base.properties();
            change(&mut properties);
            SessionModelPort(Arc::new(PropertiesModel { base, properties }))
        }
    }

    /// A model that answers its own properties and delegates everything else.
    struct PropertiesModel {
        base: Arc<dyn Model>,
        properties: ModelProperties,
    }

    impl Model for PropertiesModel {
        fn provider_id(&self) -> &ModelProviderId {
            self.base.provider_id()
        }
        fn model_id(&self) -> &ModelId {
            self.base.model_id()
        }
        fn properties(&self) -> &ModelProperties {
            &self.properties
        }
        fn option_specs(&self) -> &ModelOptionSpecs {
            self.base.option_specs()
        }
        fn options(&self) -> &ModelOptions {
            self.base.options()
        }
        fn bind(&self, options: Option<ModelOptions>) -> Box<dyn Model> {
            self.base.bind(options)
        }
        fn generate_text(
            &self,
            request: &ModelRequest,
            invocation: &ModelInvocationContext,
        ) -> Result<ModelResult, ModelProtocolError> {
            self.base.generate_text(request, invocation)
        }
        fn stream_text(
            &self,
            request: &ModelRequest,
            invocation: &ModelInvocationContext,
        ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
            self.base.stream_text(request, invocation)
        }
    }

    impl ToolModelPort for SessionModelPort {
        fn model(&self) -> Option<Arc<dyn Model>> {
            Some(Arc::clone(&self.0))
        }
        fn max_output_tokens(&self) -> i64 {
            i64::try_from(self.0.option_specs().max_output_tokens.max).unwrap_or(i64::MAX)
        }
        fn generate_text(
            &self,
            _messages: &[ModelInputMessage],
            _max_output_tokens: i64,
            _cancel: &CancelToken,
        ) -> Result<String, String> {
            Err("the test model generates nothing".to_string())
        }
    }
}
