//! Port of `apps/zcode-cli/packages/cli/src/command-center/types.ts` (332 lines): the application
//! the slash commands act on and what the command center itself is given.
//!
//! Differences from the TypeScript:
//! - An optional method is an `Option` of a function: every handler asks whether it is there and
//!   says "not available in this client" when it is not, so absence is part of the contract.
//! - A promise is a `Result` whose error is the message of the thrown error.
//! - Banned by the owner, so absent: the types and dependencies of the vendor's account service
//!   (`CommandCenterLogin*`, `CommandCenterBigmodelLogin*`, `CommandCenterApiKey*`,
//!   `CommandCenterLogoutResult`, `login`, `loginBigmodel`, `configureApiKey`, `logout`) and
//!   `hasSelectableModels`, whose only use is the question whether a login is required.

use std::collections::HashSet;
use std::sync::Arc;

use zc_contracts::config::index::{SupportedLocale, UiLocale, UiThemePreference};
use zc_contracts::events::session_events::DynamicWorkflowRunProgressPayload;
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunResumeResult, DynamicWorkflowRunSessionSummary,
};
use zc_contracts::interfaces::session_port::{BackgroundTaskCancelResult, CollaborationMode};
use zc_contracts::plugins::index::{PluginLoadOutcome, PluginMetadata};
use zc_contracts::workflow::index::WorkflowRunSnapshot;
use zc_json::Maybe;
use zc_rt::CancelToken;
use zc_shared::dynamic_workflow_feature::DynamicWorkflowMode;
use zc_shared::model_selection::ModelSelection;
use zc_shared::zcode_protocol::index::ZCodeModelOption;
use zc_tui::types::{
    TuiPrompt, TuiPromptInput, TuiReadSubagentTranscript, TuiReadSubagents, TuiRestoredMessage,
    TuiSendInputOptions, TuiSendInputResult, TuiSessionEventSink, TuiSubmitPromptOptions,
    TuiSubmitPromptResult,
};

use crate::command_center::utils::TimeValue;
use crate::command_center_custom::{
    CommandCenterCustomCommandContent, CommandCenterCustomCommandListOutcome,
};

/// `TuiSubmitOptions`.
pub type TuiSubmitOptions = TuiSubmitPromptOptions;
/// `CommandCenterMode`. The five switchable ones are the values
/// [`crate::command_center::modes::switchable_command_center_mode`] answers.
pub type CommandCenterMode = CollaborationMode;
/// `CommandCenterModelOption`.
pub type CommandCenterModelOption = ZCodeModelOption;
/// `CommandCenterPluginListOutcome`.
pub type CommandCenterPluginListOutcome = PluginLoadOutcome;

/// A function of the application or of the dependencies.
pub type Call<I, O> = Arc<dyn Fn(I) -> Result<O, String> + Send + Sync>;
/// A function without a parameter.
pub type Ask<O> = Arc<dyn Fn() -> Result<O, String> + Send + Sync>;
/// `loadCustomCommand(name)`.
pub type LoadCommand =
    Arc<dyn Fn(&str) -> Result<CommandCenterCustomCommandContent, String> + Send + Sync>;
/// A synchronous getter, which cannot fail.
pub type Read<O> = Arc<dyn Fn() -> O + Send + Sync>;

/// `Date | number | string`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandCenterTime {
    /// Milliseconds since the epoch.
    Ms(i64),
    /// A date text.
    Text(String),
}

impl CommandCenterTime {
    /// The parameter of `formatTime`.
    pub fn value(&self) -> TimeValue<'_> {
        match self {
            CommandCenterTime::Ms(ms) => TimeValue::Ms(*ms),
            CommandCenterTime::Text(text) => TimeValue::Text(text),
        }
    }
}

/// `CommandCenterLocaleResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCenterLocaleResult {
    /// `configPath`.
    pub config_path: Option<String>,
    /// `locale`: the effective one.
    pub locale: SupportedLocale,
    /// `previousLocale`.
    pub previous_locale: Option<SupportedLocale>,
    /// `requestedLocale`.
    pub requested_locale: UiLocale,
}

/// `CommandCenterMcpStatus`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCenterMcpStatus {
    /// `error`.
    pub error: Option<String>,
    /// `status`: `connecting`, `connected`, `disabled`, `disconnected`, `failed`, `untrusted`.
    pub status: String,
    /// `toolCount`.
    pub tool_count: i64,
    /// `transport`: `stdio`, `http`, `sse`.
    pub transport: String,
    /// `updatedAt`.
    pub updated_at: String,
}

