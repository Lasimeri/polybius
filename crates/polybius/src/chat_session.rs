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
//!
//! MCP (lane t2's R26): the session's servers (`chat_mcp::McpSession`) start with
//! [`ChatSession::start_mcp_from`], start again with every new or reopened session (`reset`), stop
//! with `shut_down`; a child session borrows its parent's. The question before a
//! workspace-declared server starts (decision O2) is answered through
//! [`ChatSession::mcp_questions`] and [`ChatSession::answer_mcp`]; with the yolo switch on or in
//! Unrestricted nothing asks ([`ChatSession::start_unasked_mcp`], BRIEF-16).

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use zc_adapters::context::index::{
    NodeContextSourceAdapterOptions, create_node_context_source_adapter,
};
use zc_adapters::exec::NodeExecutionAdapterOptions;
use zc_adapters::exec::bash_shell_provider::{
    EffectiveBashShellResolveOptions, resolve_effective_bash_shell_selection,
};
use zc_adapters::fs::index::{NodeFileSystemAdapter, NodeFileSystemAdapterOptions};
use zc_adapters::http::index::{
    NodeHttpClientAdapterOptions, create_node_web_fetch_http_client_adapter,
};
use zc_aisdk::prompt::{Content, ModelMessage, UserContentPart};
use zc_aisdk::types::TextPart;
use zc_contracts::config::NetworkRuntimeConfig;
use zc_contracts::interfaces::context_source_port::{
    ContextSourcePort, ContextSourceRequest, ContextSourceResolveOptions, ContextSourceSnapshot,
    ResolvedUserInstructionSource, ResolvedUserInstructions, UserInstructionSourceScope,
    UserInstructionsOptions,
};
use zc_contracts::interfaces::execution_port::ExecutionShellSelection;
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
use zc_core::permission::service::{PermissionConfig, PermissionService};
use zc_core::runtime::helpers::runtime_reminders::ReminderHistoryEntry;
use zc_core::subagent::definitions::{AgentDefinitionsSnapshot, create_agent_definitions_reader};
use zc_core::subagent::profile::{
    LoadZCodeAgentProfilesInput, LoadZCodeAgentProfilesResult, load_zcode_agent_profiles,
};
use zc_core::tool::types::ToolSessionStore;
use zc_shared::model_selection::ModelSelection;
use zc_shared::runtime_env::EnvRecord;

use crate::chat_compact::{
    AutoCompact, CompactPolicy, LastAnswerUsage, auto_compact_threshold, context_full_limit,
    context_window,
};
use crate::chat_config::{ScreenConfig, ScreenConfigInputs};
use crate::chat_mcp::{McpServers, McpSession, WorkspaceServerAnswer, WorkspaceServerQuestion};
use crate::chat_memory::Memory;
use crate::chat_store::{
    LoadedSession, RestoredItem, RestoredPart, RestoredReply, RestoredTool, RestoredToolState,
    ScreenStore, SessionFacts,
};
use zc_core::agent::read_file_state_hydrator::{
    HistoricalToolPart, ReadFileStateHydrationResult, hydrate_read_file_state,
};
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

/// The feature switches of the loaded configuration that change the session's tools (R-CFG-8),
/// as the original wires them (`lanes/t3/config_screen_probe.ts` part F): `features.subagent`
/// false leaves the runtime without a subagent port, so neither Agent nor SendMessage is
/// registered; `features.skill` or `skills.enabled` false leaves it without a skill port, so
/// Skill is not registered and no skill listing is sent. `features.compact` and
/// `features.rewind` have no consumer in the original (compaction and checkpoints work with
/// them false, probe part F), so they are not here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionFeatures {
    /// Agent and SendMessage are offered.
    pub subagent: bool,
    /// Skill is offered (and the skill listing sent when skills were found).
    pub skill: bool,
}

impl Default for SessionFeatures {
    /// Both on: the original's defaults.
    fn default() -> SessionFeatures {
        SessionFeatures {
            subagent: true,
            skill: true,
        }
    }
}

