//! `chat_session`: what a conversation of the chat screen holds for its tools and its system
//! prompt: the session id, the working directory, the file-system port, the read-file state, the
//! permission mode with plan mode on top (and the mode switch EnterPlanMode and ExitPlanMode
//! use), the todo list, the history the reminder rules read, and the environment facts and
//! request prefix built by the ported context builder (`zc_core::context::builder`).
//!
//! The request prefix is what ZCodium sends before the conversation: the system message (CLI
//! prefix, identity, dynamic sections, environment, context management), the skill listing as
//! its own `<system-reminder>` user message (when the session's skills are on and found any),
//! and the `context_prefix` meta user message wrapped in `<system-reminder>` (the instruction
//! file of the home directory under `# agentsMd`, then `# currentDate`). There is no memory
//! directory in the port yet, so that section is absent.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use zc_adapters::exec::NodeExecutionAdapterOptions;
use zc_adapters::fs::index::{NodeFileSystemAdapter, NodeFileSystemAdapterOptions};
use zc_adapters::http::index::{
    NodeHttpClientAdapterOptions, create_node_web_fetch_http_client_adapter,
};
use zc_aisdk::prompt::{Content, ModelMessage, UserContentPart};
use zc_aisdk::types::TextPart;
use zc_contracts::interfaces::context_source_port::{
    ResolvedUserInstructionSource, ResolvedUserInstructions, UserInstructionSourceScope,
};
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::permission_port::PermissionRuleset;
use zc_contracts::interfaces::session_port::{CollaborationMode, PortError};
use zc_contracts::interfaces::session_store_port::{MessageWithParts, SessionInfo};
use zc_contracts::model::index::model_message_content_to_text;
use zc_contracts::skills::index::{
    SkillDiagnostic, SkillDiagnosticCode, SkillDiagnosticSeverity, SkillDiscoverRequest,
    SkillLoadOutcome, SkillOperationOptions, SkillPort,
};
use zc_contracts::tools::plan_mode::{
    EnterPlanModeTransitionResult, ExitPlanModeTransitionResult, SessionModePort,
    SessionModeTransitionInput,
};
use zc_contracts::tools::todo::TodoItem;
use zc_core::agent::agent_listing_metadata::AgentListingDelta;
use zc_core::context::builder::ContextBuilder;
use zc_core::context::types::{
    ContextBuildResult, ContextBuilderConfig, ContextMetaUserAttachmentSource, ContextModel,
    EnvInfo,
};
use zc_core::permission::service::PermissionService;
use zc_core::runtime::helpers::runtime_reminders::ReminderHistoryEntry;
use zc_core::tool::types::ToolSessionStore;

use crate::chat_compact::{CompactPolicy, LastAnswerUsage, context_window};
use crate::chat_memory::Memory;
use crate::chat_store::{ScreenStore, SessionFacts};
use zc_core::tool::types::ReadFileStateMap;

/// The provider id the screen's endpoint is known by (the provider options key of the request
/// and the `<provider>/<model>` name in the environment block).
pub const PROVIDER_ID: &str = "polybius";

/// The permission mode of a session: the collaboration mode, and plan mode on top of it.
///
/// As in ZCodium's runtime (`resolveExecutionState`), plan mode is a flag on top of the
/// permission mode: switching to `plan` keeps the mode and sets the flag, switching to any other
/// mode clears it, EnterPlanMode and ExitPlanMode set and clear it. The TUI shows `plan` while
/// the flag is set ([`SessionMode::tui_mode`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionMode {
    /// The collaboration mode (`build` by default, as the TUI starts).
    pub mode: CollaborationMode,
    /// Plan mode on top of the mode (`None`: on exactly when the mode is `plan`).
    pub plan_enabled: Option<bool>,
    /// The mode plan mode returns to.
    pub pre_plan_mode: Option<CollaborationMode>,
}

impl SessionMode {
    /// Whether plan mode is on (`planEnabled ?? mode === "plan"`).
    pub fn plan_on(&self) -> bool {
        self.plan_enabled
            .unwrap_or(self.mode == CollaborationMode::Plan)
    }

    /// The mode the TUI shows (`readTuiMode`: `plan` while plan mode is on).
    pub fn tui_mode(&self) -> CollaborationMode {
        if self.plan_on() {
            CollaborationMode::Plan
        } else {
            self.mode
        }
    }
}

impl Default for SessionMode {
    fn default() -> SessionMode {
        SessionMode {
            mode: CollaborationMode::Build,
            plan_enabled: None,
            pre_plan_mode: None,
        }
    }
}