/// `CommandCenterPluginSetResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandCenterPluginSetResult {
    /// `enabled`.
    pub enabled: bool,
    /// `path`.
    pub path: String,
    /// `plugin`.
    pub plugin: PluginMetadata,
}

/// `removed` of `CommandCenterPluginUninstallResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCenterRemovedPlugin {
    /// `id`.
    pub id: String,
    /// `name`.
    pub name: String,
}

/// `CommandCenterPluginUninstallResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCenterPluginUninstallResult {
    /// `removed`: `None` when the plugin was not installed.
    pub removed: Option<CommandCenterRemovedPlugin>,
}

/// `CommandCenterSkill`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandCenterSkill {
    /// `description`.
    pub description: String,
    /// `name`.
    pub name: String,
    /// `path`.
    pub path: String,
    /// `pluginName`.
    pub plugin_name: Option<String>,
    /// `qualifiedName`.
    pub qualified_name: Option<String>,
    /// `scope`.
    pub scope: String,
    /// `source`.
    pub source: String,
    /// `whenToUse`.
    pub when_to_use: Option<String>,
}

/// `CommandCenterSkillListOutcome`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandCenterSkillListOutcome {
    /// `skills`.
    pub skills: Vec<CommandCenterSkill>,
    /// `totalDiscovered`.
    pub total_discovered: i64,
}

/// `CommandCenterExpertWorkflowResult`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CommandCenterExpertWorkflowResult {
    /// `reportPath`.
    pub report_path: Option<String>,
    /// `response`.
    pub response: String,
    /// `runId`.
    pub run_id: Option<String>,
    /// `snapshot`.
    pub snapshot: Option<WorkflowRunSnapshot>,
    /// `status`.
    pub status: Option<String>,
    /// `traceId`.
    pub trace_id: Option<String>,
}

/// `CommandCenterForkResult`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CommandCenterForkResult {
    /// `copiedMessageCount`.
    pub copied_message_count: Option<i64>,
    /// `forkedSessionId`.
    pub forked_session_id: String,
    /// `response`.
    pub response: String,
    /// `restoredFileCount`.
    pub restored_file_count: Option<i64>,
    /// `restoredFiles`.
    pub restored_files: Option<Vec<serde_json::Value>>,
}

/// `CommandCenterCheckpoint`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCenterCheckpoint {
    /// `checkpointId`.
    pub checkpoint_id: String,
    /// `compactBoundaryId`.
    pub compact_boundary_id: Option<String>,
    /// `coveredByCompact`.
    pub covered_by_compact: Option<bool>,
    /// `createdAt`.
    pub created_at: CommandCenterTime,
    /// `fileCount`.
    pub file_count: Option<i64>,
    /// `messageId`.
    pub message_id: String,
    /// `preview`.
    pub preview: Option<String>,
    /// `scope`.
    pub scope: String,
}

/// `CommandCenterSession`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCenterSession {
    /// `directory`.
    pub directory: String,
    /// `id`.
    pub id: String,
    /// `parentId`.
    pub parent_id: Option<String>,
    /// `title`.
    pub title: String,
    /// `updatedAt`.
    pub updated_at: CommandCenterTime,
}

/// `CommandCenterTargetStatus`.
pub type CommandCenterTargetStatus = zc_contracts::tools::target::GoalStatus;

/// `CommandCenterTarget`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCenterTarget {
    /// `objective`.
    pub objective: String,
    /// `sessionID`.
    pub session_id: String,
    /// `status`.
    pub status: CommandCenterTargetStatus,
    /// `summaryTitle`.
    pub summary_title: Maybe<String>,
    /// `targetID`.
    pub target_id: String,
    /// `tokenBudget`.
    pub token_budget: Maybe<i64>,
    /// `tokensUsed`.
    pub tokens_used: Option<i64>,
    /// `timeUsedSeconds`.
    pub time_used_seconds: Option<i64>,
    /// `time.created`.
    pub created: i64,
    /// `time.updated`.
    pub updated: i64,
}

/// The parameter of `setTarget`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCenterSetTarget {
    /// `objective`.
    pub objective: String,
    /// `status`.
    pub status: Option<CommandCenterTargetStatus>,
    /// `tokenBudget`.
    pub token_budget: Maybe<i64>,
}