/// What a configured screen still has to do with its registry selection after the session
/// changed (BRIEF-23, `chat::apply_pending_selection`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingSelection {
    /// `/new` or `/clear`: the default for new sessions.
    New,
    /// `-c`, `--resume`, `/resume`, `/continue`, `/fork`: the reopened session and the selection
    /// it stored (its last `runtime/model_selection` entry).
    Reopened(Option<ModelSelection>),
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
    /// The environment facts of the system prompt, from the original's context source
    /// ([`context_sources`]) in the session's start directory: read when the session starts (the
    /// sidebar and the store show them) and once more before its first turn
    /// ([`ChatSession::ensure_context`]), then kept for the whole session: a Bash `cd` moves the
    /// current directory but not the environment block's `Primary working directory`.
    pub env_info: EnvInfo,
    /// The date of the context prefix, from the same snapshot.
    pub current_date: String,
    /// The environment the context source reads (`HOME` for the user's instruction file, the
    /// shell variables).
    context_env: EnvRecord,
    /// Whether the context source reads the instruction files too (the screen's sessions,
    /// [`ChatSession::with_context_source`]).
    context_instructions: bool,
    /// The runtime's `contextInitialized`: the snapshot of the first turn is taken.
    context_initialized: bool,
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
    /// The configuration's feature switches the session's tools follow (R-CFG-8); a child has
    /// its parent's.
    pub features: SessionFeatures,
    /// The original's kind of instruction files (`~/.polybius/AGENTS.md`, the nearest project
    /// `AGENTS.md`), from the snapshot [`ChatSession::env_info`] is from; they follow the
    /// screen's home file in the turn's instructions. A child has its parent's.
    pub instruction_files: Option<ResolvedUserInstructions>,
    /// The loaded configuration (R-CFG-12): an agent profile's `provider/model` runs on the
    /// registry's endpoint of that model when the configuration declares providers. `None`
    /// (every test session of [`ChatSession::new`]): a profile's model id goes to the screen's
    /// endpoint. A child has its parent's.
    pub config: Option<Arc<ScreenConfig>>,
    /// BRIEF-23: the registry selection the session runs on (provider, model, level) on a
    /// configured screen; `None` on the screen's own endpoint and while a reopened session is
    /// unbound. Shared by the clones of one screen's session; a child has its own, empty (its
    /// model comes from `chat_subagent::child_target`).
    pub selection: Arc<Mutex<Option<ModelSelection>>>,
    /// BRIEF-23: the default for new sessions on a configured screen: the start's configured
    /// selection, then every selection `/model` or `/effort` saved as the personal file's
    /// default (the original's `/new` creates its app from that file,
    /// `lanes/t3/resume_selection_probe.ts` case `effort`, E8 to E10).
    pub default_selection: Arc<Mutex<Option<ModelSelection>>>,
    /// BRIEF-23: what the screen still has to do with the selection after the session changed:
    /// set by [`ChatSession::reset`] (a new session) and by `chat::reopen_session` (a reopened
    /// one, with what it stored), taken by `chat::apply_pending_selection`.
    pub pending_selection: Arc<Mutex<Option<PendingSelection>>>,
    /// The agent listing deltas announced to the model (`agent_listing_delta` attachments; the
    /// original reads them back from its history, the screen keeps them here). A saved session
    /// must keep them with the listing's reminder, so that a resumed one does not list again.
    pub agent_listing: Arc<Mutex<Vec<AgentListingDelta>>>,
    /// The storage root whose `agents` directory (and the working directory's `.zcode/agents`)
    /// holds the user's agent profiles (BRIEF-17). Off unless the screen turns it on with
    /// [`ChatSession::with_agent_profiles`], so that no test reads the user's agent directory;
    /// the session then knows the two built-in agents only.
    pub agent_storage_root: Option<std::path::PathBuf>,
    /// What the last load of the profiles found (at the start and at every `reset`, where the
    /// original creates its app again: `/new`, `/clear`, `/resume`, `/fork`); a child shares
    /// its parent's.
    pub agent_profiles: Arc<LoadZCodeAgentProfilesResult>,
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
    /// (`ZCODE_STORAGE_DIR`, else `~/.polybius`). Nothing is written there until a background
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
    /// R26: the session's MCP servers (`None`: MCP is off, as in every test that sets none). A
    /// child session borrows its parent's (the original's `createBorrowedSubagentMcpAccess`).
    pub mcp: Option<Arc<McpSession>>,
    /// R26: where the servers come from, set by [`ChatSession::start_mcp_from`]; a new or reopened
    /// session starts them again from it (the original closes the app and creates a new one).
    /// Only the session that holds it stops the servers.
    pub mcp_launch: Option<Arc<McpLaunch>>,
}

/// R26: what starts the MCP servers of the screen's sessions, and the user's answers to
/// workspace servers in this run of the screen.
pub struct McpLaunch {
    /// The home whose `.polybius/cli/config.json` declares the user's servers (the screen:
    /// `$HOME`; a test: a scratch directory).
    pub home: Option<String>,
    /// The environment the servers inherit.
    pub env: EnvRecord,
    /// The screen's loaded configuration (a test's: loaded from its scratch home).
    config: Arc<ScreenConfig>,
    /// The first start happened (later ones read the files again).
    started: AtomicBool,
    /// The workspace servers the user answered in this run: name, declaration digest, answer.
    /// "Start once" and "always" start the server again without a question in the run's later
    /// sessions; "do not start" is not asked again in this run (a changed declaration asks).
    answers: Mutex<Vec<(String, String, WorkspaceServerAnswer)>>,
}

impl McpLaunch {
    /// The launch from the screen's loaded configuration (R-T2-CFG-2) with the environment
    /// `env`.
    pub fn from_config(config: Arc<ScreenConfig>, env: EnvRecord) -> McpLaunch {
        McpLaunch {
            home: Some(config.home().to_string()),
            env,
            config,
            started: AtomicBool::new(false),
            answers: Mutex::new(Vec::new()),
        }
    }