/// The session state the tools share.
#[derive(Clone)]
pub struct ChatSession {
    /// The session id.
    pub session_id: String,
    /// The directory the session started in (absolute).
    pub working_directory: String,
    /// The directory the next tool call starts in; a Bash command that changes directory moves
    /// it.
    pub current_directory: Arc<Mutex<String>>,
    /// What runs commands (empty until the command tools are wired).
    pub exec: crate::chat_tools_exec::ExecPorts,
    /// The workspace root (absolute).
    pub workspace_root: String,
    /// Reads and writes files.
    pub file_system: Arc<dyn FileSystemPort>,
    /// What the tools have read in this session.
    pub read_file_state: Arc<Mutex<ReadFileStateMap>>,
    /// The environment facts of the system prompt, taken once when the session starts in its
    /// start directory, as ZCodium builds its context once per session: a Bash `cd` moves the
    /// current directory but not the environment block's `Primary working directory`.
    pub env_info: EnvInfo,
    /// The date of the context prefix, taken when the session starts (ZCodium keeps the
    /// prefix it built for the whole session).
    pub current_date: String,
    /// The built-in memory (XKS-Memory). Off unless the screen turns it on with
    /// [`ChatSession::with_memory`], so that no test can write into the user's store.
    pub memory: Memory,
    /// The session's permission mode (Shift+Tab, `/mode`, `--mode`, EnterPlanMode,
    /// ExitPlanMode).
    pub mode: Arc<Mutex<SessionMode>>,
    /// Plan mode was switched off since the last request: the next one carries the exit notice
    /// (the runtime's `needsPlanModeExitReminder`).
    pub plan_exit_reminder: Arc<AtomicBool>,
    /// The mode the yolo toggle returns to when it is turned off.
    pub yolo_return: Arc<Mutex<Option<SessionMode>>>,
    /// The session store the tools see: the todo lists (TodoRead, TodoWrite) and the saved
    /// session (ReadSessionContext). In memory ([`ScreenTodoStore`]) unless the session saves
    /// ([`ChatSession::with_store`]: the store's `session_port`).
    pub todos: Arc<dyn ToolSessionStore>,
    /// The session database (lane t2's `chat_store`). `None` (nothing is saved) unless the
    /// screen opens one with [`ChatSession::with_store`]; every test that builds a session with
    /// [`ChatSession::new`] saves nothing.
    pub store: Option<ScreenStore>,
    /// The notice of a store write that failed outside a turn (a mode switch, a model switch);
    /// shown once ([`ChatSession::take_store_notice`]).
    pub store_notice: Arc<Mutex<Option<String>>>,
    /// The network client of WebFetch: the adapters' web fetch client over `zc_net`, with the
    /// process environment (its proxy variables, the captured user proxy, an extra CA bundle).
    pub http_client: Arc<dyn HttpClientPort>,
    /// What the runtime's reminder rules read of the earlier turns (`turnRequestState.entries`
    /// in ZCodium): every prompt, assistant message, tool result and attached reminder.
    pub reminder_history: Arc<Mutex<Vec<ReminderHistoryEntry>>>,
    /// The permission service of the session (its session rules live as long as it does).
    pub permission_service: Arc<PermissionService>,
    /// The project's permission rules: what "Always allow in this project" remembered. ZCodium
    /// keeps them in its session store; the port has none yet, so they last as long as the
    /// chat screen runs (a cleared conversation keeps them: they belong to the project).
    pub project_permission: Arc<Mutex<PermissionRuleset>>,
    /// The skill port (the Skill tool's `skillPort`: the adapters' `NodeSkillAdapter` over the
    /// home's and the project's skill directories). Off unless the screen turns it on with
    /// [`ChatSession::with_skills`], so that no test reads the user's skill directories; the
    /// Skill tool then fails as ZCodium's does without a port.
    pub skills: Option<Arc<dyn SkillPort>>,
    /// What the skill port found in the start directory when the session started (ZCodium
    /// discovers once per session, `discoverSkillsForContext`): the listing of the request
    /// prefix. `None` while the skills are off.
    pub skill_outcome: Option<SkillLoadOutcome>,
    /// The agent listing deltas announced to the model (`agent_listing_delta` attachments; the
    /// original reads them back from its history, the screen keeps them here). A saved session
    /// must keep them with the listing's reminder, so that a resumed one does not list again.
    pub agent_listing: Arc<Mutex<Vec<AgentListingDelta>>>,
    /// The command ports of the session's ended subagents (stopped with the session's own).
    pub child_commands: Arc<Mutex<Vec<crate::chat_tools_exec::ExecPorts>>>,
    /// The session's background subagents: their tokens and threads, their stop, the prompter
    /// of the running turn (`chat_subagent`). A child session gets its own, empty one.
    pub background_agents: Arc<crate::chat_subagent::BackgroundAgents>,
    /// The coordinator's messages to this session while it runs as a subagent (SendMessage
    /// steering its running turn): open only while a child's turn runs, so a top-level session
    /// never takes one.
    pub coordinator_inbox: Arc<crate::chat_subagent::CoordinatorInbox>,
    /// The responses of this session's subagents (their RespondToCoordinator calls): the running
    /// turn's next request carries them, else each starts a turn of its own. A child session
    /// gets its own, empty one (a child has no subagents).
    pub subagent_messages: Arc<crate::chat_subagent::SubagentMessages>,
    /// Where background subagents' output files go (`<root>/<session id>/<agent id>/
    /// output.txt`): the CLI's `<storage>/cli/agents`, beside the command output root
    /// (`ZCODE_STORAGE_DIR`, else `~/.zcodium`). Nothing is written there until a background
    /// subagent ends; a test sets a scratch root.
    pub agent_output_root: String,
    /// The adapter options of the session's command ports, from which a subagent's own ports
    /// are made (the screen's `screen_adapter_options` unless [`ChatSession::with_exec_options`]
    /// set others).
    pub exec_options: ExecOptions,
    /// The store's ids of the screen's prompt queue (R20 item 9): the turn the store records
    /// now and the queued prompt the next prompt turn promotes. A child session gets its own.
    pub prompt_ledger: Arc<Mutex<PromptLedger>>,
    /// The generated titles of a saved session's first prompt (R20 item 5): off unless the
    /// screen turns them on ([`ChatSession::with_titles`]), so that a scripted test model is
    /// asked for none it did not expect. A child session's are off (the original generates
    /// titles for root interactive sessions only).
    pub titles: Arc<SessionTitles>,
    /// Context compaction (R23b part A): the automatic policy (its failures in a row last across
    /// turns), the newest answer's usage, the windows. A child session gets its own policy and
    /// the parent's windows.
    pub compaction: Arc<Mutex<SessionCompaction>>,
}

/// The token usage the endpoint reported for the newest answer of the history (`toTokenUsageInfo`:
/// absent counts are 0, the total only when sent).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AnswerUsage {
    /// Input tokens.
    pub input: u64,
    /// Output tokens.
    pub output: u64,
    /// The total, when the endpoint sent one.
    pub total: Option<u64>,
}

impl AnswerUsage {
    /// The usage as the compaction check reads it, for the answer at `message_index` of the
    /// request's history.
    pub fn at(self, message_index: usize) -> LastAnswerUsage {
        LastAnswerUsage {
            message_index,
            input_tokens: self.input,
            output_tokens: self.output,
            total_tokens: self.total,
        }
    }
}

/// The context compaction state of a session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionCompaction {
    /// `CompactPolicy`: the failures in a row, the turn's rapid-refill tracking, the step's
    /// reactive attempt.
    pub policy: CompactPolicy,
    /// The usage of the newest answer the session's history ends its answers with: set when a
    /// model step finishes with usage, cleared when one ends without (stopped, failed), by a new
    /// or reopened session (the screen restores no usage: the next check estimates) and, in part
    /// B, by a compaction.
    pub last_answer: Option<AnswerUsage>,
    /// `--context-window` / `POLYBIUS_CONTEXT_WINDOW`.
    pub window_option: Option<u64>,
    /// The server's window for the screen's model.
    pub server_window: Option<u64>,
}