/// `{ abortSignal?, onEvent? }`, with the `runId?` the expert workflow functions also take.
#[derive(Clone, Default)]
pub struct CommandCenterRunOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `onEvent`.
    pub on_event: Option<TuiSessionEventSink>,
    /// `runId`.
    pub run_id: Option<String>,
}

/// What `resume` of the application answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandCenterResumeResult {
    /// `appliedMessageCount`.
    pub applied_message_count: i64,
    /// `directory`.
    pub directory: String,
    /// `interruptedToolCount`.
    pub interrupted_tool_count: i64,
    /// `messageCount`.
    pub message_count: i64,
    /// `partCount`.
    pub part_count: i64,
    /// `traceId`.
    pub trace_id: Option<String>,
}

/// What `setModel` answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandCenterSetModelResult {
    /// `model`.
    pub model: String,
    /// `previousModel`.
    pub previous_model: Option<String>,
    /// `thoughtLevel`.
    pub thought_level: Option<String>,
}

/// What `setThoughtLevel` answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandCenterSetThoughtLevelResult {
    /// `previousThoughtLevel`.
    pub previous_thought_level: Option<String>,
    /// `thoughtLevel`.
    pub thought_level: String,
}

/// `submitPrompt(prompt, options)`.
pub type SubmitPrompt = Arc<
    dyn Fn(&TuiPromptInput, &TuiSubmitOptions) -> Result<TuiSubmitPromptResult, String>
        + Send
        + Sync,
>;
/// `sendInput(input, options)`.
pub type SendInput = Arc<
    dyn Fn(&TuiPromptInput, &TuiSendInputOptions) -> Result<TuiSendInputResult, String>
        + Send
        + Sync,
>;