    fn answers(&self) -> std::sync::MutexGuard<'_, Vec<(String, String, WorkspaceServerAnswer)>> {
        self.answers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Loads the declarations for `directory` and starts the servers: every user server, every
    /// workspace server `store` trusts or the user allowed in this run. Returns the session and
    /// one notice per invalid declaration (`<file>: <path>: <message>`).
    fn start(
        &self,
        directory: &str,
        store: Option<&ScreenStore>,
    ) -> (Arc<McpSession>, Vec<String>) {
        // R-T2-CFG-2: the screen's loaded configuration for its own directory, whose
        // diagnostics are among the start notices already (shown once, not twice); another
        // directory (a reopened session's) gets a configuration of its own.
        // The first start of the screen's own directory uses the configuration the screen
        // loaded; every later start (`/new`, `/resume`: the original creates its app again and
        // reads the files again) loads the files afresh, so a changed declaration is seen.
        let config = &self.config;
        let first = !self.started.swap(true, std::sync::atomic::Ordering::SeqCst);
        let (servers, shown) = if first && config.working_directory() == directory {
            (McpServers::from_config(config), true)
        } else {
            let other = ScreenConfig::load(&ScreenConfigInputs {
                home: config.home().to_string(),
                working_directory: directory.to_string(),
                env: self.env.clone().into_iter().collect(),
                ..ScreenConfigInputs::default()
            });
            (McpServers::from_config(&other), false)
        };
        let notices = if shown {
            Vec::new()
        } else {
            servers
                .diagnostics
                .iter()
                .map(|diagnostic| match &diagnostic.path {
                    Some(path) => {
                        format!("{}: {path}: {}", diagnostic.file_path, diagnostic.message)
                    }
                    None => format!("{}: {}", diagnostic.file_path, diagnostic.message),
                })
                .collect()
        };
        let mut trusted = store
            .map(|store| store.trusted_workspace_servers(directory))
            .unwrap_or_default();
        trusted.extend(
            self.answers()
                .iter()
                .filter(|(_, _, answer)| *answer != WorkspaceServerAnswer::DoNotStart)
                .map(|(name, digest, _)| (name.clone(), digest.clone())),
        );
        let session = McpSession::start(
            servers,
            &trusted,
            self.env.clone(),
            directory,
            env!("CARGO_PKG_VERSION"),
        );
        (session, notices)
    }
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

    /// The same windows and the same automatic compaction setting, nothing else (a child
    /// session's start: a subagent uses its parent's setting; a new or reopened session).
    pub fn windows_only(&self) -> SessionCompaction {
        let mut policy = CompactPolicy::default();
        policy.set_auto_compact(self.policy.auto_compact());
        SessionCompaction {
            policy,
            window_option: self.window_option,
            server_window: self.server_window,
            ..SessionCompaction::default()
        }
    }

    /// The automatic threshold in tokens under the session's setting (R27): `None` when
    /// automatic compaction is off; never above the full limit (as
    /// `CompactPolicy::decide_with_setting` compares).
    pub fn auto_threshold(&self) -> Option<u64> {
        let window = self.window();
        auto_compact_threshold(window, self.policy.auto_compact())
            .map(|threshold| threshold.min(context_full_limit(window)))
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
        ChatSession::assemble(
            working_directory,
            crate::chat_tools_exec::ports(),
            Arc::new(crate::chat_tools_exec::screen_adapter_options),
            default_agent_output_root(),
            zc_shared::port_env::process_env(),
        )
    }

    /// R-T18-16: a session rooted at `working_directory` whose command ports are built from
    /// `options` only (never first from the process environment, as [`ChatSession::new`] followed
    /// by [`ChatSession::with_exec_options`] does: that builds the screen's default ports, whose
    /// constructor starts the cleanup of old shell snapshots under
    /// `$HOME/.polybius/cli/exec/shell-snapshots`). The subagent output root is `agents` beside
    /// the options' command output root (`<storage>/cli/agents` beside `<storage>/cli/exec`, as
    /// [`default_agent_output_root`]), and the web fetch client sees the options' environment
    /// when they give one.
    pub fn new_with_exec_options(
        working_directory: &str,
        options: impl Fn() -> NodeExecutionAdapterOptions + Send + Sync + 'static,
    ) -> ChatSession {
        let options: ExecOptions = Arc::new(options);
        let given = options();
        let env: EnvRecord = given
            .process_env
            .clone()
            .unwrap_or_else(zc_shared::port_env::process_env);
        let exec_root = given.output_root_dir.clone().unwrap_or_else(|| {
            zc_adapters::exec::execution_utils::resolve_default_output_root_dir(&env)
        });
        let agent_output_root = Path::new(&exec_root)
            .parent()
            .unwrap_or_else(|| Path::new(&exec_root))
            .join("agents")
            .to_string_lossy()
            .into_owned();
        let made = options.clone();
        let session = ChatSession::assemble(
            working_directory,
            crate::chat_tools_exec::ports_with(move || made()),
            options,
            agent_output_root,
            env,
        );
        session.admit_notices();
        session
    }