impl SessionCompaction {
    /// The window of the check: the option, else the server's, else 200,000.
    pub fn window(&self) -> u64 {
        context_window(self.window_option, self.server_window)
    }

    /// The same windows, nothing else (a child session's start, a new session).
    pub fn windows_only(&self) -> SessionCompaction {
        SessionCompaction {
            window_option: self.window_option,
            server_window: self.server_window,
            ..SessionCompaction::default()
        }
    }
}

/// A queued prompt's row in the session-input ledger (`ScreenStore::admit_queued_prompt`): the
/// session it was admitted under and its ledger id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedTicket {
    session_id: String,
    ledger_id: String,
}

impl QueuedTicket {
    /// The ledger id (`pending_<running turn id>_<n>`).
    pub fn ledger_id(&self) -> &str {
        &self.ledger_id
    }
}

/// The ledger ids the screen's prompt queue needs (R20 item 9).
#[derive(Debug, Default)]
pub struct PromptLedger {
    /// The id of the turn the store records now (or recorded last): a prompt queued behind it
    /// takes it into its ledger id.
    running_turn: Option<String>,
    /// The queued prompt the next prompt turn of the session promotes.
    next_prompt: Option<QueuedTicket>,
}

/// Where a generated title asks the model (R20 item 5).
#[derive(Clone, Default)]
pub enum TitleTransport {
    /// No title is generated.
    #[default]
    Off,
    /// The turn's endpoint and transport (the screen: the network).
    Turn,
    /// The turn's endpoint over this transport (a test's scripted model).
    Fetch(zc_aisdk::fetch::SharedFetch),
}

/// The title requests of a session (`maybeStartSessionTitleGeneration` runs beside the turn and
/// is not awaited): where they go and the threads that run them.
#[derive(Default)]
pub struct SessionTitles {
    transport: Mutex<TitleTransport>,
    threads: Mutex<Vec<zc_rt::registry::Handle<()>>>,
}

