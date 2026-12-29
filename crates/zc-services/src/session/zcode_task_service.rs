//! Port of `packages/services/src/session/zcodeTaskService.ts` (808 lines): the service of the
//! tasks. A screen and a remote controller reach the state of a task through it; the state of a
//! session is the agent's, and what is new belongs to the session service.
//!
//! Parameters the original writes in place have a struct named after their method, or stand one by
//! one where they are few. The pair of a path and an identity is [`ZCodeTaskWorkspace`], a task in
//! a workspace is [`ZCodeTaskRef`], a task whose workspace may be left open [`ZCodeTaskTarget`].
//!
//! OPTIONAL METHODS. The original marks 13 methods with a question mark. Each has a default body
//! that answers None, which says THIS SERVICE HAS NO SUCH METHOD and never that a call failed:
//! `list_grouped_task_view_structure`, `apply_grouped_task_view_order`, `create_task_group`,
//! `rename_task_group`, `update_task_group_color`, `delete_task_group`,
//! `read_bot_topic_summaries`, `invalidate_bot_topic_inputs`, `read_bot_topic_execution`,
//! `stop_bot_topic_execution`, `get_bot_group_task_block_reason`, `cancel_bot_group_input`,
//! `submit_bot_group_input`.
//!
//! CANCEL TOKENS. The original has no signal here. Every method that asks the agent's process or
//! another machine, or that scans many files, takes one: the last seven of the optional methods and
//! 33 others. Judged, not read, where a comment of the original does not say what a method asks.
//! The six methods of the groups take none, nor do these 22:
//! - the index of the tasks: `list_tasks`, `list_pinned_task_ids`, `list_pinned_tasks`,
//!   `list_deleted_task_ids`, `list_task_list`, `list_archived_tasks`, `delete_task`,
//!   `delete_archived_task`, `delete_archived_tasks`; judged: `get_task_meta`, `rename_task`,
//!   `set_task_pinned`, `set_task_unread`, `archive_task`, `unarchive_task`;
//! - memory: `list_active_task_ids`, `get_task_config_options`;
//! - one local file: `get_model_trajectory`; judged: `set_assistant_message_feedback`,
//!   `get_workspace_provider_config_file`, `get_task_native_session_log_file`,
//!   `get_task_session_file_path`.
//!
//! Differences:
//! - `input` and `output` of a tool's part keep null and absent apart, as the original's reader
//!   does (rows `part-tool-call-null` and `part-tool-call-least`).
//! - `attempt` and `durationMs` are numbers with their own digits, whole or not.
//! - The ids of an automation and of an off-peak task are plain data: no logic of those features
//!   comes with them.
//!
//! No Debug: every type but the plain enums, [`ZCodeModelTrajectoryUsage`],
//! [`ZCodeModelTrajectoryCallSource`], [`ZCodeArchivedTaskDeletionResult`] and
//! [`ZCodeTaskReadyOutcome`]. A prompt and a trajectory hold a conversation, an MCP server an
//! environment and headers, a model's execution an authorisation, an error what a provider wrote,
//! and a workspace's identity can hold the address of a host.
//!
//! Proven by the `trajectory` and `descriptor` rows of lanes/t26/task_service_probe.out: what the
//! original's own reader makes of invented logs (node 26.15.0; 24.14.0, which the original pins, is
//! not measured). The parameters, the other results and the trait are types only, proven by the
//! files that use them.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use zc_json::Maybe;
use zc_rpc::foundation::Event;
use zc_rt::CancelToken;
use zc_shared::bots::{BotGroupInputSource, ZCodeAutomationBotDeliveryTarget};
use zc_shared::channels::ServiceChannels;
use zc_shared::conversation_selection::ConversationSelectionText;
use zc_shared::errors::SharedError;
use zc_shared::mcp::ZCodeAgentMcpServer;
use zc_shared::model_execution::ModelExecution;
use zc_shared::model_selection::ModelSelection;
use zc_shared::zcode_protocol::index::{
    ZCodeSessionCompactResult, ZCodeSessionGoalAction, ZCodeSessionGoalResult,
    ZCodeTaskTokenUsageResult,
};
use zc_shared::zcode_protocol_legacy_types::ZCodePermissionResponse;
use zc_shared::zcode_protocol_v4::command::CommandAck;
use zc_shared::zcode_task_types::{
    ZCodeCancelTaskCommandResult, ZCodeCodexConnectivityCheckResult, ZCodeEnqueueTaskCommandResult,
    ZCodeError, ZCodeImportSessionsResult, ZCodeImportableSessionCandidate, ZCodeSwitchAgentResult,
    ZCodeSyncTaskSessionBindingResult, ZCodeTaskCreateResult, ZCodeTaskSnapshotBody,
    ZCodeTaskSnapshotRefContent, ZCodeTaskSnapshotToolCallsSlice, ZCodeWorkspaceEvent,
};
use zc_shared::zcode_task_types_core::{
    TraceId, ZCodeAssistantMessageFeedback, ZCodeBackgroundTurnAttribution, ZCodeConfigOption,
    ZCodePromptAttachment, ZCodeProvider, ZCodeSessionFile, ZCodeStreamEvent, ZCodeTaskClientMode,
    ZCodeTaskMeta, ZCodeTaskMode, ZCodeTaskSnapshot,
};