/// `CommandCenterApp`.
#[derive(Clone)]
pub struct CommandCenterApp {
    /// `sessionId`.
    pub session_id: String,
    /// `traceId`.
    pub trace_id: String,
    /// `getMode`.
    pub get_mode: Option<Read<CommandCenterMode>>,
    /// `getModel`.
    pub get_model: Option<Read<Option<String>>>,
    /// `getCurrentModelOption`.
    pub get_current_model_option: Option<Read<Option<CommandCenterModelOption>>>,
    /// `getLocale`.
    pub get_locale: Option<Read<Option<SupportedLocale>>>,
    /// `getTheme`.
    pub get_theme: Option<Read<Option<UiThemePreference>>>,
    /// `getThoughtLevel`.
    pub get_thought_level: Option<Read<Option<String>>>,
    /// `loadSessionTranscript`.
    pub load_session_transcript: Option<Ask<Vec<TuiRestoredMessage>>>,
    /// `readSubagents`.
    pub read_subagents: Option<TuiReadSubagents>,
    /// `readSubagentTranscript`.
    pub read_subagent_transcript: Option<TuiReadSubagentTranscript>,
    /// `readTarget`.
    pub read_target: Option<Ask<Option<CommandCenterTarget>>>,
    /// `setTarget`.
    pub set_target: Option<Call<CommandCenterSetTarget, CommandCenterTarget>>,
    /// `updateTargetStatus`.
    pub update_target_status: Option<Call<CommandCenterTargetStatus, Option<CommandCenterTarget>>>,
    /// `clearTarget`.
    pub clear_target: Option<Ask<bool>>,
    /// `continueActiveTarget`.
    pub continue_active_target:
        Option<Call<CommandCenterRunOptions, Option<TuiSubmitPromptResult>>>,
    /// `listModels`.
    pub list_models: Option<Ask<Vec<CommandCenterModelOption>>>,
    /// `listThoughtLevels`.
    pub list_thought_levels: Option<Ask<Vec<String>>>,
    /// `listPlugins`.
    pub list_plugins: Option<Ask<CommandCenterPluginListOutcome>>,
    /// `setPluginEnabled(plugin, enabled)`.
    pub set_plugin_enabled: Option<Call<(String, bool), CommandCenterPluginSetResult>>,
    /// `uninstallPlugin`.
    pub uninstall_plugin: Option<Call<String, CommandCenterPluginUninstallResult>>,
    /// `listMcpServers`: the entries in the order of the record.
    pub list_mcp_servers: Option<Ask<Vec<(String, CommandCenterMcpStatus)>>>,
    /// `listCheckpoints({ limit })`.
    pub list_checkpoints: Option<Call<Option<i64>, Vec<CommandCenterCheckpoint>>>,
    /// `connectMcpServer`.
    pub connect_mcp_server: Option<Call<String, CommandCenterMcpStatus>>,
    /// `disconnectMcpServer`.
    pub disconnect_mcp_server: Option<Call<String, Option<CommandCenterMcpStatus>>>,
    /// `expertWorkflowStatus`.
    pub expert_workflow_status:
        Option<Call<CommandCenterRunOptions, CommandCenterExpertWorkflowResult>>,
    /// `listDynamicWorkflowRuns({ limit })`, for `/dwf list`: only the runs of this session.
    /// Absent when there is no workflow journal, and the command then says "not available"
    /// instead of showing an empty list.
    pub list_dynamic_workflow_runs:
        Option<Call<Option<i64>, Vec<DynamicWorkflowRunSessionSummary>>>,
    /// `replayDynamicWorkflowRuns({ excludeRunIds })`: the runs of the journal in the payload of
    /// the live progress events; absent as [`Self::list_dynamic_workflow_runs`].
    pub replay_dynamic_workflow_runs:
        Option<Call<HashSet<String>, Vec<DynamicWorkflowRunProgressPayload>>>,
    /// `cancelBackgroundTask(taskId)`, for `/dwf cancel`: a run's id is its task's id.
    pub cancel_background_task: Option<Call<String, BackgroundTaskCancelResult>>,
    /// `resumeWorkflowRun({ workId })`, for `/dwf resume`. A refusal is a result with a reason;
    /// whether a run is resumable is never worked out here.
    pub resume_workflow_run: Option<Call<String, DynamicWorkflowRunResumeResult>>,
    /// `forkFromCheckpoint({ targetCheckpointId })`.
    pub fork_from_checkpoint: Option<Call<Option<String>, CommandCenterForkResult>>,
    /// `recallPreviousInputHistory(skip)`.
    pub recall_previous_input_history: Option<Call<Option<i64>, Option<TuiPrompt>>>,
    /// `resume({ onEvent })`.
    pub resume: Call<CommandCenterRunOptions, CommandCenterResumeResult>,
    /// `resumeExpertWorkflow`.
    pub resume_expert_workflow:
        Option<Call<CommandCenterRunOptions, CommandCenterExpertWorkflowResult>>,
    /// `submitPrompt`.
    pub submit_prompt: SubmitPrompt,
    /// `runExpertWorkflow({ task }, options)`.
    pub run_expert_workflow:
        Option<Call<(String, CommandCenterRunOptions), CommandCenterExpertWorkflowResult>>,
    /// `sendInput`.
    pub send_input: Option<SendInput>,
    /// `setModel(selection)`.
    pub set_model: Option<Call<ModelSelection, CommandCenterSetModelResult>>,
    /// `setThoughtLevel(level)`.
    pub set_thought_level: Option<Call<String, CommandCenterSetThoughtLevelResult>>,
    /// `setLocale(locale)`.
    pub set_locale: Option<Call<UiLocale, CommandCenterLocaleResult>>,
    /// `stopExpertWorkflow`.
    pub stop_expert_workflow:
        Option<Call<CommandCenterRunOptions, CommandCenterExpertWorkflowResult>>,
}

impl CommandCenterApp {
    /// An application with the four members that are not optional.
    pub fn new(
        session_id: String,
        trace_id: String,
        submit_prompt: SubmitPrompt,
        resume: Call<CommandCenterRunOptions, CommandCenterResumeResult>,
    ) -> CommandCenterApp {
        CommandCenterApp {
            session_id,
            trace_id,
            get_mode: None,
            get_model: None,
            get_current_model_option: None,
            get_locale: None,
            get_theme: None,
            get_thought_level: None,
            load_session_transcript: None,
            read_subagents: None,
            read_subagent_transcript: None,
            read_target: None,
            set_target: None,
            update_target_status: None,
            clear_target: None,
            continue_active_target: None,
            list_models: None,
            list_thought_levels: None,
            list_plugins: None,
            set_plugin_enabled: None,
            uninstall_plugin: None,
            list_mcp_servers: None,
            list_checkpoints: None,
            connect_mcp_server: None,
            disconnect_mcp_server: None,
            expert_workflow_status: None,
            list_dynamic_workflow_runs: None,
            replay_dynamic_workflow_runs: None,
            cancel_background_task: None,
            resume_workflow_run: None,
            fork_from_checkpoint: None,
            recall_previous_input_history: None,
            resume,
            resume_expert_workflow: None,
            submit_prompt,
            run_expert_workflow: None,
            send_input: None,
            set_model: None,
            set_thought_level: None,
            set_locale: None,
            stop_expert_workflow: None,
        }
    }