    /// The session of [`ChatSession::new`] with the given command ports, their options, the
    /// subagent output root and the web fetch client's environment.
    fn assemble(
        working_directory: &str,
        exec: crate::chat_tools_exec::ExecPorts,
        exec_options: ExecOptions,
        agent_output_root: String,
        http_env: EnvRecord,
    ) -> ChatSession {
        let context = context_sources(working_directory, &http_env, false);
        ChatSession {
            session_id: format!("sess_{}", zc_libs::ids::uuid_v4()),
            working_directory: working_directory.to_string(),
            current_directory: Arc::new(Mutex::new(working_directory.to_string())),
            exec,
            workspace_root: working_directory.to_string(),
            file_system: Arc::new(NodeFileSystemAdapter::new(
                NodeFileSystemAdapterOptions::default(),
            )),
            read_file_state: Arc::new(Mutex::new(ReadFileStateMap::new())),
            env_info: context.env_info,
            current_date: context.current_date.unwrap_or_default(),
            context_env: http_env.clone(),
            context_instructions: false,
            context_initialized: false,
            memory: Memory::off("not turned on for this session"),
            mode: Arc::new(Mutex::new(SessionMode::default())),
            plan_exit_reminder: Arc::new(AtomicBool::new(false)),
            yolo_return: Arc::new(Mutex::new(None)),
            todos: Arc::new(ScreenTodoStore::default()),
            store: None,
            store_notice: Arc::new(Mutex::new(None)),
            http_client: create_node_web_fetch_http_client_adapter(NodeHttpClientAdapterOptions {
                env: Some(http_env),
                ..NodeHttpClientAdapterOptions::default()
            }),
            reminder_history: Arc::new(Mutex::new(Vec::new())),
            permission_service: Arc::new(PermissionService::default()),
            project_permission: Arc::new(Mutex::new(PermissionRuleset::default())),
            skills: None,
            skill_outcome: None,
            features: SessionFeatures::default(),
            instruction_files: None,
            config: None,
            selection: Arc::default(),
            default_selection: Arc::default(),
            pending_selection: Arc::default(),
            agent_listing: Arc::new(Mutex::new(Vec::new())),
            agent_storage_root: None,
            agent_profiles: Arc::default(),
            child_commands: Arc::new(Mutex::new(Vec::new())),
            background_agents: Arc::default(),
            coordinator_inbox: Arc::default(),
            subagent_messages: Arc::default(),
            agent_output_root,
            exec_options,
            prompt_ledger: Arc::default(),
            titles: Arc::default(),
            compaction: Arc::default(),
            mcp: None,
            mcp_launch: None,
        }
    }

    /// R26: turns MCP on for this session and the screen's later ones, from the screen's loaded
    /// configuration (R-T2-CFG-2): the servers its user file and the working directory's project
    /// files declare start now, in parallel on their own threads (a workspace server only once
    /// the store or the user trusts it). A session that had servers stops them first. The
    /// declarations' diagnostics are the configuration's notices (the screen shows those), so
    /// this returns none for the configuration's own directory; another directory's invalid
    /// declarations are one notice each.
    pub fn start_mcp_from(&mut self, config: Arc<ScreenConfig>, env: EnvRecord) -> Vec<String> {
        self.stop_mcp();
        self.mcp_launch = Some(Arc::new(McpLaunch::from_config(config, env)));
        self.launch_mcp()
    }

    /// R-CFG-7: the permission service of the configuration's `permission` object (the
    /// original's `createZCodeApp`: allowed and disallowed tools, high-risk auto approval,
    /// medium risk in auto mode). The session's rules start empty.
    pub fn with_permission_config(mut self, config: PermissionConfig) -> ChatSession {
        self.permission_service = Arc::new(PermissionService::new(config));
        self
    }

    fn launch_mcp(&mut self) -> Vec<String> {
        let Some(launch) = self.mcp_launch.clone() else {
            return Vec::new();
        };
        let (session, notices) = launch.start(&self.working_directory, self.store.as_ref());
        self.mcp = Some(session);
        notices
    }

    /// R26: stops the session's MCP servers (every server's process tree: SIGINT, 250 ms,
    /// SIGTERM, 750 ms, SIGKILL) and joins their connect threads. A child session, which borrows
    /// its parent's servers, stops nothing.
    pub fn stop_mcp(&self) {
        if self.mcp_launch.is_some()
            && let Some(mcp) = &self.mcp
        {
            mcp.shut_down();
        }
    }

    /// R26 item 4: the workspace servers waiting for the user's word that this run has not
    /// answered yet (a server answered "do not start" stays stopped without a second question).
    pub fn mcp_questions(&self) -> Vec<WorkspaceServerQuestion> {
        let (Some(mcp), Some(launch)) = (&self.mcp, &self.mcp_launch) else {
            return Vec::new();
        };
        let answers = launch.answers();
        mcp.questions()
            .into_iter()
            .filter(|question| {
                !answers
                    .iter()
                    .any(|(name, digest, _)| *name == question.name && *digest == question.digest)
            })
            .collect()
    }

    /// R26 item 4: the user's answer to the question about workspace server `name`: kept for
    /// this run, then given to the servers ("always" is stored for the project when the screen
    /// saves). Returns the notice to show.
    pub fn answer_mcp(&self, name: &str, answer: WorkspaceServerAnswer) -> String {
        let (Some(mcp), Some(launch)) = (&self.mcp, &self.mcp_launch) else {
            return format!("MCP server is not waiting for an answer: {name}");
        };
        if let Some(question) = mcp.questions().into_iter().find(|q| q.name == name) {
            let mut answers = launch.answers();
            answers.retain(|(known, _, _)| known != name);
            answers.push((name.to_string(), question.digest, answer));
        }
        mcp.answer(name, answer, self.store.as_ref())
    }