impl SessionTitles {
    /// Where title requests go now.
    pub fn transport(&self) -> TitleTransport {
        self.transport
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Keeps the thread of a title request (a test waits for its end).
    pub fn keep(&self, handle: zc_rt::registry::Handle<()>) {
        self.threads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(handle);
    }

    /// Waits up to `timeout` for every title request started so far to end and joins their
    /// threads; true when none is left running.
    pub fn wait(&self, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let finished: Vec<zc_rt::registry::Handle<()>> = {
                let mut threads = self
                    .threads
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let (done, live): (Vec<_>, Vec<_>) = threads
                    .drain(..)
                    .partition(zc_rt::registry::Handle::is_finished);
                *threads = live;
                done
            };
            for handle in finished {
                // A panicked request has nothing left to write.
                let _ = handle.join();
            }
            let left = self
                .threads
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .len();
            if left == 0 {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// What makes the adapter options of a session's command ports.
pub type ExecOptions = Arc<dyn Fn() -> NodeExecutionAdapterOptions + Send + Sync>;

impl ChatSession {
    /// A session rooted at `working_directory` with the local file system.
    pub fn new(working_directory: &str) -> ChatSession {
        ChatSession {
            session_id: format!("sess_{}", zc_libs::ids::uuid_v4()),
            working_directory: working_directory.to_string(),
            current_directory: Arc::new(Mutex::new(working_directory.to_string())),
            exec: crate::chat_tools_exec::ports(),
            workspace_root: working_directory.to_string(),
            file_system: Arc::new(NodeFileSystemAdapter::new(
                NodeFileSystemAdapterOptions::default(),
            )),
            read_file_state: Arc::new(Mutex::new(ReadFileStateMap::new())),
            env_info: env_info(working_directory),
            current_date: current_date(),
            memory: Memory::off("not turned on for this session"),
            mode: Arc::new(Mutex::new(SessionMode::default())),
            plan_exit_reminder: Arc::new(AtomicBool::new(false)),
            yolo_return: Arc::new(Mutex::new(None)),
            todos: Arc::new(ScreenTodoStore::default()),
            store: None,
            store_notice: Arc::new(Mutex::new(None)),
            http_client: create_node_web_fetch_http_client_adapter(NodeHttpClientAdapterOptions {
                env: Some(std::env::vars().collect()),
                ..NodeHttpClientAdapterOptions::default()
            }),
            reminder_history: Arc::new(Mutex::new(Vec::new())),
            permission_service: Arc::new(PermissionService::default()),
            project_permission: Arc::new(Mutex::new(PermissionRuleset::default())),
            skills: None,
            skill_outcome: None,
            agent_listing: Arc::new(Mutex::new(Vec::new())),
            child_commands: Arc::new(Mutex::new(Vec::new())),
            background_agents: Arc::default(),
            coordinator_inbox: Arc::default(),
            subagent_messages: Arc::default(),
            agent_output_root: default_agent_output_root(),
            exec_options: Arc::new(crate::chat_tools_exec::screen_adapter_options),
            prompt_ledger: Arc::default(),
            titles: Arc::default(),
            compaction: Arc::default(),
        }
    }

    /// The session's context compaction state (R23b part A).
    pub fn compaction(&self) -> std::sync::MutexGuard<'_, SessionCompaction> {
        self.compaction
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The window `--context-window` / `POLYBIUS_CONTEXT_WINDOW` set (`None`: the server's).
    pub fn set_context_window_option(&self, window: Option<u64>) {
        self.compaction().window_option = window;
    }

    /// The window the server reported for the screen's model (`meta.n_ctx`), set before each
    /// turn the screen opens.
    pub fn set_server_context_window(&self, window: Option<u64>) {
        self.compaction().server_window = window;
    }

    /// The window the compaction check works against (`chat_compact::context_window`).
    pub fn context_window(&self) -> u64 {
        self.compaction().window()
    }

    /// The session's first prompts get a generated title through `transport` (the screen:
    /// [`TitleTransport::Turn`]; a test: its scripted model). Only a saved session asks.
    pub fn with_titles(self, transport: TitleTransport) -> ChatSession {
        *self
            .titles
            .transport
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = transport;
        self
    }

    /// R20 item 4: the session's command ports admit every completion notice to this session's
    /// session-input ledger as it is queued (`ScreenStore::notice_admission`); set whenever the
    /// store, the ports or the session id change.
    fn admit_notices(&self) {
        if let Some(store) = &self.store {
            self.exec
                .set_background_task_notice_admission(store.notice_admission(&self.session_id));
        }
    }

    /// R20 item 7, after a mode switch of the user's (Shift+Tab, `/mode`, F5, `/yolo`):
    /// `saveProjectPermissionMode` with the permission mode the session is now in (the original's
    /// `runtime.getMode()`: plan mode is a flag on top and never stored; the yolo switch is
    /// stored as `guarded`; lanes/t3/project_mode_probe.ts). Best effort, as the original's.
    pub fn remember_project_mode(&self) {
        if let Some(store) = &self.store {
            store.save_project_mode(&self.working_directory, self.mode().mode);
        }
    }

    /// The store's id of the turn it records now (the turn loop's recorder sets it).
    pub fn set_running_turn(&self, turn_id: &str) {
        self.prompt_ledger
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .running_turn = Some(turn_id.to_string());
    }

    /// R20 item 9: a prompt queued behind the running turn gets its ledger row
    /// (`TurnSteerQueued`); `None` when nothing is saved or no turn was recorded yet.
    pub fn admit_queued_prompt(&self, text: &str) -> Option<QueuedTicket> {
        let store = self.store.as_ref()?;
        let turn = self
            .prompt_ledger
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .running_turn
            .clone()?;
        Some(QueuedTicket {
            session_id: self.session_id.clone(),
            ledger_id: store.admit_queued_prompt(&self.session_id, &turn, text),
        })
    }

    /// The queued prompt `ticket` starts the session's next prompt turn: that turn's prompt
    /// promotes its row.
    pub fn promote_next_prompt(&self, ticket: Option<QueuedTicket>) {
        self.prompt_ledger
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .next_prompt = ticket;
    }

    /// The ledger id the prompt turn starting now promotes (asking consumes it); none when the
    /// ticket was admitted under another session.
    pub fn take_next_prompt(&self) -> Option<String> {
        let ticket = self
            .prompt_ledger
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .next_prompt
            .take()?;
        (ticket.session_id == self.session_id).then_some(ticket.ledger_id)
    }

    /// A queued prompt left the queue without becoming a turn: its row's terminal state.
    pub fn settle_queued_prompt(
        &self,
        ticket: &QueuedTicket,
        end: crate::chat_store::QueuedPromptEnd,
    ) {
        if let Some(store) = &self.store {
            store.settle_queued_prompt(&ticket.session_id, &ticket.ledger_id, end);
        }
    }

    /// The session's commands (and its subagents' commands) run with `options` (a test's
    /// scratch output root and environment).
    pub fn with_exec_options(
        mut self,
        options: impl Fn() -> NodeExecutionAdapterOptions + Send + Sync + 'static,
    ) -> ChatSession {
        let options: ExecOptions = Arc::new(options);
        let made = options.clone();
        self.exec = crate::chat_tools_exec::ports_with(move || made());
        self.exec_options = options;
        self.admit_notices();
        self
    }

    /// The session with `memory` (the screen's `Memory::start()`, a test's scratch store).
    pub fn with_memory(mut self, memory: Memory) -> ChatSession {
        self.memory = memory;
        self
    }

    /// The session saved into `store` (the screen's database, a test's scratch database): the
    /// tools' todo lists and ReadSessionContext go through the store's session port, and every
    /// turn writes its rows (`chat_agent`).
    pub fn with_store(mut self, store: ScreenStore) -> ChatSession {
        self.todos = store.session_port();
        self.store = Some(store);
        self.admit_notices();
        self
    }

    /// What the rows of a store call carry, as the session is now (the current directory and
    /// the mode move during a turn, so the facts are built at every call).
    pub fn facts(&self, model_id: &str, tool_names: Vec<String>) -> SessionFacts {
        let mode = self.mode();
        SessionFacts {
            session_id: self.session_id.clone(),
            start_directory: self.working_directory.clone(),
            cwd: self.current_directory(),
            model_id: model_id.to_string(),
            mode: mode.mode,
            plan_enabled: mode.plan_on(),
            env_info: Some(self.env_info.clone()),
            tool_names,
        }
    }

    /// Keeps the notice of a failed store write for the screen (only the first one: saving
    /// stops after it).
    pub fn keep_store_notice(&self, text: String) {
        self.store_notice
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get_or_insert(text);
    }

    /// The notice of a store write that failed since the last call: a mode or model switch,
    /// else a stop inside the tools' session port. Asking consumes it.
    pub fn take_store_notice(&self) -> Option<String> {
        let kept = self
            .store_notice
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        kept.or_else(|| self.store.as_ref().and_then(ScreenStore::take_notice))
    }

    /// `/model <id>` on a saved session: the model selection entry (once the session's row
    /// exists). A failed write is kept as the store notice.
    pub fn record_model(&self, model_id: &str) {
        if let Some(store) = &self.store
            && let Err(text) = store.set_model(&self.session_id, model_id)
        {
            self.keep_store_notice(text);
        }
    }

    /// A reopened session's mode and plan flag, set without a store write and without the plan
    /// mode exit notice (the session is continued, not switched).
    pub fn restore_mode(&self, mode: CollaborationMode, plan_enabled: bool) {
        *self
            .mode
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = SessionMode {
            mode,
            plan_enabled: Some(plan_enabled),
            pre_plan_mode: None,
        };
        self.plan_exit_reminder.store(false, Ordering::SeqCst);
        *self
            .yolo_return
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    /// Continues the saved session `session_id`: the session state of a new session (as
    /// [`ChatSession::reset`]) under that id; the caller restores the transcript, the reminder
    /// history, the agent listing and the mode.
    pub fn reopen(&mut self, session_id: &str) {
        self.reset();
        self.session_id = session_id.to_string();
        self.admit_notices();
    }

    /// Escape (the coordinator's order, lane t2's R10): stops every background task the
    /// session's commands started (`run_in_background`, or a command that overran its time
    /// limit): their process groups get `SIGTERM`, `SIGKILL` 1.5 s later. A turn's cancel token
    /// does not reach them (ZCodium detaches them from the turn on purpose). Returns their ids.
    pub fn stop_background_tasks(&self) -> Vec<String> {
        let mut stopped = self.exec.cancel_background_tasks();
        for ports in self.child_commands() {
            stopped.extend(ports.cancel_background_tasks());
        }
        stopped
    }

    /// The screen's exit: stops the background tasks, then closes the execution port, which
    /// stops and joins whatever still runs. Returns the stopped task ids; a port that cannot
    /// close (none was made, or it has no `close`) leaves nothing running to stop. The command
    /// ports of the session's ended subagents are stopped and closed the same way, after the
    /// stopped background subagents' threads ended (up to 3 s: their model requests are
    /// aborted, their tools cancelled).
    pub fn shut_down(&self) -> Vec<String> {
        let mut stopped = self.exec.cancel_background_tasks();
        self.background_agents
            .wait_for_threads(std::time::Duration::from_secs(3));
        if let Some(port) = &self.exec.execution {
            // The screen is leaving: a failed close has no one left to tell.
            let _ = port.close();
        }
        for ports in self.child_commands() {
            stopped.extend(ports.cancel_background_tasks());
            if let Some(port) = &ports.execution {
                let _ = port.close();
            }
        }
        stopped
    }

    /// The session of a subagent of this session (`sess_subagent_<agentId>`, the design's
    /// `ChatSession::child`): its own id, history, todos, read state, plan flag and command
    /// ports (a child's background commands and their notices stay the child's); the mode this
    /// session has now; this session's permission service, project rules, file system, network
    /// client, date and skills; the environment facts with `working_directory` as the working
    /// directory (the parent's directory at the call); this session's store (a child of a saved
    /// session is saved, BRIEF-11). The built-in memory is off (the coordinator's D4: a child's
    /// turns are not the user's conversation).
    pub fn child(&self, session_id: &str, working_directory: &str) -> ChatSession {
        let mut env_info = self.env_info.clone();
        env_info.cwd = working_directory.to_string();
        ChatSession {
            session_id: session_id.to_string(),
            working_directory: working_directory.to_string(),
            current_directory: Arc::new(Mutex::new(working_directory.to_string())),
            exec: if self.exec.execution.is_some() {
                let options = self.exec_options.clone();
                crate::chat_tools_exec::ports_with(move || options())
            } else {
                crate::chat_tools_exec::ExecPorts::default()
            },
            workspace_root: self.workspace_root.clone(),
            file_system: self.file_system.clone(),
            read_file_state: Arc::new(Mutex::new(ReadFileStateMap::new())),
            env_info,
            current_date: self.current_date.clone(),
            memory: Memory::off("a subagent's turns are not recorded"),
            mode: Arc::new(Mutex::new(self.mode())),
            plan_exit_reminder: Arc::new(AtomicBool::new(false)),
            yolo_return: Arc::new(Mutex::new(None)),
            // BRIEF-11: a child of a saved session is saved too (its own session row, its turns
            // and its todos, through the parent's store; `chat_subagent::run_child` begins it).
            todos: match &self.store {
                Some(store) => store.session_port(),
                None => Arc::new(ScreenTodoStore::default()),
            },
            store: self.store.clone(),
            store_notice: Arc::new(Mutex::new(None)),
            http_client: self.http_client.clone(),
            reminder_history: Arc::new(Mutex::new(Vec::new())),
            permission_service: self.permission_service.clone(),
            project_permission: self.project_permission.clone(),
            skills: self.skills.clone(),
            skill_outcome: self.skill_outcome.clone(),
            agent_listing: Arc::new(Mutex::new(Vec::new())),
            child_commands: Arc::new(Mutex::new(Vec::new())),
            background_agents: Arc::default(),
            coordinator_inbox: Arc::default(),
            subagent_messages: Arc::default(),
            agent_output_root: self.agent_output_root.clone(),
            exec_options: self.exec_options.clone(),
            prompt_ledger: Arc::default(),
            titles: Arc::default(),
            compaction: Arc::new(Mutex::new(self.compaction().windows_only())),
        }
    }

    /// Keeps the command ports of an ended subagent, so that Escape and the screen's exit stop
    /// its background commands with this session's (the screen's R10 rule).
    pub fn adopt_child_commands(&self, ports: crate::chat_tools_exec::ExecPorts) {
        self.child_commands
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(ports);
    }

    fn child_commands(&self) -> Vec<crate::chat_tools_exec::ExecPorts> {
        self.child_commands
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// The agent listing deltas the session announced, oldest first.
    pub fn agent_listing(&self) -> Vec<AgentListingDelta> {
        self.agent_listing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Records an announced agent listing delta (the original persists it with the notice).
    pub fn record_agent_listing(&self, delta: AgentListingDelta) {
        self.agent_listing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(delta);
    }

    /// The session with the skill port `skills` (the screen's adapter over the user's home, a
    /// test's adapter over a scratch home), and what it finds in the start directory now.
    pub fn with_skills(mut self, skills: Arc<dyn SkillPort>) -> ChatSession {
        self.skill_outcome = Some(discover_skills_for_context(
            skills.as_ref(),
            &self.working_directory,
        ));
        self.skills = Some(skills);
        self
    }

    /// The permission mode now.
    pub fn mode(&self) -> SessionMode {
        *self
            .mode
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The mode the TUI shows (`plan` while plan mode is on).
    pub fn tui_mode(&self) -> CollaborationMode {
        self.mode().tui_mode()
    }

    /// Whether the yolo toggle is on: the session is in the original's `guarded` mode (every
    /// tool call runs without a question, a dangerous command asks once) without plan mode.
    pub fn yolo_on(&self) -> bool {
        self.tui_mode() == CollaborationMode::Guarded
    }

    /// THE USER'S ORDER (an addition to the original's mode switch): the yolo toggle (F5,
    /// `/yolo`, `--yolo`). On switches to `guarded` and remembers the mode it left (with its
    /// plan flag); off returns to that mode (build when there is none). `None` toggles. Returns
    /// the status text.
    pub fn set_yolo(&self, on: Option<bool>) -> String {
        let on = on.unwrap_or(!self.yolo_on());
        let mut back = self
            .yolo_return
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if on {
            if self.yolo_on() {
                return "yolo is already on: tool calls run without asking; dangerous commands still ask.".to_string();
            }
            *back = Some(self.mode());
            drop(back);
            self.set_mode(CollaborationMode::Guarded);
            return "yolo ON: tool calls run without asking; dangerous commands (rm -rf and its kind) still ask. F5 or /yolo turns it off.".to_string();
        }
        if !self.yolo_on() {
            return "yolo is already off.".to_string();
        }
        let restored = back.take().unwrap_or_default();
        drop(back);
        self.apply_mode(restored);
        format!(
            "yolo off: back to {}.",
            zc_tui::app_mode::format_tui_mode_label(restored.tui_mode().as_str())
        )
    }

    /// Switches the mode as the TUI's mode switch does (`applyRuntimeExecutionState`): `plan`
    /// keeps the permission mode and turns plan mode on; any other mode replaces the permission
    /// mode and turns plan mode off.
    pub fn set_mode(&self, mode: CollaborationMode) {
        let current = self.mode();
        let next = if mode == CollaborationMode::Plan {
            SessionMode {
                mode: if current.mode == CollaborationMode::Plan {
                    CollaborationMode::Build
                } else {
                    current.mode
                },
                plan_enabled: Some(true),
                pre_plan_mode: None,
            }
        } else {
            SessionMode {
                mode,
                plan_enabled: Some(false),
                pre_plan_mode: None,
            }
        };
        self.apply_mode(next);
    }

    /// Stores `next`; when plan mode changes, the next request carries the exit notice exactly
    /// when plan mode went off. A saved session writes the execution state first
    /// (`applyRuntimeExecutionState`, once the session's row exists); a failed write is kept as
    /// the store notice and the switch still happens (BRIEF-7: the run goes on unsaved).
    fn apply_mode(&self, next: SessionMode) {
        if let Some(store) = &self.store
            && let Err(text) =
                store.set_execution_state(&self.session_id, next.mode, next.plan_on())
        {
            self.keep_store_notice(text);
        }
        let mut mode = self
            .mode
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if mode.plan_on() != next.plan_on() {
            self.plan_exit_reminder
                .store(!next.plan_on(), Ordering::SeqCst);
        }
        *mode = next;
    }

    /// Whether the next request carries the plan mode exit notice; asking consumes it.
    pub fn take_plan_exit_reminder(&self) -> bool {
        self.plan_exit_reminder.swap(false, Ordering::SeqCst)
    }

    /// The session's mode switch for EnterPlanMode and ExitPlanMode.
    pub fn mode_port(&self) -> Arc<dyn SessionModePort> {
        Arc::new(ScreenModePort {
            session: self.clone(),
        })
    }

    /// The reminder history of the earlier turns.
    pub fn reminder_history(&self) -> Vec<ReminderHistoryEntry> {
        self.reminder_history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Adds a finished turn to the reminder history.
    pub fn extend_reminder_history(&self, entries: Vec<ReminderHistoryEntry>) {
        self.reminder_history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .extend(entries);
    }

    /// Forgets what the tools have read (a cleared conversation starts a new session state,
    /// with its environment facts, date and skills taken again, an empty todo list and no
    /// history).
    pub fn reset(&mut self) {
        self.session_id = format!("sess_{}", zc_libs::ids::uuid_v4());
        self.reminder_history = Arc::new(Mutex::new(Vec::new()));
        self.agent_listing = Arc::new(Mutex::new(Vec::new()));
        self.read_file_state = Arc::new(Mutex::new(ReadFileStateMap::new()));
        // A new session: a fresh compaction policy and no usage; the windows stay.
        let windows = self.compaction().windows_only();
        self.compaction = Arc::new(Mutex::new(windows));
        self.env_info = env_info(&self.working_directory);
        self.current_date = current_date();
        self.skill_outcome = self
            .skills
            .as_deref()
            .map(|skills| discover_skills_for_context(skills, &self.working_directory));
        *self
            .current_directory
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = self.workspace_root.clone();
        self.admit_notices();
    }

    /// The directory the next tool call starts in.
    pub fn current_directory(&self) -> String {
        self.current_directory
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// What a tool calls to move that directory.
    pub fn working_directory_setter(&self) -> zc_core::tool::types::WorkingDirectorySetter {
        let cell = self.current_directory.clone();
        Arc::new(move |directory: &str| {
            *cell.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = directory.to_string();
        })
    }
}

/// The session store of the screen as the tools see it: the todo lists of the screen's sessions
/// (ZCodium saves them through its SQLite session store, adapters/src/storage/session-store/
/// repositories/todos.ts; the screen keeps them for its run) and no saved sessions.
#[derive(Debug, Default)]
pub struct ScreenTodoStore {
    lists: Mutex<HashMap<String, Vec<TodoItem>>>,
}

impl ToolSessionStore for ScreenTodoStore {
    fn read_todos(&self, session_id: &str) -> Result<Vec<TodoItem>, PortError> {
        Ok(self
            .lists
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(session_id)
            .cloned()
            .unwrap_or_default())
    }

    fn update_todos(&self, session_id: &str, todos: &[TodoItem]) -> Result<(), PortError> {
        self.lists
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(session_id.to_string(), todos.to_vec());
        Ok(())
    }

    /// The screen saves no session (ZCodium's session store is not on the screen yet): every
    /// session, the current one included, is unknown to ReadSessionContext.
    fn get_session(&self, _session_id: &str) -> Result<Option<SessionInfo>, PortError> {
        Ok(None)
    }

    fn messages(&self, _session_id: &str) -> Result<Vec<MessageWithParts>, PortError> {
        Ok(Vec::new())
    }
}

/// The session's mode switch as the tools see it (`createRuntimeSessionModePort` of
/// runtime/session-mode-port.ts, over the screen's session instead of the runtime).
struct ScreenModePort {
    session: ChatSession,
}

const NOT_IN_PLAN_MODE: &str = "You are not in plan mode. This tool is only for exiting plan mode after writing a plan. If your plan was already approved, continue with implementation.";

impl SessionModePort for ScreenModePort {
    fn is_plan_enabled(&self) -> Option<bool> {
        Some(self.session.mode().plan_on())
    }

    fn get_mode(&self) -> CollaborationMode {
        self.session.mode().mode
    }

    fn get_pre_plan_mode(&self) -> Option<CollaborationMode> {
        None
    }

    fn enter_plan_mode(
        &self,
        _input: Option<&SessionModeTransitionInput>,
    ) -> Result<EnterPlanModeTransitionResult, PortError> {
        let previous = self.session.mode();
        self.session.set_mode(CollaborationMode::Plan);
        let next = self.session.mode();
        Ok(EnterPlanModeTransitionResult {
            mode: next.mode,
            previous_mode: previous.mode,
            plan_enabled: Some(next.plan_on()),
            previous_plan_enabled: Some(previous.plan_on()),
        })
    }

    fn exit_plan_mode(
        &self,
        _input: Option<&SessionModeTransitionInput>,
    ) -> Result<ExitPlanModeTransitionResult, PortError> {
        let previous = self.session.mode();
        if !previous.plan_on() {
            return Err(PortError::Failed {
                name: "Error".to_string(),
                message: NOT_IN_PLAN_MODE.to_string(),
            });
        }
        let base = if previous.mode == CollaborationMode::Plan {
            CollaborationMode::Build
        } else {
            previous.mode
        };
        self.session.apply_mode(SessionMode {
            mode: base,
            plan_enabled: Some(false),
            pre_plan_mode: None,
        });
        Ok(ExitPlanModeTransitionResult {
            mode: base,
            previous_mode: previous.mode,
            plan_enabled: Some(false),
            previous_plan_enabled: Some(true),
        })
    }
}

/// The environment facts of `working_directory` on this machine.
pub fn env_info(working_directory: &str) -> EnvInfo {
    let git_dir = Path::new(working_directory)
        .ancestors()
        .map(|dir| dir.join(".git"))
        .find(|dir| dir.exists());
    let git_branch = git_dir.as_ref().and_then(|dir| {
        std::fs::read_to_string(dir.join("HEAD"))
            .ok()
            .and_then(|head| {
                head.trim()
                    .strip_prefix("ref: refs/heads/")
                    .map(str::to_string)
            })
    });
    let shell = std::env::var("SHELL")
        .ok()
        .and_then(|shell| shell.rsplit('/').next().map(str::to_string))
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| "sh".to_string());
    let release = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|release| release.trim().to_string())
        .unwrap_or_default();
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    EnvInfo {
        cwd: working_directory.to_string(),
        platform: std::env::consts::OS.to_string(),
        shell,
        os_version: format!("{} {release} {arch}", std::env::consts::OS),
        node_version: String::new(),
        is_git_repository: Some(git_dir.is_some()),
        git_branch,
        git_main_branch: None,
        git_user: None,
        git_status: None,
        git_status_lines: None,
        recent_commits: None,
    }
}

/// The instruction file of the screen as ZCodium's resolved user instructions (scope `user`:
/// it lives in the home directory).
pub fn home_instructions(path: &Path, text: &str) -> ResolvedUserInstructions {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string();
    let file_path = path.display().to_string();
    let size = text.len() as i64;
    ResolvedUserInstructions {
        file_path: file_path.clone(),
        file_name: file_name.clone(),
        content: text.to_string(),
        bytes_read: size,
        size_bytes: size,
        truncated: false,
        sources: Some(vec![ResolvedUserInstructionSource {
            scope: UserInstructionSourceScope::User,
            file_path,
            file_name,
            content: text.to_string(),
            bytes_read: size,
            size_bytes: size,
            truncated: false,
        }]),
    }
}

/// What the request prefix is built from.
pub struct PrefixInput<'a> {
    /// The environment facts.
    pub env_info: &'a EnvInfo,
    /// The model of the request.
    pub model: &'a str,
    /// Today's date (`YYYY-MM-DD`).
    pub current_date: &'a str,
    /// The instruction file (home `CLAUDE.md` or `AGENTS.md`).
    pub instructions: Option<ResolvedUserInstructions>,
    /// A system prompt given on the command line or with `/system <text>`: ZCodium's custom
    /// system prompt, which replaces the default body.
    pub custom_system_prompt: Option<&'a str>,
    /// The tool names of the session.
    pub tool_names: Vec<String>,
    /// What the session's skill port found ([`ChatSession::skill_outcome`]); the listing goes
    /// into the prefix when the Skill tool is offered and a skill was found.
    pub skills: Option<&'a SkillLoadOutcome>,
}

/// `discoverSkillsForContext`: the skills the port finds for `working_directory`; a failed
/// discovery is an empty outcome with one `skill_scan_failed` warning.
pub fn discover_skills_for_context(
    skills: &dyn SkillPort,
    working_directory: &str,
) -> SkillLoadOutcome {
    let request = SkillDiscoverRequest {
        working_directory: working_directory.to_string(),
        roots: None,
        trace: None,
    };
    match skills.discover_skills(
        &request,
        &SkillOperationOptions::default(),
        &zc_rt::CancelToken::new(),
    ) {
        Ok(outcome) => outcome,
        Err(error) => SkillLoadOutcome {
            skills: Vec::new(),
            diagnostics: vec![SkillDiagnostic {
                code: SkillDiagnosticCode::SkillScanFailed,
                severity: SkillDiagnosticSeverity::Warning,
                message: error.message(),
                path: None,
                skill_name: None,
            }],
            total_discovered: 0,
        },
    }
}

/// The messages before the conversation: one system message (the leading system blocks joined
/// as the OpenAI-compatible adapter joins them, with no separator) and the context prefix.
pub fn request_prefix(input: PrefixInput<'_>) -> Vec<ModelMessage> {
    let mut config = ContextBuilderConfig::new(input.env_info.cwd.clone(), input.env_info.clone());
    config.model = Some(ContextModel {
        provider_id: PROVIDER_ID.to_string(),
        model_id: input.model.to_string(),
    });
    config.current_date = Some(input.current_date.to_string());
    config.user_instructions = input.instructions;
    config.custom_system_prompt = input.custom_system_prompt.map(str::to_string);
    config.guidance_tool_names = Some(input.tool_names);
    config.skills = input.skills.cloned();
    let Ok(built) = ContextBuilder::new(config).build() else {
        return Vec::new();
    };
    prefix_messages(&built)
}

/// The messages of a built context (the main agent's or a subagent's): one system message (the
/// leading system blocks joined as the OpenAI-compatible adapter joins them, with no
/// separator), then each meta user body in `<system-reminder>` tags.
pub fn prefix_messages(built: &ContextBuildResult) -> Vec<ModelMessage> {
    let mut out = Vec::new();
    let system: String = built
        .system_messages
        .iter()
        .map(|message| model_message_content_to_text(&message.content))
        .collect();
    if !system.is_empty() {
        out.push(ModelMessage::System {
            content: system,
            provider_options: None,
        });
    }
    for attachment in &built.meta_user_attachments {
        // Only the context prefix keeps a trailing newline after its closing tag.
        let trailing = if attachment.source == ContextMetaUserAttachmentSource::ContextPrefix {
            "\n"
        } else {
            ""
        };
        out.push(ModelMessage::User {
            content: Content::Text(format!(
                "<system-reminder>\n{}\n</system-reminder>{trailing}",
                attachment.content
            )),
            provider_options: None,
        });
    }
    out
}

/// A user message with plain text (as the request carries the user's prompt).
pub fn user_message(text: &str) -> ModelMessage {
    ModelMessage::User {
        content: Content::Parts(vec![UserContentPart::Text(TextPart {
            text: text.to_string(),
            provider_options: None,
        })]),
        provider_options: None,
    }
}

/// The CLI's root of subagent output files: `<storage>/cli/agents` beside the command output
/// root `<storage>/cli/exec` (the runner's `outputRootDir`; lanes/t3/background_agent_probe.ts
/// printed `<HOME>/.zcodium/cli/agents/<session>/<agent>/output.txt`). Computing it touches no
/// file.
pub fn default_agent_output_root() -> String {
    let process_env = std::env::vars().collect();
    let exec_root =
        zc_adapters::exec::execution_utils::resolve_default_output_root_dir(&process_env);
    Path::new(&exec_root)
        .parent()
        .unwrap_or_else(|| Path::new(&exec_root))
        .join("agents")
        .to_string_lossy()
        .into_owned()
}

/// Today's local date as `YYYY-MM-DD`.
pub fn current_date() -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as i64)
        .unwrap_or(0);
    let offset_s = i64::from(zc_libs::tz::Tz::local().offset_at(now_ms));
    let local_ms = now_ms + offset_s * 1000;
    zc_json::date::to_iso(local_ms)[..10].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> EnvInfo {
        EnvInfo {
            cwd: "/w".to_string(),
            platform: "linux".to_string(),
            shell: "zsh".to_string(),
            os_version: "linux 7 x64".to_string(),
            node_version: String::new(),
            is_git_repository: Some(false),
            git_branch: None,
            git_main_branch: None,
            git_user: None,
            git_status: None,
            git_status_lines: None,
            recent_commits: None,
        }
    }

    /// ZCodium builds the context once per session in its start directory
    /// (runtime/methods/context.ts `ensureContextInitialized`); a Bash `cd` changes only the
    /// directory tools start in.
    #[test]
    fn the_environment_block_keeps_the_start_directory_after_a_cd() {
        let mut session = ChatSession::new("/nonexistent-polybius-start");
        (session.working_directory_setter())("/nonexistent-polybius-start/sub");
        assert_eq!(
            session.current_directory(),
            "/nonexistent-polybius-start/sub"
        );
        assert_eq!(session.env_info.cwd, "/nonexistent-polybius-start");
        let prefix = request_prefix(PrefixInput {
            env_info: &session.env_info,
            model: "m",
            current_date: &session.current_date,
            instructions: None,
            custom_system_prompt: None,
            tool_names: vec!["Read".to_string()],
            skills: None,
        });
        let ModelMessage::System { content, .. } = &prefix[0] else {
            panic!("the prefix starts with the system message");
        };
        assert!(content.contains("Primary working directory: /nonexistent-polybius-start\n"));
        session.reset();
        assert_eq!(session.current_directory(), "/nonexistent-polybius-start");
    }

    #[test]
    fn the_prefix_is_one_system_message_and_the_context_reminder() {
        let prefix = request_prefix(PrefixInput {
            env_info: &env(),
            model: "m",
            current_date: "2026-11-26",
            instructions: Some(home_instructions(Path::new("/h/CLAUDE.md"), "be terse")),
            custom_system_prompt: None,
            tool_names: vec!["Read".to_string()],
            skills: None,
        });
        assert_eq!(prefix.len(), 2);
        let ModelMessage::System { content, .. } = &prefix[0] else {
            panic!("the first message is the system message");
        };
        assert!(content.starts_with(
            "You are ZCode, an interactive coding agent\nYou are an interactive ZCode agent"
        ));
        assert!(content.contains("- You are powered by the model named polybius/m."));
        let ModelMessage::User {
            content: Content::Text(text),
            ..
        } = &prefix[1]
        else {
            panic!("the second message is the context reminder");
        };
        assert_eq!(
            text,
            "<system-reminder>\nAs you answer the user's questions, you can use the following context:\n# agentsMd\nCodebase and user instructions are shown below. Be sure to adhere to these instructions. IMPORTANT: These instructions OVERRIDE any default behavior and you MUST follow them exactly as written.\n\nContents of /h/CLAUDE.md (user default instructions):\n\nbe terse\n\n# currentDate\nToday's date is 2026-11-26.\n\n      IMPORTANT: this context may or may not be relevant to your tasks. You should not respond to this context unless it is highly relevant to your task.\n</system-reminder>\n"
        );
        assert_eq!(current_date().len(), 10);
    }
}