use super::session_mailbox::{SessionMessageDeliveryResult, SessionMessageSendRequested};
use super::zcode_task_list_types::{
    ZCodeGroupedTaskView, ZCodeGroupedTaskViewOrderInput, ZCodeGroupedTaskViewQuery,
    ZCodeGroupedTaskViewStructure, ZCodeTaskGroup, ZCodeTaskGroupColor,
};
pub use super::zcode_task_list_types::{
    ZCodeTaskListKind, ZCodeTaskListQuery, ZCodeTaskListResult, ZCodeTaskListSortBy,
    ZCodeTaskListWorkspaceScope, ZCodeWorkspaceEventSubscriptionParams,
};
use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub trait IZCodeTaskService: Send + Sync {
    // The grouped view, which the original keeps for old screens.

    fn list_grouped_task_view_structure(
        &self,
        _input: &ZCodeGroupedTaskViewQuery,
    ) -> Option<Result<ZCodeGroupedTaskViewStructure, SharedError>> {
        None
    }

    fn apply_grouped_task_view_order(
        &self,
        _input: &ZCodeGroupedTaskViewOrderInput,
    ) -> Option<Result<ZCodeGroupedTaskView, SharedError>> {
        None
    }

    fn create_task_group(
        &self,
        _workspace_scopes: Option<&[ZCodeTaskListWorkspaceScope]>,
    ) -> Option<Result<ZCodeTaskGroup, SharedError>> {
        None
    }

    fn rename_task_group(
        &self,
        _input: &ZCodeRenameTaskGroupInput,
    ) -> Option<Result<ZCodeTaskGroup, SharedError>> {
        None
    }

    fn update_task_group_color(
        &self,
        _input: &ZCodeUpdateTaskGroupColorInput,
    ) -> Option<Result<ZCodeTaskGroup, SharedError>> {
        None
    }

    fn delete_task_group(
        &self,
        _input: &ZCodeDeleteTaskGroupInput,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    // The life of the runtime.

    fn initialize(
        &self,
        workspace_path: &str,
        cancel: &CancelToken,
    ) -> Result<ZCodeTaskInitializeResult, SharedError>;

    /// Lets go of an idle session that was only made to be ready early.
    fn release_workspace_preparation(
        &self,
        workspace: &ZCodeTaskWorkspace,
        provider: Option<ZCodeProvider>,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    /// Whether Codex can reach its own host, asked before a draft is made ready.
    fn check_codex_connectivity(
        &self,
        cancel: &CancelToken,
    ) -> Result<ZCodeCodexConnectivityCheckResult, SharedError>;

    // Tasks and sessions.

    /// Makes a session and puts its task into the index.
    fn create_task(
        &self,
        params: &ZCodeCreateTaskParams,
        cancel: &CancelToken,
    ) -> Result<ZCodeTaskCreateResult, SharedError>;

    fn read_bot_topic_summaries(
        &self,
        _params: &ZCodeBotTopicParams,
        _cancel: &CancelToken,
    ) -> Option<Result<Vec<ZCodeBotTopicSummary>, SharedError>> {
        None
    }

    fn invalidate_bot_topic_inputs(
        &self,
        _params: &ZCodeBotTopicParams,
        _cancel: &CancelToken,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    /// The inner None: nothing runs in the topic.
    fn read_bot_topic_execution(
        &self,
        _params: &ZCodeBotTopicParams,
        _cancel: &CancelToken,
    ) -> Option<Result<Option<ZCodeBotTopicExecution>, SharedError>> {
        None
    }

    fn stop_bot_topic_execution(
        &self,
        _params: &ZCodeStopBotTopicExecutionParams,
        _cancel: &CancelToken,
    ) -> Option<Result<(), SharedError>> {
        None
    }

    /// Read from the agent's own snapshot. The inner None: the task is idle.
    fn get_bot_group_task_block_reason(
        &self,
        _params: &ZCodeBotTopicParams,
        _cancel: &CancelToken,
    ) -> Option<Result<Option<ZCodeBotGroupTaskBlockReason>, SharedError>> {
        None
    }

    fn cancel_bot_group_input(
        &self,
        _params: &ZCodeCancelBotGroupInputParams,
        _cancel: &CancelToken,
    ) -> Option<Result<CommandAck, SharedError>> {
        None
    }

    fn submit_bot_group_input(
        &self,
        _params: &ZCodeSubmitBotGroupInputParams,
        _cancel: &CancelToken,
    ) -> Option<Result<CommandAck, SharedError>> {
        None
    }

    /// Returns when the other side has taken the prompt, not when the turn has ended:
    /// `on_dynamic_task_ready` says that.
    fn send_prompt(
        &self,
        params: &ZCodeSendPromptParams,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn deliver_session_message(
        &self,
        request: &SessionMessageSendRequested,
        cancel: &CancelToken,
    ) -> Result<SessionMessageDeliveryResult, SharedError>;

    fn send_session_message_delivery_result(
        &self,
        result: &SessionMessageDeliveryResult,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    /// Gives a command to the host; the return says that the host which owns the task has it.
    fn enqueue_task_command(
        &self,
        params: &ZCodeEnqueueTaskCommandParams,
        cancel: &CancelToken,
    ) -> Result<ZCodeEnqueueTaskCommandResult, SharedError>;

    fn promote_task_command(
        &self,
        params: &ZCodePromoteTaskCommandParams,
        cancel: &CancelToken,
    ) -> Result<ZCodeEnqueueTaskCommandResult, SharedError>;

    fn cancel_task_command(
        &self,
        params: &ZCodeCancelTaskCommandParams,
        cancel: &CancelToken,
    ) -> Result<ZCodeCancelTaskCommandResult, SharedError>;

    fn stop_generation(
        &self,
        params: &ZCodeStopGenerationParams,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    /// The agent's own command `/compact`.
    fn compact_session(
        &self,
        params: &ZCodeCompactSessionParams,
        cancel: &CancelToken,
    ) -> Result<ZCodeSessionCompactResult, SharedError>;

    /// The agent's own command `/goal`, which is never sent as the text of a prompt.
    fn goal_session(
        &self,
        params: &ZCodeGoalSessionParams,
        cancel: &CancelToken,
    ) -> Result<ZCodeSessionGoalResult, SharedError>;

    fn respond_permission(
        &self,
        params: &ZCodeRespondPermissionParams,
        cancel: &CancelToken,
    ) -> Result<bool, SharedError>;

    fn respond_elicitation(
        &self,
        params: &ZCodeRespondElicitationParams,
        cancel: &CancelToken,
    ) -> Result<bool, SharedError>;

    /// Goes on with a task that stands, in the agent's process of its workspace, which is started
    /// if there is none.
    fn resume_task(
        &self,
        params: &ZCodeResumeTaskParams,
        cancel: &CancelToken,
    ) -> Result<ZCodeTaskMeta, SharedError>;

    fn list_tasks(&self, workspace: &ZCodeTaskWorkspace)
    -> Result<Vec<ZCodeTaskMeta>, SharedError>;

    /// The pinned tasks of every workspace.
    fn list_pinned_task_ids(&self) -> Result<Vec<String>, SharedError>;

    fn list_pinned_tasks(
        &self,
        workspace: &ZCodeTaskWorkspace,
    ) -> Result<Vec<ZCodeTaskMeta>, SharedError>;

    /// For whoever holds on to a session and must know that it was deleted.
    fn list_deleted_task_ids(
        &self,
        workspace: &ZCodeTaskWorkspace,
    ) -> Result<Vec<String>, SharedError>;

    /// The tasks that run now. The index cannot say it: it mirrors only how a task last ended.
    fn list_active_task_ids(
        &self,
        workspace: &ZCodeTaskWorkspace,
    ) -> Result<Vec<String>, SharedError>;

    /// Asks the index for the tasks of the named workspaces, for the search over all of them.
    fn list_task_list(
        &self,
        params: &ZCodeTaskListQuery,
    ) -> Result<ZCodeTaskListResult, SharedError>;

    fn list_archived_tasks(
        &self,
        workspace: &ZCodeTaskWorkspace,
    ) -> Result<Vec<ZCodeTaskMeta>, SharedError>;

    /// The saved snapshot of a task, for the first view of an old one.
    fn get_task_snapshot(
        &self,
        params: &ZCodeTaskSnapshotParams,
        cancel: &CancelToken,
    ) -> Result<Option<ZCodeTaskSnapshot>, SharedError>;

    /// The same with an etag: a caller that names the one it has is told when nothing changed.
    fn get_task_snapshot_with_etag(
        &self,
        params: &ZCodeTaskSnapshotParams,
        if_none_match: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<ZCodeTaskSnapshotWithEtagResult, SharedError>;

    /// The whole text of a message that the snapshot cut.
    fn get_task_snapshot_body(
        &self,
        task: &ZCodeTaskRef,
        ref_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<ZCodeTaskSnapshotBody>, SharedError>;

    /// The whole field of a tool or of a file change that the snapshot cut.
    fn get_task_snapshot_ref(
        &self,
        task: &ZCodeTaskRef,
        ref_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<ZCodeTaskSnapshotRefContent>, SharedError>;

    /// The tool calls of a message that the snapshot left out, by their places.
    fn get_task_snapshot_tool_calls_slice(
        &self,
        params: &ZCodeTaskSnapshotToolCallsSliceParams,
        cancel: &CancelToken,
    ) -> Result<Option<ZCodeTaskSnapshotToolCallsSlice>, SharedError>;

    /// A task without its messages and its file changes.
    fn get_task_meta(&self, task: &ZCodeTaskRef) -> Result<Option<ZCodeTaskMeta>, SharedError>;

    /// The options of a task that is active now; no workspace is made ready for them.
    fn get_task_config_options(&self, task_id: &str)
    -> Result<Vec<ZCodeConfigOption>, SharedError>;

    /// The model the session was given, as it was chosen: not guessed from a menu, not resolved,
    /// and nothing is written.
    fn get_task_model_selection(
        &self,
        task_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<ModelSelection>, SharedError>;

    /// Saves what a user thinks of an answer; no model is told.
    fn set_assistant_message_feedback(
        &self,
        params: &ZCodeAssistantMessageFeedbackParams,
    ) -> Result<ZCodeSessionFile, SharedError>;

    /// Completes a provider's own session until it covers the whole conversation of the task. The
    /// active provider stays.
    fn sync_task_session_binding(
        &self,
        params: &ZCodeSyncTaskSessionBindingParams,
        cancel: &CancelToken,
    ) -> Result<ZCodeSyncTaskSessionBindingResult, SharedError>;

    /// Changes the active provider of a task; claude, codex and gemini can be chosen.
    fn switch_agent(
        &self,
        task: &ZCodeTaskRef,
        provider: ZCodeProvider,
        cancel: &CancelToken,
    ) -> Result<ZCodeSwitchAgentResult, SharedError>;

    fn scan_importable_claude_sessions(
        &self,
        params: &ZCodeScanImportableClaudeSessionsParams,
        cancel: &CancelToken,
    ) -> Result<Vec<ZCodeImportableSessionCandidate>, SharedError>;

    fn import_claude_sessions(
        &self,
        params: &ZCodeImportClaudeSessionsParams,
        cancel: &CancelToken,
    ) -> Result<ZCodeImportSessionsResult, SharedError>;

    fn set_mode(
        &self,
        task_id: &str,
        mode: ZCodeTaskMode,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    /// Answers the whole list of options as it is afterwards.
    fn set_config_option(
        &self,
        params: &ZCodeSetConfigOptionParams,
        cancel: &CancelToken,
    ) -> Result<Vec<ZCodeConfigOption>, SharedError>;

    /// Answers the whole list of options as it is afterwards.
    fn set_model(
        &self,
        task_id: &str,
        trace_id: &TraceId,
        model_selection: &ModelSelection,
        cancel: &CancelToken,
    ) -> Result<Vec<ZCodeConfigOption>, SharedError>;

    /// For an automation: sets the model, the thinking and the mode together.
    fn set_automation_session_config(
        &self,
        params: &ZCodeSetAutomationSessionConfigParams,
        cancel: &CancelToken,
    ) -> Result<Vec<ZCodeConfigOption>, SharedError>;

    fn get_workspace_provider_config_file(
        &self,
        workspace: &ZCodeTaskWorkspace,
        provider: Option<ZCodeProvider>,
    ) -> Result<ZCodeWorkspaceProviderConfigFile, SharedError>;

    fn get_task_native_session_log_file(
        &self,
        task: &ZCodeTaskRef,
    ) -> Result<ZCodeTaskNativeSessionLogFile, SharedError>;

    /// The newest `limit` calls, 200 when None; the task's id is the session's id in the log.
    fn get_model_trajectory(
        &self,
        task_id: &str,
        limit: Option<u64>,
    ) -> Result<ZCodeModelTrajectory, SharedError>;

    /// All tokens a task has used, from the agent's own database.
    fn get_task_token_usage(
        &self,
        task: &ZCodeTaskRef,
        cancel: &CancelToken,
    ) -> Result<ZCodeTaskTokenUsageResult, SharedError>;

    fn get_task_session_file_path(
        &self,
        task: &ZCodeTaskRef,
    ) -> Result<ZCodeTaskSessionFilePath, SharedError>;

    /// Starts the shared process of a workspace again, so that it reads its environment anew.
    fn restart_workspace_process(
        &self,
        params: &ZCodeRestartWorkspaceProcessParams,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    /// Takes a task out of the lists; the content of its session stays.
    fn delete_task(&self, task: &ZCodeTaskRef) -> Result<(), SharedError>;

    /// Deletes a task only if it is archived at the moment of the write; false when it was
    /// restored, deleted before or never there. The content of its session stays.
    fn delete_archived_task(&self, task: &ZCodeTaskRef) -> Result<bool, SharedError>;

    /// The same for many tasks, one by one; the lists are told once, at the end.
    fn delete_archived_tasks(
        &self,
        workspace: &ZCodeTaskWorkspace,
        task_ids: &[String],
    ) -> Result<ZCodeArchivedTaskDeletionResult, SharedError>;

    fn rename_task(&self, task: &ZCodeTaskRef, title: &str) -> Result<ZCodeTaskMeta, SharedError>;

    fn set_task_pinned(
        &self,
        task: &ZCodeTaskRef,
        pinned: bool,
    ) -> Result<ZCodeTaskMeta, SharedError>;

    fn set_task_unread(
        &self,
        params: &ZCodeSetTaskUnreadParams,
    ) -> Result<ZCodeTaskMeta, SharedError>;

    fn archive_task(&self, task: &ZCodeTaskRef) -> Result<ZCodeTaskMeta, SharedError>;

    fn unarchive_task(&self, task: &ZCodeTaskRef) -> Result<ZCodeTaskMeta, SharedError>;

    /// A new, empty task with the settings of another one, for a prompt that is written anew.
    fn branch_task_from_prompt(
        &self,
        workspace: &ZCodeTaskWorkspace,
        source_task_id: &str,
        cancel: &CancelToken,
    ) -> Result<ZCodeTaskCreateResult, SharedError>;

    // Events.

    fn on_dynamic_stream_event(&self, task_id: &str) -> Event<ZCodeStreamEvent>;

    /// The end of a task's turns, whether or not a screen shows the task.
    fn on_dynamic_task_terminal_outcome(&self, task_id: &str) -> Event<ZCodeTaskTerminalOutcome>;

    /// The moment a task takes input again. A host that ends a runtime waits for it, so that no
    /// agent is stopped at work.
    fn on_dynamic_task_ready(&self, task_id: &str) -> Event<ZCodeTaskReadyOutcome>;

    /// The events of a task in one workspace: the same id can stand in two.
    fn on_dynamic_task_event(&self, params: &ZCodeTaskEventParams) -> Event<ZCodeStreamEvent>;

    /// What a workspace tells before it has a task: commands and options an agent sends early.
    fn on_dynamic_workspace_event(
        &self,
        workspace: &ZCodeWorkspaceEventSource,
    ) -> Event<ZCodeWorkspaceEvent>;

    fn on_error(&self) -> Event<ZCodeError>;
}

pub const I_ZCODE_TASK_SERVICE: ServiceDescriptor<dyn IZCodeTaskService> =
    create_service_descriptor(ServiceChannels::ZCodeTask.as_str());

/// A workspace: where it lies, and which one it is when the path alone does not say it.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeTaskWorkspace {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
}

/// A task in its workspace.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeTaskRef {
    pub task_id: String,
    pub workspace: ZCodeTaskWorkspace,
}

/// A task whose workspace the caller may leave open.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeTaskTarget {
    pub task_id: String,
    pub workspace_path: Option<String>,
    pub workspace_identity: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeRenameTaskGroupInput {
    pub group_id: String,
    pub title: String,
    pub workspace_scopes: Vec<ZCodeTaskListWorkspaceScope>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeUpdateTaskGroupColorInput {
    pub group_id: String,
    pub color: ZCodeTaskGroupColor,
    pub workspace_scopes: Vec<ZCodeTaskListWorkspaceScope>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeDeleteTaskGroupInput {
    pub group_id: String,
    pub workspace_scopes: Vec<ZCodeTaskListWorkspaceScope>,
}

/// Whether the agent's runtime can be used.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeTaskInitializeResult {
    pub available: bool,
    pub version: Option<String>,
}

/// How long a permission given in the new session holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeTaskPermissionScope {
    Session,
}

#[derive(Clone, PartialEq)]
pub struct ZCodeCreateTaskParams {
    /// The original keeps a project that is null apart from one that is not named.
    pub project_id: Maybe<String>,
    pub additional_directories: Option<Vec<String>>,
    pub workspace: ZCodeTaskWorkspace,
    pub provider: Option<ZCodeProvider>,
    pub mode: Option<ZCodeTaskMode>,
    /// The model that was chosen, in its one form; `model` and `thought_level` are its old parts.
    pub model_selection: Option<ModelSelection>,
    /// Deprecated: only for callers that were not moved to `model_selection`.
    pub model: Option<String>,
    /// Deprecated: only for callers that were not moved to `model_selection`.
    pub thought_level: Option<String>,
    pub forked_from_task_id: Option<String>,
    pub mcp_servers: Option<Vec<ZCodeAgentMcpServer>>,
    /// The automation that started the task; the index of the tasks keeps it.
    pub automation_id: Option<String>,
    /// The off-peak task that started the task; the index of the tasks keeps it.
    pub off_peak_task_id: Option<String>,
    /// For a caller without a screen, which makes an empty session and sends at once: the session's
    /// own row is then saved before the ledger of its input refers to it.
    pub defer_persistence_until_first_prompt: Option<bool>,
    /// A bot or a host makes a draft by protocol 4 first, then sets it up and sends.
    pub v4_create: Option<bool>,
    pub permission_scope: Option<ZCodeTaskPermissionScope>,
}

/// A bot's topic: a task, perhaps on another machine.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeBotTopicParams {
    pub task: ZCodeTaskRef,
    pub remote_session_id: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeBotTopicSummary {
    pub checkpoint: String,
    pub text: String,
}

/// What runs in a topic now, and the command that started it.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeBotTopicExecution {
    pub execution_id: String,
    pub source_command_id: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeStopBotTopicExecutionParams {
    pub topic: ZCodeBotTopicParams,
    pub execution_id: String,
}

/// Why a group cannot change its task now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeBotGroupTaskBlockReason {
    Running,
    Queued,
    Interaction,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeCancelBotGroupInputParams {
    pub task: ZCodeTaskTarget,
    pub remote_session_id: Option<String>,
    pub command_id: String,
    pub source_command_id: String,
    pub actor_id: String,
    pub owner_id: String,
    pub bot_id: String,
    pub chat_id: String,
}

#[derive(Clone, PartialEq)]
pub struct ZCodeSubmitBotGroupInputParams {
    pub task: ZCodeTaskTarget,
    pub remote_session_id: Option<String>,
    pub command_id: String,
    pub content: String,
    pub conversation_quotes: Option<Vec<ConversationSelectionText>>,
    pub attachments: Option<Vec<ZCodePromptAttachment>>,
    pub source: BotGroupInputSource,
}

#[derive(Clone, PartialEq)]
pub struct ZCodeSendPromptParams {
    pub task_id: String,
    pub remote_session_id: Option<String>,
    pub trace_id: TraceId,
    pub query_id: Option<String>,
    pub message_id: Option<String>,
    pub content: String,
    pub attachments: Option<Vec<ZCodePromptAttachment>>,
    pub client_id: Option<String>,
    pub client_label: Option<String>,
    pub client_mode: Option<ZCodeTaskClientMode>,
    /// Tools hidden in this turn, beside those the session or its automation hides.
    pub tool_denylist: Option<Vec<String>>,
    /// Where the answer to a bot's turn goes. The bots' service sets it; no model can.
    pub bot_delivery_target: Option<ZCodeAutomationBotDeliveryTarget>,
    pub model_selection: Option<ModelSelection>,
    /// The bounds and the authorisation of this one execution. Taken only by a start that finds the
    /// session idle; it never enters the queue.
    pub model_execution: Option<ModelExecution>,
    pub attribution: ZCodeBackgroundTurnAttribution,
}

/// What a command of a task does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeTaskCommandType {
    SendPrompt,
}

#[derive(Clone, PartialEq)]
pub struct ZCodeEnqueueTaskCommandParams {
    pub task: ZCodeTaskRef,
    pub command_id: String,
    pub trace_id: TraceId,
    pub query_id: Option<String>,
    pub type_: ZCodeTaskCommandType,
    pub content: String,
    pub attachments: Option<Vec<ZCodePromptAttachment>>,
    pub client_id: Option<String>,
    pub client_label: Option<String>,
    /// Kept through the host's queue, where the command may wait.
    pub automation_id: Option<String>,
    pub owner_run_id: Option<TraceId>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodePromoteTaskCommandParams {
    pub task: ZCodeTaskRef,
    pub command_id: String,
    pub owner_run_id: TraceId,
    pub client_mode: ZCodeTaskClientMode,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeCancelTaskCommandParams {
    pub task: ZCodeTaskRef,
    pub command_id: String,
    pub owner_run_id: Option<TraceId>,
    pub client_mode: ZCodeTaskClientMode,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeStopGenerationParams {
    pub task: ZCodeTaskTarget,
    pub run_id: Option<TraceId>,
    /// The execution the caller saw at work, so that a stop that comes late ends no newer turn.
    pub expected_foreground_execution_id: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeCompactSessionParams {
    pub task: ZCodeTaskTarget,
    pub input_id: Option<String>,
    pub instructions: Option<String>,
    pub expected_revision: Option<u64>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeGoalSessionParams {
    pub task: ZCodeTaskTarget,
    pub input_id: Option<String>,
    pub action: ZCodeSessionGoalAction,
    pub objective: Option<String>,
    pub expected_revision: Option<u64>,
}

#[derive(Clone, PartialEq)]
pub struct ZCodeRespondPermissionParams {
    pub task: ZCodeTaskTarget,
    pub run_id: Option<TraceId>,
    pub request_id: String,
    pub option_id: String,
    pub response: ZCodePermissionResponse,
}

/// What a user did with a question of the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeElicitationAction {
    Accept,
    Decline,
    Cancel,
}

#[derive(Clone, PartialEq)]
pub struct ZCodeRespondElicitationParams {
    pub task: ZCodeTaskTarget,
    pub run_id: Option<TraceId>,
    pub request_id: String,
    pub action: ZCodeElicitationAction,
    pub content: Option<Map<String, Value>>,
    pub client_mode: Option<ZCodeTaskClientMode>,
}

#[derive(Clone, PartialEq)]
pub struct ZCodeResumeTaskParams {
    pub task: ZCodeTaskRef,
    pub additional_directories: Option<Vec<String>>,
    pub mode: Option<ZCodeTaskMode>,
    pub model: Option<String>,
    pub thought_level: Option<String>,
    /// Keeps the tools of an automation apart when it goes on in a task that stands.
    pub automation_id: Option<String>,
    /// Written now for a session that was made before its off-peak task; a new one has it already.
    pub off_peak_task_id: Option<String>,
    pub mcp_servers: Option<Vec<ZCodeAgentMcpServer>>,
}

/// Which model a snapshot of a task that is resumed names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeResumeModelPolicy {
    TaskIndex,
    UiResolvedOnly,
}

/// The parameters of `get_task_snapshot` and of `get_task_snapshot_with_etag`.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeTaskSnapshotParams {
    pub task: ZCodeTaskRef,
    pub message_limit: Option<u64>,
    pub byte_budget: Option<u64>,
    pub tool_limit: Option<u64>,
    pub client_mode: Option<ZCodeTaskClientMode>,
    pub resume_model_policy: Option<ZCodeResumeModelPolicy>,
    pub model: Option<String>,
    pub thought_level: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeTaskSnapshotToolCallsSliceParams {
    pub task: ZCodeTaskRef,
    pub message_index: u64,
    pub start_tool_index: u64,
    pub limit: u64,
}

#[derive(Clone, PartialEq)]
pub struct ZCodeAssistantMessageFeedbackParams {
    pub task: ZCodeTaskRef,
    pub turn_index: u64,
    /// None takes the feedback back.
    pub feedback: Option<ZCodeAssistantMessageFeedback>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeSyncTaskSessionBindingParams {
    pub task: ZCodeTaskRef,
    pub provider: ZCodeProvider,
    pub validate: Option<bool>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeScanImportableClaudeSessionsParams {
    pub workspace_path: Option<String>,
    pub workspace_identity: Option<String>,
    /// Milliseconds since the epoch.
    pub modified_since: Option<i64>,
    pub limit: Option<u64>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeImportClaudeSessionsParams {
    /// None imports each session into the workspace it came from.
    pub workspace_path: Option<String>,
    pub workspace_identity: Option<String>,
    pub session_ids: Vec<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeSetConfigOptionParams {
    pub task_id: String,
    pub trace_id: TraceId,
    pub config_id: String,
    pub value: String,
}

#[derive(Clone, PartialEq)]
pub struct ZCodeSetAutomationSessionConfigParams {
    pub task_id: String,
    pub trace_id: TraceId,
    pub model_selection: ModelSelection,
    pub thought_level: Option<String>,
    pub mode: Option<ZCodeTaskMode>,
}

/// The main configuration file of a provider in a workspace.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeWorkspaceProviderConfigFile {
    pub provider: ZCodeProvider,
    pub path: String,
    pub exists: bool,
}

/// The log file of a task's own session, where its provider writes one.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeTaskNativeSessionLogFile {
    pub provider: Option<ZCodeProvider>,
    pub path: Option<String>,
    pub exists: bool,
}

/// The file of a task's saved snapshot.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeTaskSessionFilePath {
    pub path: String,
    pub exists: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeRestartWorkspaceProcessParams {
    pub workspace: ZCodeTaskWorkspace,
    pub provider: Option<ZCodeProvider>,
    /// The task to go on with as soon as the process runs again.
    pub resume_task_id: Option<String>,
    pub bump_runtime_epoch: Option<bool>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeSetTaskUnreadParams {
    pub task: ZCodeTaskRef,
    pub unread: bool,
    /// Clears the mark only if it is still this one; None writes in any case.
    pub expected_unread_at: Option<i64>,
}

/// Which events of a task a subscriber wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeTaskEventDeliveryKind {
    Continuous,
    BotChannelContinuous,
    Replayable,
    Mixed,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeTaskEventParams {
    pub task: ZCodeTaskRef,
    pub client_id: Option<String>,
    pub delivery_kind: Option<ZCodeTaskEventDeliveryKind>,
}

/// Which workspace's events are wanted: a path alone, or the full parameters.
#[derive(Clone, PartialEq, Eq)]
pub enum ZCodeWorkspaceEventSource {
    Path(String),
    Subscription(ZCodeWorkspaceEventSubscriptionParams),
}

#[derive(Clone, PartialEq)]
pub struct ZCodeTaskSnapshotWithEtagResult {
    pub snapshot: Option<ZCodeTaskSnapshot>,
    pub etag: Option<String>,
    pub not_modified: Option<bool>,
}

/// What became of the archived tasks of one workspace that were to be deleted: each of them stands
/// in exactly one of the three lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZCodeArchivedTaskDeletionResult {
    pub deleted_task_ids: Vec<String>,
    pub skipped_task_ids: Vec<String>,
    pub failed_task_ids: Vec<String>,
}

/// How a turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeTaskTerminalOutcomeKind {
    Succeeded,
    Failed,
    Stopped,
}

/// The end of one turn of a task, for whoever started it in the background and writes it down.
#[derive(Clone, PartialEq, Eq)]
pub struct ZCodeTaskTerminalOutcome {
    pub task_id: String,
    /// The turn, the trace id of its `send_prompt`.
    pub input_id: Option<String>,
    pub outcome: ZCodeTaskTerminalOutcomeKind,
    /// What failed.
    pub error: Option<String>,
}

/// Why a session takes input again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeTaskReadyReason {
    PromptCompleted,
    PromptFailed,
}

/// A turn is closed for good, and the session can take the next input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeTaskReadyOutcome {
    pub task_id: String,
    pub reason: ZCodeTaskReadyReason,
}

/// A piece of a message's content in a request to a model.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum ZCodeModelTrajectoryContentPart {
    Text {
        text: String,
    },
    Reasoning {
        text: String,
    },
    ToolCall {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_call_id: Option<String>,
        tool_name: String,
        #[serde(default, skip_serializing_if = "Maybe::is_absent")]
        input: Maybe<Value>,
    },
    ToolResult {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_call_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_name: Option<String>,
        #[serde(default, skip_serializing_if = "Maybe::is_absent")]
        output: Maybe<Value>,
    },
    Image {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_type: Option<String>,
    },
    /// Any other structure, as it stands.
    Unknown {
        raw: Value,
    },
}

/// One message of a conversation; the role is system, user, assistant or tool.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelTrajectoryMessage {
    pub role: String,
    pub parts: Vec<ZCodeModelTrajectoryContentPart>,
}

/// The tokens a call used, brought into one form.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelTrajectoryUsage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<u64>,
}

/// Who asked the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeModelTrajectoryCallSourceKind {
    Main,
    Sidecar,
    Subagent,
    Compact,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelTrajectoryCallSource {
    pub kind: ZCodeModelTrajectoryCallSourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_source: Option<String>,
}

/// The model of a call (`model` of the original's record).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelTrajectoryModel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// What a call sent (`request` of the original's record): the whole context, which grows from turn
/// to turn.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelTrajectoryRequest {
    pub messages: Vec<ZCodeModelTrajectoryMessage>,
    pub tool_names: Vec<String>,
}

/// What a call brought anew (`response` of the original's record).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelTrajectoryResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_text: Option<String>,
    pub tool_calls: Vec<ZCodeModelTrajectoryContentPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ZCodeModelTrajectoryUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
}

/// The error a call ended in (`error` of the original's record).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelTrajectoryError {
    pub name: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
}

/// One call of a model, one record of the log of the model's input and output.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelTrajectoryRecord {
    pub request_id: String,
    pub attempt: Number,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_source: Option<ZCodeModelTrajectoryCallSource>,
    pub model: ZCodeModelTrajectoryModel,
    pub request: ZCodeModelTrajectoryRequest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<ZCodeModelTrajectoryResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ZCodeModelTrajectoryError>,
}

/// Every call of a model that a task made, in the order of time.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelTrajectory {
    pub task_id: String,
    /// Whether the runtime can read such a log at all; only this program's own agent writes one.
    pub available: bool,
    pub records: Vec<ZCodeModelTrajectoryRecord>,
    /// The absolute paths of the files that were read, for whoever looks for a fault.
    pub source_files: Vec<String>,
    /// Whether only the newest records are here, because there were too many.
    pub truncated: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{I_ZCODE_TASK_SERVICE, ZCodeModelTrajectory};

    const RECORD: &str = include_str!("../../../../lanes/t26/task_service_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == kind)
            .collect();
        assert!(!rows.is_empty(), "no row of the kind {kind}");
        rows
    }

    #[test]
    fn the_descriptor_names_the_originals_channel() {
        for row in rows("descriptor") {
            assert_eq!(
                row["descriptor"]["channelName"],
                I_ZCODE_TASK_SERVICE.channel_name
            );
        }
    }

    #[test]
    fn a_trajectory_is_read_and_written_as_the_original_writes_it() {
        let mut failed = Vec::new();
        for row in rows("trajectory") {
            let same = serde_json::from_value::<ZCodeModelTrajectory>(row["result"].clone())
                .and_then(serde_json::to_value)
                .is_ok_and(|written| written == row["result"]);
            if !same {
                failed.push(row["form"].to_string());
            }
        }
        assert!(failed.is_empty(), "{} rows: {failed:?}", failed.len());
    }
}
