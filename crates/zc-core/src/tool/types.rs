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

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_contracts::errors::index::CoreError;
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::coordinator_response_port::CoordinatorResponsePort;
use zc_contracts::interfaces::execution_port::{ExecutionPort, ExecutionShellSelection};
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::permission_port::PermissionBrokerReasonSource;
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::interfaces::session_store_port::{MessageWithParts, SessionInfo};
use zc_contracts::interfaces::subagent_port::SubagentPort;
use zc_contracts::interfaces::topic_resource_port::TopicResourcePort;
use zc_contracts::model::index::{
    JsonSchema, ModelInputMessage, ModelMessageContent, ModelToolSideEffectScope,
};
use zc_contracts::skills::index::SkillPort;
use zc_contracts::tools::contract::ToolContractDeclaration;
use zc_contracts::tools::plan_mode::SessionModePort;
use zc_contracts::tools::todo::TodoItem;

use crate::tool::handlers::bash_background_lifecycle::BashBackgroundLifecycleExecutionPort;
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
pub trait ToolModelPort: Send + Sync {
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
    /// The call.
    pub tool_call_id: String,
    /// The trace.
    pub trace_id: String,
    /// The span of the call.
    pub span_id: Option<String>,
    /// The parent span.
    pub parent_span_id: Option<String>,
    /// Fires when the call is to stop (`abortSignal`).
    pub cancel: CancelToken,
    /// Publishes a session event while the call runs (`emitEvent`; Bash sends its output as
    /// `tool_call_progress` events through it).
    pub emit_event: Option<ToolEventEmitter>,
    /// Runs child processes.
    pub execution_port: Option<Arc<dyn ExecutionPort>>,
    /// The same port, when it can hand a Bash command to the background.
    pub bash_background_lifecycle: Option<Arc<dyn BashBackgroundLifecycleExecutionPort>>,
    /// The shell the Bash commands of the session run in, once it is chosen.
    pub bash_shell_selection: Option<ExecutionShellSelection>,
    /// Reads and writes files.
    pub file_system_port: Option<Arc<dyn FileSystemPort>>,
    /// What the session's tools have read.
    pub read_file_state: Option<Arc<Mutex<ReadFileStateMap>>>,
    /// Takes the read-file state a Read, Write or Edit records for its saved tool part
    /// (`recordReadFileStateMetadata`; the call runner keeps the last one for the result).
    /// `None`: nothing is recorded.
    pub record_read_file_state_metadata: Option<ReadFileStateMetadataRecorder>,
    /// The session's todo list (`sessionStore`).
    pub session_store: Option<Arc<dyn ToolSessionStore>>,
    /// The session's mode switch (`sessionModePort`: EnterPlanMode, ExitPlanMode).
    pub session_mode_port: Option<Arc<dyn SessionModePort>>,
    /// The network client (`httpClientPort`: WebFetch).
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    /// The session's model (`model`: WebFetch's prompt processing).
    pub model: Option<Arc<dyn ToolModelPort>>,
    /// The skills (`skillPort`: the Skill tool).
    pub skill_port: Option<Arc<dyn SkillPort>>,
    /// The child agents (`subagentPort`: SendMessage).
    pub subagent_port: Option<Arc<dyn SubagentPort>>,
    /// The parent of a subagent (`coordinatorResponsePort`: RespondToCoordinator).
    pub coordinator_response_port: Option<Arc<dyn CoordinatorResponsePort>>,
    /// The topic of the bot conversation the task came from (`topicResourcePort`:
    /// ReplyToChannel).
    pub topic_resource_port: Option<Arc<dyn TopicResourcePort>>,
    /// Changes the working directory of later calls.
    pub set_working_directory: Option<WorkingDirectorySetter>,
    /// The working directory.
    pub working_directory: String,
    /// The workspace root.
    pub workspace_root: String,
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
            tool_call_id: tool_call_id.into(),
            trace_id: String::new(),
            span_id: None,
            parent_span_id: None,
            cancel,
            emit_event: None,
            execution_port: None,
            bash_background_lifecycle: None,
            bash_shell_selection: None,
            file_system_port: None,
            read_file_state: None,
            record_read_file_state_metadata: None,
            session_store: None,
            session_mode_port: None,
            http_client_port: None,
            model: None,
            skill_port: None,
            subagent_port: None,
            coordinator_response_port: None,
            topic_resource_port: None,
            set_working_directory: None,
            working_directory: working_directory.into(),
            workspace_root: workspace_root.into(),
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
#[derive(Debug, Clone, Default)]
pub struct ToolInputValidationContext {}

/// `{ result: true } | ToolHandlerFailure`.
#[derive(Debug, Clone, PartialEq)]
pub enum ToolInputValidationResult {
    /// The input is acceptable.
    Valid,
    /// It is not.
    Invalid(ToolHandlerFailure),
}

/// A handler: blocking, cancelled through `context.cancel`.
pub type ToolHandler =
    Arc<dyn Fn(&Value, &ToolExecutionContext) -> Result<Value, ToolError> + Send + Sync>;

/// The error of a handler: the thrown `CoreError`, boxed (it is large, and every `Result` of
/// the tool path carries it).
pub type ToolError = Box<CoreError>;

/// `setWorkingDirectory`.
pub type WorkingDirectorySetter = Arc<dyn Fn(&str) + Send + Sync>;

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
    /// Other names the tool answers to.
    pub aliases: Vec<String>,
    /// A provider-visible character threshold for tools whose upstream contract budgets UTF-16
    /// characters rather than UTF-8 bytes.
    pub max_model_chars: Option<usize>,
    /// The registry metadata.
    pub metadata: ToolMetadata,
    /// The handler.
    pub handler: ToolHandler,
    /// The descriptor of the current turn's model.
    pub resolve_model_contract: Option<ToolModelContractResolver>,
    /// The semantic input check.
    pub validate_input: Option<ToolInputValidator>,
    /// The model content of an output.
    pub format_model_content: Option<ToolModelContentFormatter>,
    /// The timeout budget of a call.
    pub resolve_timeout_budget_ms: Option<ToolTimeoutBudgetResolver>,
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
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The error type (`CoreErrorType` string or error name).
    #[serde(rename = "type")]
    pub type_: String,
    /// The message.
    pub message: String,
    /// Where a denial's reason came from (plan or workflow feedback only; `createErrorResult`
    /// keeps the message unshortened for these).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_source: Option<PermissionBrokerReasonSource>,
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
    /// What the model reads, when it is not derived from the output.
    pub model_content: Option<ModelMessageContent>,
    /// The error of a failed call.
    pub error: Option<ToolExecutionError>,
    /// Milliseconds the call took.
    pub duration_ms: i64,
    /// When it started (epoch ms).
    pub started_at: i64,
    /// When it ended (epoch ms).
    pub completed_at: i64,
}

// -----------------------------------------------
// Executable Tool Call
// -----------------------------------------------

/// A tool call to execute.
#[derive(Debug, Clone, PartialEq)]
pub struct ExecutableToolCall {
    /// The call id.
    pub id: String,
    /// The tool name.
    pub name: String,
    /// The input.
    pub input: Value,
}