    /// BRIEF-16, THE USER'S DECISION (yolo mode asks nothing; O2 is not in the original): with
    /// the yolo switch on (the original's guarded mode) or in Unrestricted (the original's yolo)
    /// every workspace server still waiting for the user's word is answered "start once": it
    /// starts, this run remembers it as the answer does (again after `/new`, in every mode), and
    /// nothing is stored. A server refused in this run is no longer among
    /// [`ChatSession::mcp_questions`] and stays stopped; a stored "always" never asks. In build,
    /// edit and plan mode (plan on top of guarded included) the questions stay open and this
    /// returns nothing. Returns one notice per started server: `MCP server <name> started from
    /// <file> (<screen mode label>: not asked)`. The screen calls it at every tick, before the
    /// draw, so that a start in those modes, a switch into them by any path (F5, Shift+Tab,
    /// `/mode`, `/yolo`, ExitPlanMode, a reopened session's mode) and a new session's servers
    /// never show the panel.
    pub fn start_unasked_mcp(&self) -> Vec<String> {
        let mode = self.tui_mode();
        if !matches!(mode, CollaborationMode::Guarded | CollaborationMode::Yolo) {
            return Vec::new();
        }
        let label = crate::chat_view::screen_mode_label(mode);
        self.mcp_questions()
            .into_iter()
            .filter_map(|question| {
                // `McpSession::answer` starts it, or says it no longer waits (`/mcp connect`
                // on its thread started it first; that answer is its own notice).
                let text = self.answer_mcp(&question.name, WorkspaceServerAnswer::StartOnce);
                text.starts_with("Starting MCP server ").then(|| {
                    format!(
                        "MCP server {} started from {} ({label}: not asked)",
                        question.name, question.file
                    )
                })
            })
            .collect()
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

    /// The automatic compaction setting (R27; `--auto-compact`, `POLYBIUS_AUTO_COMPACT`,
    /// `/autocompact`): kept by new and reopened sessions and handed to subagents.
    pub fn set_auto_compact(&self, setting: AutoCompact) {
        self.compaction().policy.set_auto_compact(setting);
    }

    /// The automatic compaction setting.
    pub fn auto_compact(&self) -> AutoCompact {
        self.compaction().policy.auto_compact()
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

    /// The user's order of 2026-12-01 ("Always allow should survive a restart", lane t2's R21):
    /// the project's stored rules (`project_rules` of the working directory) become the
    /// session's. Called when the store is attached and on every new or reopened session;
    /// without saving the run's own grants stay as they are.
    pub fn load_project_rules(&self) {
        let Some(rules) = self
            .store
            .as_ref()
            .and_then(|store| store.project_rules(&self.working_directory))
        else {
            return;
        };
        *self
            .project_permission
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = rules;
    }

    /// Stores "Always allow in this project" for `tool` (`allow_tool_in_project`, the original's
    /// project rule row); without saving the grant lasts for the run. A failed write is the
    /// session's store notice.
    pub fn store_project_grant(&self, tool: &str) {
        if let Some(store) = &self.store
            && let Err(text) = store.allow_tool_in_project(&self.working_directory, tool)
        {
            self.store_notice
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get_or_insert(text);
        }
    }

    /// The tools allowed in the project as a whole (rules without content), in their order.
    pub fn project_tool_grants(&self) -> Vec<String> {
        self.project_permission
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .allow
            .iter()
            .flatten()
            .filter(|rule| rule.rule_content.is_none())
            .map(|rule| rule.tool_name.clone())
            .collect()
    }

    /// Takes "Always allow in this project" for `tool` back (`remove_tool_from_project` when
    /// saving, and from the run's rules). Returns whether the tool was allowed.
    pub fn remove_project_grant(&self, tool: &str) -> Result<bool, String> {
        let allowed = self.project_tool_grants().iter().any(|name| name == tool);
        if let Some(store) = &self.store {
            store.remove_tool_from_project(&self.working_directory, tool)?;
        }
        let mut rules = self
            .project_permission
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(allow) = rules.allow.as_mut() {
            allow.retain(|rule| rule.tool_name != tool || rule.rule_content.is_some());
        }
        Ok(allowed)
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
        self.load_project_rules();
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

    /// The read-file state of a reopened session (resume.ts `hydrateReadFileStateFromSession`,
    /// R20 item 8): the saved read-file states of the completed Read, Write and Edit calls after
    /// the last compaction boundary (its kept rounds excluded, `includeCompactPreservedSegment:
    /// false`; after a compaction the live session cleared its state too), oldest first, each
    /// reply one assistant message. An Edit or Write of such a file then needs no fresh Read
    /// while the file is unchanged; the handlers' stale guard refuses it once it changed.
    pub fn restore_read_file_state(&self, loaded: &LoadedSession) -> ReadFileStateHydrationResult {
        let start = loaded
            .compactions
            .iter()
            .rev()
            .find(|compaction| compaction.summary.is_some())
            .map_or(0, |compaction| compaction.item_index);
        fn tools(reply: &RestoredReply) -> Vec<&RestoredTool> {
            reply
                .parts
                .iter()
                .filter_map(|part| match part {
                    RestoredPart::Tool(tool) => Some(tool.as_ref()),
                    _ => None,
                })
                .collect()
        }
        let replies: Vec<Vec<&RestoredTool>> = loaded
            .items
            .get(start..)
            .unwrap_or_default()
            .iter()
            .filter_map(|item| match item {
                RestoredItem::Reply(reply) => Some(tools(reply)),
                _ => None,
            })
            .collect();
        // The part's metadata as saved (`{ readFileState }`) for the original's parser.
        let metadata: Vec<Vec<Option<serde_json::Value>>> = replies
            .iter()
            .map(|tools| {
                tools
                    .iter()
                    .map(|tool| {
                        let state = tool.read_file_state.as_ref()?;
                        Some(serde_json::json!({ "readFileState": state }))
                    })
                    .collect()
            })
            .collect();
        let messages: Vec<Vec<HistoricalToolPart<'_>>> = replies
            .iter()
            .zip(&metadata)
            .map(|(tools, metadata)| {
                tools
                    .iter()
                    .zip(metadata)
                    .map(|(tool, metadata)| HistoricalToolPart {
                        id: &tool.call_id,
                        tool: &tool.tool,
                        completed: matches!(tool.state, RestoredToolState::Completed { .. }),
                        input: &tool.input,
                        metadata: metadata.as_ref(),
                    })
                    .collect()
            })
            .collect();
        let mut state = self
            .read_file_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        hydrate_read_file_state(&messages, &mut state)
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
        // R26 item 7: no MCP server outlives the screen.
        self.stop_mcp();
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
            context_env: self.context_env.clone(),
            context_instructions: self.context_instructions,
            context_initialized: true,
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
            features: self.features,
            instruction_files: self.instruction_files.clone(),
            config: self.config.clone(),
            // BRIEF-23: a child's model comes from `chat_subagent::child_target`; the screen's
            // selection state is the parent's alone.
            selection: Arc::default(),
            default_selection: Arc::default(),
            pending_selection: Arc::default(),
            agent_listing: Arc::new(Mutex::new(Vec::new())),
            agent_storage_root: self.agent_storage_root.clone(),
            agent_profiles: self.agent_profiles.clone(),
            child_commands: Arc::new(Mutex::new(Vec::new())),
            background_agents: Arc::default(),
            coordinator_inbox: Arc::default(),
            subagent_messages: Arc::default(),
            agent_output_root: self.agent_output_root.clone(),
            exec_options: self.exec_options.clone(),
            prompt_ledger: Arc::default(),
            titles: Arc::default(),
            compaction: Arc::new(Mutex::new(self.compaction().windows_only())),
            // The parent's servers, borrowed: the child neither restarts nor stops them.
            mcp: self.mcp.clone(),
            mcp_launch: None,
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

    /// (run 16) Takes back the listing deltas after the first `count`: they were announced in a
    /// prompt that was not sent.
    pub fn truncate_agent_listing(&self, count: usize) {
        self.agent_listing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .truncate(count);
    }

    /// The session with the agent profiles under `storage_root` (`<storage_root>/agents`, the
    /// working directory's `.zcode/agents`; the screen's is [`default_agent_storage_root`], a
    /// test's a scratch directory), loaded now.
    pub fn with_agent_profiles(
        mut self,
        storage_root: impl Into<std::path::PathBuf>,
    ) -> ChatSession {
        self.agent_storage_root = Some(storage_root.into());
        self.load_agent_profiles();
        self
    }

    /// Loads the agent profiles again (`createZCodeApp`'s `loadZCodeAgentProfiles`): the
    /// session's storage root and working directory; nothing while profiles are off.
    pub fn load_agent_profiles(&mut self) {
        let Some(storage_root) = &self.agent_storage_root else {
            return;
        };
        self.agent_profiles = Arc::new(load_zcode_agent_profiles(LoadZCodeAgentProfilesInput {
            storage_root,
            working_directory: Path::new(&self.working_directory),
            additional_directories: &[],
        }));
    }

    /// The agent types the session offers (`getAgentDefinitions`): the built-ins with their
    /// model overrides, then the loaded profiles, a same name replacing the earlier one.
    pub fn agent_definitions(&self) -> AgentDefinitionsSnapshot {
        create_agent_definitions_reader(
            &self.agent_profiles.profiles,
            Some(&self.agent_profiles.built_in_model_selection_overrides),
        )()
    }

    /// The screen's notices of the profiles the last load could not take as written (the
    /// original logs each as `Agent profile diagnostic` with its code, message and path; the
    /// screen has no log, so it shows one dim row per diagnostic).
    pub fn agent_profile_notices(&self) -> Vec<String> {
        self.agent_profiles
            .diagnostics
            .iter()
            .map(|diagnostic| format!("Agent profile diagnostic: {}", diagnostic.message))
            .collect()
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

    /// The session whose WebFetch client follows the configuration's `network` object (R-CFG-9,
    /// the original's `createNodeWebFetchHttpClientAdapter({ timeoutMs: network.timeout,
    /// proxyUrl, noProxy, caCertFile })`; the default timeout, 180,000 ms, is the client's own).
    pub fn with_web_fetch_network(mut self, network: &NetworkRuntimeConfig) -> ChatSession {
        self.http_client =
            create_node_web_fetch_http_client_adapter(NodeHttpClientAdapterOptions {
                env: Some(zc_shared::port_env::process_env()),
                timeout_ms: Some(network.timeout),
                proxy_url: network.http_proxy.clone(),
                no_proxy: network.no_proxy.clone(),
                ca_cert_file: network.ca_cert_file.clone(),
                ..NodeHttpClientAdapterOptions::default()
            });
        self
    }

    /// The session with the configuration's feature switches (R-CFG-8).
    pub fn with_features(mut self, features: SessionFeatures) -> ChatSession {
        self.features = features;
        self
    }

    /// The session whose context source reads `env` and the original's instruction files too
    /// (R-CFG-11).
    pub fn with_context_source(mut self, env: EnvRecord) -> ChatSession {
        self.context_env = env;
        self.context_instructions = true;
        self.take_context();
        self
    }

    /// `ensureContextInitialized` of the screen's own loop: the facts, the date and the
    /// instruction files are read before the session's first turn and kept from then on
    /// (lanes/t18/context_source_request_probe.ts: a file changed after the start and before the
    /// first prompt counts, one changed later does not).
    pub fn ensure_context(&mut self) {
        if !self.context_initialized {
            self.take_context();
            self.context_initialized = true;
        }
    }

    /// The snapshot of the original's context source, now.
    fn take_context(&mut self) {
        let context = context_sources(
            &self.working_directory,
            &self.context_env,
            self.context_instructions,
        );
        self.env_info = context.env_info;
        self.current_date = context.current_date.unwrap_or_default();
        self.instruction_files = context.user_instructions;
    }

    /// The session with the loaded configuration its agent profiles' models resolve through
    /// (R-CFG-12).
    pub fn with_config(mut self, config: Arc<ScreenConfig>) -> ChatSession {
        self.config = Some(config);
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

    /// (run 17) The mode a tool of the ported runtime switched to (EnterPlanMode, ExitPlanMode):
    /// the runtime has stored it and keeps its own exit notice, so the session only follows.
    pub fn follow_mode(&self, mode: CollaborationMode, plan_enabled: bool) {
        *self
            .mode
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = SessionMode {
            mode,
            plan_enabled: Some(plan_enabled),
            pre_plan_mode: None,
        };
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

    /// A compaction completed (compact-active.ts after `replaceMessages`): what the tools read
    /// is forgotten (`readFileState.clear()`), the reminder rules start again from the new
    /// history, the announced agent listing is the one the new history carries (`listing`, the
    /// whole listing as an initial delta; none without the Agent tool), and the kept answer usage
    /// is dropped until the next answer (the original clears kept usage).
    pub fn compacted(&self, listing: Option<AgentListingDelta>) {
        *self
            .read_file_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = ReadFileStateMap::new();
        self.reminder_history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        *self
            .agent_listing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = listing.into_iter().collect();
        self.compaction().last_answer = None;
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
        self.take_context();
        self.context_initialized = false;
        self.skill_outcome = self
            .skills
            .as_deref()
            .map(|skills| discover_skills_for_context(skills, &self.working_directory));
        // BRIEF-17: the new app loads the agent profiles again (an added, removed or changed
        // file counts from here on; between turns of one session it does not).
        self.load_agent_profiles();
        *self
            .current_directory
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = self.workspace_root.clone();
        self.admit_notices();
        // `/new`, `/resume`, `/fork`: the project's stored grants again.
        self.load_project_rules();
        // R26 item 7: the original closes the app (its MCP servers with it) and creates a new
        // one, whose servers start again.
        if self.mcp_launch.is_some() {
            self.stop_mcp();
            self.launch_mcp();
        }
        // BRIEF-23: the new app starts on the default for new sessions (a reopen replaces this
        // with the selection the session stored).
        self.set_pending_selection(PendingSelection::New);
    }

    /// The registry selection the session runs on ([`ChatSession::selection`]).
    pub fn selection(&self) -> Option<ModelSelection> {
        self.selection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Sets the registry selection the session runs on (`None`: the own endpoint, or unbound).
    pub fn set_selection(&self, selection: Option<ModelSelection>) {
        *self
            .selection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = selection;
    }

    /// The default for new sessions ([`ChatSession::default_selection`]).
    pub fn default_selection(&self) -> Option<ModelSelection> {
        self.default_selection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Sets the default for new sessions (the start's selection, or a saved one).
    pub fn set_default_selection(&self, selection: Option<ModelSelection>) {
        *self
            .default_selection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = selection;
    }

    /// Notes what the screen has to do with the selection after the session changed.
    pub fn set_pending_selection(&self, pending: PendingSelection) {
        *self
            .pending_selection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(pending);
    }

    /// Takes what the screen has to do with the selection (`None`: nothing changed).
    pub fn take_pending_selection(&self) -> Option<PendingSelection> {
        self.pending_selection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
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

/// The context of a session started in `working_directory`, from the original's context source
/// (`zc_adapters::context::index::NodeContextSourceAdapter`) asked as the original's runtime
/// asks it in `ensureContextInitialized` (core/src/runtime/methods/context.ts): the environment
/// facts with the name of the shell the Bash tool runs ([`bash_shell_selection`]), the date,
/// the project context and, with `instructions`, the user's instruction files.
pub fn context_sources(
    working_directory: &str,
    env: &EnvRecord,
    instructions: bool,
) -> ContextSourceSnapshot {
    let request = ContextSourceRequest {
        working_directory: working_directory.to_string(),
        current_date: None,
        effective_shell_display_name: Some(bash_shell_selection(env).display.name),
        env_info: None,
        user_instructions: instructions.then(|| UserInstructionsOptions {
            working_directory: working_directory.to_string(),
            project_root: None,
            priority_files: None,
            max_bytes: None,
        }),
        project_context: None,
        trace: None,
    };
    create_node_context_source_adapter(NodeContextSourceAdapterOptions {
        env: Some(env.clone()),
    })
    .resolve_context_sources(
        &request,
        &ContextSourceResolveOptions::default(),
        &zc_rt::CancelToken::new(),
    )
    .expect("the context source answers every request: a fact it cannot read is left out")
}

/// The shell the Bash tool runs in the environment `env` (create-app.ts
/// `resolveDefaultShellSelection`).
pub fn bash_shell_selection(env: &EnvRecord) -> ExecutionShellSelection {
    resolve_effective_bash_shell_selection(&EffectiveBashShellResolveOptions {
        env,
        platform: std::env::consts::OS,
        exists: None,
        override_: None,
    })
    .selection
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
    /// (run 11) The provider of the request's model line (a configured provider's own id);
    /// `None`: the screen's own [`PROVIDER_ID`].
    pub provider_id: Option<&'a str>,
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

/// The messages before the conversation: the system messages and the context prefix
/// ([`prefix_messages`]).
pub fn request_prefix(input: PrefixInput<'_>) -> Vec<ModelMessage> {
    let mut config = ContextBuilderConfig::new(input.env_info.cwd.clone(), input.env_info.clone());
    config.model = Some(ContextModel {
        provider_id: input.provider_id.unwrap_or(PROVIDER_ID).to_string(),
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

/// The messages of a built context (the main agent's or a subagent's): the system messages as the
/// builder made them (the original's runtime keeps them apart, and its token estimate rounds
/// each one up by itself: lanes/t18/compact_count_probe.ts), then each meta user body in
/// `<system-reminder>` tags. The request merges the leading system messages
/// (`chat_agent::merge_leading_system_messages`).
pub fn prefix_messages(built: &ContextBuildResult) -> Vec<ModelMessage> {
    let mut out: Vec<ModelMessage> = built
        .system_messages
        .iter()
        .map(|message| model_message_content_to_text(&message.content))
        .filter(|content| !content.is_empty())
        .map(|content| ModelMessage::System {
            content,
            provider_options: None,
        })
        .collect();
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
/// printed `<HOME>/.polybius/cli/agents/<session>/<agent>/output.txt`). Computing it touches no
/// file.
pub fn default_agent_output_root() -> String {
    let process_env = zc_shared::port_env::process_env();
    let exec_root =
        zc_adapters::exec::execution_utils::resolve_default_output_root_dir(&process_env);
    Path::new(&exec_root)
        .parent()
        .unwrap_or_else(|| Path::new(&exec_root))
        .join("agents")
        .to_string_lossy()
        .into_owned()
}

/// The storage root the CLI reads agent profiles under (`config.storage.dir` resolved:
/// `ZCODE_STORAGE_DIR` when set, else `~/.polybius`), derived from the same rule as the command
/// output root `<storage>/cli/exec`. A `storage.dir` of the user's configuration file is lane
/// t4's (lanes/t3/REQUESTS.md). Computing it touches no file.
pub fn default_agent_storage_root() -> std::path::PathBuf {
    let process_env = zc_shared::port_env::process_env();
    let exec_root =
        zc_adapters::exec::execution_utils::resolve_default_output_root_dir(&process_env);
    let exec_root = Path::new(&exec_root);
    exec_root
        .parent()
        .and_then(Path::parent)
        .unwrap_or(exec_root)
        .to_path_buf()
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
            provider_id: None,
            model: "m",
            current_date: &session.current_date,
            instructions: None,
            custom_system_prompt: None,
            tool_names: vec!["Read".to_string()],
            skills: None,
        });
        let merged = crate::chat_agent::merge_leading_system_messages(prefix);
        let ModelMessage::System { content, .. } = &merged[0] else {
            panic!("the prefix starts with the system message");
        };
        assert!(content.contains("Primary working directory: /nonexistent-polybius-start\n"));
        session.reset();
        assert_eq!(session.current_directory(), "/nonexistent-polybius-start");
    }

    #[test]
    fn the_prefix_is_the_builders_system_messages_and_the_context_reminder() {
        let prefix = request_prefix(PrefixInput {
            env_info: &env(),
            provider_id: None,
            model: "m",
            current_date: "2026-11-26",
            instructions: Some(home_instructions(Path::new("/h/CLAUDE.md"), "be terse")),
            custom_system_prompt: None,
            tool_names: vec!["Read".to_string()],
            skills: None,
        });
        // Three system messages, as the original's runtime keeps them (`systemStarts` of
        // lanes/t18/compact_count_probe.out), one on the wire.
        let starts: Vec<&str> = prefix
            .iter()
            .filter_map(|message| match message {
                ModelMessage::System { content, .. } => Some(&content[..24]),
                _ => None,
            })
            .collect();
        assert_eq!(
            starts,
            [
                "You are ZCode, an intera",
                "\nYou are an interactive ",
                "\n\n# Communicating with t"
            ]
        );
        assert_eq!(prefix.len(), 4);
        let prefix = crate::chat_agent::merge_leading_system_messages(prefix);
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
    }
}