    /// `app.getLocale?.()`.
    pub fn locale(&self) -> Option<SupportedLocale> {
        self.get_locale.as_ref().and_then(|get| get())
    }

    /// `app.getModel?.()`.
    pub fn model(&self) -> Option<String> {
        self.get_model.as_ref().and_then(|get| get())
    }

    /// `app.getTheme?.()`.
    pub fn theme(&self) -> Option<UiThemePreference> {
        self.get_theme.as_ref().and_then(|get| get())
    }

    /// `app.getThoughtLevel?.()`.
    pub fn thought_level(&self) -> Option<String> {
        self.get_thought_level.as_ref().and_then(|get| get())
    }
}

/// `CommandCenterDeps`.
#[derive(Clone)]
pub struct CommandCenterDeps {
    /// `forkApp(targetCheckpointId)`.
    pub fork_app: Option<Call<Option<String>, CommandCenterForkResult>>,
    /// `getApp`.
    pub get_app: Ask<Arc<CommandCenterApp>>,
    /// `getLocale`.
    pub get_locale: Option<Read<Option<SupportedLocale>>>,
    /// `getMode`.
    pub get_mode: Option<Read<CommandCenterMode>>,
    /// `listSessions`.
    pub list_sessions: Option<Ask<Vec<CommandCenterSession>>>,
    /// `listCustomCommands`.
    pub list_custom_commands: Option<Ask<CommandCenterCustomCommandListOutcome>>,
    /// `listSkills`.
    pub list_skills: Option<Ask<CommandCenterSkillListOutcome>>,
    /// `loadCustomCommand`.
    pub load_custom_command: Option<LoadCommand>,
    /// `newApp`.
    pub new_app: Option<Ask<Arc<CommandCenterApp>>>,
    /// `recordInputHistory(input, "slash_command")`: the command center records nothing else.
    pub record_input_history: Option<Call<TuiPromptInput, ()>>,
    /// `resumeApp(sessionId)`.
    pub resume_app: Call<Option<String>, Arc<CommandCenterApp>>,
    /// `saveDefaultModelSelection`: called after the user switched; a restored session and the
    /// start do not call it.
    pub save_default_model_selection: Option<Call<ModelSelection, ()>>,
    /// `setLocale`.
    pub set_locale: Option<Call<UiLocale, CommandCenterLocaleResult>>,
    /// `setMode`.
    pub set_mode: Option<Call<CommandCenterMode, CommandCenterMode>>,
    /// `workflowMode`: this process's `--workflow-mode`. `disabled` answers `/workflow` and
    /// `/dwf resume` here; absent, nothing is held back.
    pub workflow_mode: Option<DynamicWorkflowMode>,
}

impl CommandCenterDeps {
    /// Dependencies with the two members that are not optional.
    pub fn new(
        get_app: Ask<Arc<CommandCenterApp>>,
        resume_app: Call<Option<String>, Arc<CommandCenterApp>>,
    ) -> CommandCenterDeps {
        CommandCenterDeps {
            fork_app: None,
            get_app,
            get_locale: None,
            get_mode: None,
            list_sessions: None,
            list_custom_commands: None,
            list_skills: None,
            load_custom_command: None,
            new_app: None,
            record_input_history: None,
            resume_app,
            save_default_model_selection: None,
            set_locale: None,
            set_mode: None,
            workflow_mode: None,
        }
    }

    /// `deps.getMode?.()`.
    pub fn mode(&self) -> Option<CommandCenterMode> {
        self.get_mode.as_ref().map(|get| get())
    }

    /// `deps.getLocale?.()`.
    pub fn locale(&self) -> Option<SupportedLocale> {
        self.get_locale.as_ref().and_then(|get| get())
    }

    /// `{ mode: deps.getMode?.(), response }`.
    pub fn respond(&self, response: impl Into<String>) -> TuiSubmitPromptResult {
        TuiSubmitPromptResult {
            mode: self.mode(),
            response: response.into(),
            ..TuiSubmitPromptResult::default()
        }
    }
}
