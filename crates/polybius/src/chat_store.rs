//! The screen's saved sessions: the session store of the original (SQLite,
//! `zc_adapters::storage::session_store`) behind the calls the chat screen makes. Lane t2 contact
//! file: lane t3's files call into it (REQUESTS R15).
//!
//! Every row is written in the shape and order ZCodium's runtime writes it, pinned by
//! `lanes/t2/session_rows_probe.ts` and `lanes/t2/session_cases_probe.ts` (a real AgentRuntime
//! on a scratch store): the session row at the first prompt (`ensureSessionPersisted`), the
//! model-selection and execution-state entries, the prompt message, the persisted reminders
//! (TodoWrite, the agent-type listing with its structured delta, lanes/t2/agent_listing_probe.ts)
//! and background notices, one assistant message per model step with its parts
//! (step-start, reasoning, text, tools pending/running/settled, step-finish), the stable
//! completion anchor of the turn's last assistant message, and the session's last outcome.
//!
//! Copies of original functions kept here for a later move (coordinator R16), each named with
//! its file: `title_from_input`, `slugify`, `project_id_from_directory`
//! (core/src/runtime/helpers/project.ts), `execution_state_entry`
//! (core/src/runtime/execution-state.ts `buildExecutionStateEntry`), `model_selection_entry`
//! (core/src/runtime/methods/turn-model.ts `persistRuntimeModelSelection`),
//! `stringify_tool_result_output`, `to_record_input` (core/src/runtime/helpers/tool-result.ts),
//! `format_resume_result`, `format_new_session_result` (cli/src/command-center/formatters.ts),
//! `session_selection_items` (cli/src/command-center/selections.ts), `short_id`, `format_time`
//! (cli/src/command-center/utils.ts), `session_db_path` (bootstrap/src/app/session-store.ts
//! `getSessionDbPath` with the env adapter's `ZCODE_` keys and file-config.adapter.ts
//! `resolvePath`).
//!
//! Deviations (decided by the coordinator or forced by the port):
//! - a store that cannot be opened, or a write that fails, stops saving for the run with one
//!   notice; the conversation goes on (the original fails the start or the turn);
//! - not written: the usage tables (model_usage, tool_usage, turn_usage), the generated title,
//!   the shell-environment entry, the session-input ledger (`sourceCommandId`,
//!   `markSessionInputPromoted`), the notices' `originMeta`;
//! - a completed tool part's metadata is `{ schemaVersion: 1 }`: the port's
//!   `ToolExecutionResult` has no `display`, `serialization` or read-file state (REQUESTS R17),
//!   so a reopened session needs a fresh Read before an Edit and its Write/Edit rows have no diff;
//! - the user config file's `storage.sessionDbPath` is not read (only the `ZCODE_` variables);
//! - bare `/resume` lists the sessions as a notice (`session_list_text`): the selection panel is
//!   not ported.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};
use zc_adapters::storage::session_store::options::SqliteSessionStoreOptions;
use zc_adapters::storage::session_store::sqlite_session_store::SqliteSessionStore;
use zc_contracts::interfaces::context_source_port::EnvInfo;
use zc_contracts::interfaces::session_port::{CollaborationMode, PortError};
use zc_contracts::interfaces::session_store_port::{
    CreateSessionInput, ListSessionsInput, MessageInfo, MessagePart, MessageWithParts,
    SessionEntryInfo, SessionInfo, SessionLastOutcome, SessionStorePort, ToolState,
    UpdateSessionInput,
};
use zc_contracts::interfaces::shared::{create_message_id, create_part_id, create_turn_id};
use zc_contracts::model::index::{ModelMessageContent, model_message_content_to_text};
use zc_contracts::tools::todo::TodoItem;
use zc_core::agent::agent_listing_metadata::{AgentListingDelta, parse_agent_listing_delta};
use zc_core::tool::types::{ToolExecutionResult, ToolSessionStore};

/// The version the original CLI stamps on its sessions: `__CLI_VERSION__` of
/// packages/cli/scripts/build.mjs = the version of apps/zcode-cli/package.json of the source this
/// port is made from (pinned by `lanes/t2/session_cases_probe.ts d5`).
pub const ZCODIUM_CLI_VERSION: &str = "0.17.0";

/// The provider id of the screen's endpoint. ZCodium has no fixed id for a user-defined OpenAI
/// chat-completions provider (the user names it in the config file; probe case `d2`), so the
/// coordinator's name is used.
pub const SCREEN_PROVIDER_ID: &str = "polybius-endpoint";

/// `this.config.agentName ?? "zcode-agent"`.
const AGENT_NAME: &str = "zcode-agent";

/// `DefaultConfig.storage.sessionDbPath` (contracts/src/config/index.ts).
pub const DEFAULT_SESSION_DB_PATH: &str = "~/.zcodium/cli/db/db.sqlite";

/// cli/src/run.ts: both options given.
pub const RESUME_CONTINUE_CONFLICT: &str = "--resume and --continue cannot be used together.";

const SESSION_ENTRY_MODEL_SELECTION: &str = "runtime/model_selection";
/// The source of the agent-type listing (`agent_listing_delta`).
const AGENT_LISTING_SOURCE: &str = "agent_listing_delta";
const SESSION_ENTRY_EXECUTION_STATE: &str = "runtime/execution_state";

/// cli/src/resume.ts: `--continue` without a session of the directory.
pub fn no_resumable_session(cwd: &str) -> String {
    format!("No resumable session found for {cwd}")
}

/// The notice when the store cannot be opened (the screen then runs unsaved).
pub fn open_failed_notice(reason: &str) -> String {
    format!("Sessions are not saved: {reason}")
}

/// The notice when a write fails (saving stops for the run).
pub fn saving_stopped_notice(reason: &str) -> String {
    format!("Saving this session stopped: {reason}")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

// ---------------------------------------------------------------------------------------------
// The data root
// ---------------------------------------------------------------------------------------------

/// `getSessionDbPath(createConfig({ env }))`: `ZCODE_SESSION_DB_PATH` or `ZCODE_SESSION_DB` (the
/// one later in the environment wins, as the env adapter walks `Object.entries(env)`; an empty
/// value is not set), else `~/.zcodium/cli/db/db.sqlite`; `~/` is the home directory, any other
/// relative path is resolved against `cwd` (`resolvePath`). `vars` is the environment in its
/// order (`std::env::vars()`); `home` is the home directory (`os.homedir()`).
pub fn session_db_path(
    vars: &[(String, String)],
    home: Option<&str>,
    cwd: &str,
) -> Result<String, String> {
    let mut configured: Option<&str> = None;
    for (key, value) in vars {
        if key == "ZCODE_SESSION_DB_PATH" || key == "ZCODE_SESSION_DB" {
            configured = Some(value);
        }
    }
    let configured = configured
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_SESSION_DB_PATH);
    if let Some(rest) = configured.strip_prefix("~/") {
        let home = home.ok_or_else(|| {
            "A system error occurred: uv_os_homedir returned ENOENT (no such file or directory)"
                .to_string()
        })?;
        return Ok(posix_normalize(&format!("{home}/{rest}")));
    }
    if configured.starts_with('/') {
        Ok(posix_normalize(configured))
    } else {
        Ok(posix_normalize(&format!("{cwd}/{configured}")))
    }
}

/// Node's `path.resolve` / `path.join` normalisation of an absolute POSIX path.
fn posix_normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    format!("/{}", parts.join("/"))
}

// ---------------------------------------------------------------------------------------------
// Copies of the original's helpers (R16)
// ---------------------------------------------------------------------------------------------

/// core/src/runtime/helpers/project.ts `titleFromInput`.
pub fn title_from_input(input: &str) -> String {
    let mut compact = String::new();
    let mut in_space = false;
    for ch in input.chars() {
        if zc_json::number::is_js_whitespace(ch) {
            in_space = true;
        } else {
            if in_space && !compact.is_empty() {
                compact.push(' ');
            }
            in_space = false;
            compact.push(ch);
        }
    }
    if compact.is_empty() {
        return "Untitled session".to_string();
    }
    if zc_json::utf16::len(&compact) <= 60 {
        compact
    } else {
        format!("{}...", zc_json::utf16::slice(&compact, 0, 57))
    }
}

/// core/src/runtime/helpers/project.ts `slugify`.
pub fn slugify(value: &str) -> String {
    let lower = value.to_lowercase();
    let mut slug = String::new();
    let mut in_run = false;
    for ch in lower.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '_' | '-') {
            slug.push(ch);
            in_run = false;
        } else if !in_run {
            slug.push('-');
            in_run = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "session".to_string()
    } else {
        trimmed.to_string()
    }
}

/// core/src/runtime/helpers/project.ts `projectIdFromDirectory` (`createProjectId` adds `proj_`).
pub fn project_id_from_directory(directory: &str) -> String {
    let slug = zc_json::utf16::slice(&slugify(directory), 0, 80);
    if slug.is_empty() {
        "proj_default".to_string()
    } else {
        format!("proj_{slug}")
    }
}

fn mode_value(mode: CollaborationMode) -> Value {
    serde_json::to_value(mode).unwrap_or(Value::Null)
}

/// core/src/runtime/execution-state.ts `buildExecutionStateEntry`.
fn execution_state_entry(session_id: &str, mode: CollaborationMode, plan: bool) -> Value {
    let now = now_ms();
    json!({
        "id": format!("{session_id}:runtime-execution-state"),
        "sessionID": session_id,
        "type": SESSION_ENTRY_EXECUTION_STATE,
        "touchSession": false,
        "time": { "created": now, "updated": now },
        "data": { "mode": mode_value(mode), "planEnabled": plan },
    })
}

fn model_selection(model_id: &str) -> Value {
    json!({ "providerId": SCREEN_PROVIDER_ID, "modelId": model_id })
}

/// core/src/runtime/methods/turn-model.ts `persistRuntimeModelSelection`.
fn model_selection_entry(session_id: &str, model_id: &str) -> Value {
    let now = now_ms();
    json!({
        "id": format!("{session_id}:runtime-model-selection"),
        "sessionID": session_id,
        "type": SESSION_ENTRY_MODEL_SELECTION,
        "touchSession": false,
        "time": { "created": now, "updated": now },
        // The logical selection: the storage adapter wraps it in `{ modelSelection }` on write
        // and unwraps it on read (repositories/session_entries.rs, as the original's).
        "data": model_selection(model_id),
    })
}

/// core/src/runtime/helpers/tool-result.ts `toRecordInput`.
fn to_record_input(input: &Value) -> Value {
    match input {
        Value::Object(_) => input.clone(),
        other => json!({ "value": other }),
    }
}

/// core/src/runtime/helpers/tool-result.ts `stringifyToolResultOutput` (a `null` output is the
/// port's absent output: "").
pub fn stringify_tool_result_output(result: &ToolExecutionResult) -> String {
    if let Some(content) = &result.model_content {
        return model_message_content_to_text(content);
    }
    let failed = result
        .error
        .as_ref()
        .filter(|error| !result.success && !error.message.is_empty());
    if let Some(error) = failed {
        return error.message.clone();
    }
    match &result.output {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => zc_json::stringify::to_string(other),
    }
}

// ---------------------------------------------------------------------------------------------
// Rows to contract types
// ---------------------------------------------------------------------------------------------

fn row_error(what: &str, error: serde_json::Error) -> PortError {
    PortError::failed(format!("{what} row: {error}"))
}

fn to_message(value: Value) -> Result<MessageInfo, PortError> {
    if value.get("role").and_then(Value::as_str) == Some("assistant") {
        serde_json::from_value(value)
            .map(MessageInfo::Assistant)
            .map_err(|error| row_error("assistant message", error))
    } else {
        serde_json::from_value(value)
            .map(MessageInfo::User)
            .map_err(|error| row_error("user message", error))
    }
}

fn to_part(value: Value) -> Result<MessagePart, PortError> {
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let part = match kind.as_str() {
        "text" => serde_json::from_value(value).map(MessagePart::Text),
        "reasoning" => serde_json::from_value(value).map(MessagePart::Reasoning),
        "step-start" => serde_json::from_value(value).map(MessagePart::StepStart),
        "step-finish" => serde_json::from_value(value).map(MessagePart::StepFinish),
        "tool" => serde_json::from_value(value).map(MessagePart::Tool),
        other => return Err(PortError::failed(format!("unknown part type {other}"))),
    };
    part.map_err(|error| row_error(&kind, error))
}

fn to_entry(value: Value) -> Result<SessionEntryInfo, PortError> {
    serde_json::from_value(value).map_err(|error| row_error("session entry", error))
}

// ---------------------------------------------------------------------------------------------
// The store
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Shared {
    /// A write failed: nothing is written for the rest of the run (D3).
    stopped: bool,
    /// The notice of a stop that happened where no caller could show it (the session port).
    notice: Option<String>,
    /// Sessions whose row exists (`sessionPersisted`).
    persisted: HashSet<String>,
    /// Todo lists kept in memory once saving stopped.
    todos: HashMap<String, Vec<TodoItem>>,
}

/// What a session's rows carry, as the screen knows it when a call is made.
#[derive(Debug, Clone)]
pub struct SessionFacts {
    /// `sess_<uuid>`.
    pub session_id: String,
    /// The directory the session started in (session directory and path, `path.root`).
    pub start_directory: String,
    /// The current directory (`path.cwd`, moves with a Bash `cd`).
    pub cwd: String,
    /// The endpoint's model id.
    pub model_id: String,
    /// The permission mode.
    pub mode: CollaborationMode,
    /// Plan mode is on.
    pub plan_enabled: bool,
    /// The environment facts of the request prefix (`contextSnapshot.envInfo`).
    pub env_info: Option<EnvInfo>,
    /// The names of the tools offered, in the request's order (`tools`).
    pub tool_names: Vec<String>,
}

impl SessionFacts {
    fn tools(&self) -> Value {
        Value::Object(
            self.tool_names
                .iter()
                .map(|name| (name.clone(), Value::Bool(true)))
                .collect(),
        )
    }
}

/// The session database, opened once for the screen's run.
#[derive(Clone)]
pub struct ScreenStore {
    store: Arc<SqliteSessionStore>,
    shared: Arc<Mutex<Shared>>,
}

impl std::fmt::Debug for ScreenStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScreenStore")
            .field("path", &self.store.get_database_path())
            .finish_non_exhaustive()
    }
}

/// The counts of `formatResumeResult`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResumeCounts {
    /// Messages applied to the conversation.
    pub applied_message_count: usize,
    /// Messages saved.
    pub message_count: usize,
    /// Parts saved.
    pub part_count: usize,
    /// Tool parts left pending or running.
    pub interrupted_tool_count: usize,
}

/// A tool call of a reopened session.
#[derive(Debug, Clone, PartialEq)]
pub struct RestoredTool {
    /// The call id.
    pub call_id: String,
    /// The tool.
    pub tool: String,
    /// The input.
    pub input: Value,
    /// How it ended.
    pub state: RestoredToolState,
}

/// How a saved tool call ended.
#[derive(Debug, Clone, PartialEq)]
pub enum RestoredToolState {
    /// Completed: what the model read.
    Completed {
        /// The output.
        output: String,
    },
    /// Failed: the row's message and, when saved, what the model read.
    Error {
        /// The error.
        error: String,
        /// The model's text (`metadata.modelContent`).
        model_content: Option<String>,
    },
    /// Left pending or running (the run ended during the call).
    Interrupted,
}

impl RestoredToolState {
    /// What the model read for this call.
    pub fn model_text(&self) -> String {
        match self {
            RestoredToolState::Completed { output } => output.clone(),
            RestoredToolState::Error {
                error,
                model_content,
            } => model_content.clone().unwrap_or_else(|| error.clone()),
            RestoredToolState::Interrupted => String::new(),
        }
    }
}

/// One part of a reopened reply, in saved order.
#[derive(Debug, Clone, PartialEq)]
pub enum RestoredPart {
    /// A saved system reminder (`todo_reminder`, a mid-turn `task_notification`, or another
    /// program's synthetic message).
    Reminder {
        /// The source.
        source: String,
        /// The body.
        body: String,
    },
    /// The user's input a tool result handed to the turn (a follow-up).
    FollowUp(String),
    /// A model step begins.
    StepStarted,
    /// Reasoning.
    Reasoning(String),
    /// Answer text.
    Text(String),
    /// A tool call.
    Tool(RestoredTool),
    /// A model step ended.
    StepFinished {
        /// The finish reason.
        reason: String,
    },
}

/// One reopened reply.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RestoredReply {
    /// The parts.
    pub parts: Vec<RestoredPart>,
    /// The error of its last failed step ("Turn was cancelled." after an Escape).
    pub error: Option<String>,
}

/// One item of a reopened conversation.
#[derive(Debug, Clone, PartialEq)]
pub enum RestoredItem {
    /// The user's prompt.
    User(String),
    /// Completion notices that started a turn while none ran.
    TaskNotice(String),
    /// What the model answered.
    Reply(RestoredReply),
}

/// A reopened session.
#[derive(Debug, Clone)]
pub struct LoadedSession {
    /// The session row.
    pub info: SessionInfo,
    /// The conversation.
    pub items: Vec<RestoredItem>,
    /// The todo list.
    pub todos: Vec<TodoItem>,
    /// The saved mode and plan flag.
    pub mode: Option<(CollaborationMode, bool)>,
    /// The saved model id.
    pub model: Option<String>,
    /// The counts of the resume answer.
    pub counts: ResumeCounts,
    /// The agent-listing deltas announced to the model, in saved order (the structured
    /// `runtimeMessage.agentListingDelta` of each `agent_listing_delta` part, validated as the
    /// original's history hydrator validates it; a malformed one counts as none). The screen
    /// hands each to `ChatSession::record_agent_listing`, so a reopened session lists the agent
    /// types again only when they changed (lanes/t2/agent_listing_probe.ts phases B, C, D).
    pub agent_listing: Vec<AgentListingDelta>,
}

impl ScreenStore {
    /// Opens (creating when needed) and migrates the database (`SqliteSessionStore.openStartup`).
    pub fn open(db_path: &str) -> Result<ScreenStore, String> {
        let options = SqliteSessionStoreOptions {
            db_path: Some(db_path.to_string()),
            ..SqliteSessionStoreOptions::default()
        };
        let store = SqliteSessionStore::open(&options, None).map_err(|error| error.to_string())?;
        Ok(ScreenStore {
            store: Arc::new(store),
            shared: Arc::new(Mutex::new(Shared::default())),
        })
    }

    /// The database file.
    pub fn path(&self) -> &str {
        self.store.get_database_path()
    }

    /// False once a write failed (nothing more is written in this run).
    pub fn saving(&self) -> bool {
        !self.shared().stopped
    }

    /// The notice of a stop that happened inside the session port (show it once).
    pub fn take_notice(&self) -> Option<String> {
        self.shared().notice.take()
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn port(&self) -> &dyn SessionStorePort {
        self.store.as_ref()
    }

    /// Runs one write unless saving stopped. The first failure stops saving and comes back as
    /// the notice to show; later calls do nothing.
    fn write(
        &self,
        op: impl FnOnce(&dyn SessionStorePort) -> Result<(), PortError>,
    ) -> Result<(), String> {
        if self.shared().stopped {
            return Ok(());
        }
        op(self.port()).map_err(|error| {
            self.shared().stopped = true;
            saving_stopped_notice(&error.message())
        })
    }

    fn save_message(&self, value: Value) -> Result<(), String> {
        self.write(|store| store.save_message(&to_message(value)?, None))
    }

    fn save_part(&self, value: Value) -> Result<(), String> {
        self.write(|store| store.save_part(&to_part(value)?, None))
    }

    fn save_entry(&self, value: Value) -> Result<(), String> {
        self.write(|store| store.save_session_entry(&to_entry(value)?))
    }

    fn is_persisted(&self, session_id: &str) -> bool {
        if self.shared().persisted.contains(session_id) {
            return true;
        }
        let saved = matches!(
            self.port().get_session(&session_id.to_string()),
            Ok(Some(_))
        );
        if saved {
            self.shared().persisted.insert(session_id.to_string());
        }
        saved
    }

    /// `ensureSessionPersisted`: the session row and its two entries, at the first prompt.
    fn ensure_session(&self, facts: &SessionFacts, input: &str) -> Result<(), String> {
        if !self.saving() || self.is_persisted(&facts.session_id) {
            return Ok(());
        }
        let row = json!({
            "id": facts.session_id,
            "projectID": project_id_from_directory(&facts.start_directory),
            "traceID": zc_libs::ids::uuid_v4(),
            "slug": slugify(&facts.session_id),
            "directory": facts.start_directory,
            "path": facts.start_directory,
            "title": title_from_input(input),
            "titleSource": "first_input",
            "version": ZCODIUM_CLI_VERSION,
            "permission": { "mode": mode_value(facts.mode) },
        });
        self.write(|store| {
            let input: CreateSessionInput =
                serde_json::from_value(row).map_err(|error| row_error("session", error))?;
            store.create_session(&input).map(|_| ())
        })?;
        self.save_entry(model_selection_entry(&facts.session_id, &facts.model_id))?;
        self.save_entry(execution_state_entry(
            &facts.session_id,
            facts.mode,
            facts.plan_enabled,
        ))?;
        self.shared().persisted.insert(facts.session_id.clone());
        Ok(())
    }

    /// `applyRuntimeExecutionState`: the mode and plan flag, once the session row exists. Call it
    /// before changing the mode in memory (a failure leaves the mode as it was).
    pub fn set_execution_state(
        &self,
        session_id: &str,
        mode: CollaborationMode,
        plan_enabled: bool,
    ) -> Result<(), String> {
        if !self.saving() || !self.is_persisted(session_id) {
            return Ok(());
        }
        self.save_entry(execution_state_entry(session_id, mode, plan_enabled))
    }

    /// `persistRuntimeModelSelection` after a model switch, once the session row exists.
    pub fn set_model(&self, session_id: &str, model_id: &str) -> Result<(), String> {
        if !self.saving() || !self.is_persisted(session_id) {
            return Ok(());
        }
        self.save_entry(model_selection_entry(session_id, model_id))
    }

    /// `listZCodeSessions`: the newest root sessions of `directory` (exact match), newest first.
    pub fn list_sessions(&self, directory: &str, limit: i64) -> Result<Vec<SessionInfo>, String> {
        let input = ListSessionsInput {
            directory: Some(directory.to_string()),
            limit: Some(limit),
            roots: Some(true),
            ..ListSessionsInput::default()
        };
        self.port()
            .list_sessions(&input)
            .map_err(|error| error.message())
    }

    /// `resolveLatestSession` (`--continue`, `/continue`).
    pub fn latest_session(&self, directory: &str) -> Result<Option<SessionInfo>, String> {
        Ok(self.list_sessions(directory, 1)?.into_iter().next())
    }

    /// The session port of the tools: todos through the todo table (kept in memory once saving
    /// stopped), `get_session` and `messages` for ReadSessionContext.
    pub fn session_port(&self) -> Arc<dyn ToolSessionStore> {
        Arc::new(ScreenSessionPort {
            store: self.clone(),
        })
    }

    /// A recorder for one turn of `session_id`.
    pub fn begin_turn(&self, session_id: &str) -> TurnRecorder {
        TurnRecorder {
            store: self.clone(),
            session_id: session_id.to_string(),
            turn_id: create_turn_id(None),
            round_start: None,
            ordered: Vec::new(),
            rounds: 0,
            step: None,
            last_assistant: None,
            tools: HashMap::new(),
            declared: 0,
        }
    }

    /// Reopens a saved session (`resumeFromStore` + the transcript): "Session not found: <id>"
    /// when there is none or it was deleted.
    pub fn load(&self, session_id: &str) -> Result<LoadedSession, String> {
        let id = session_id.to_string();
        let not_found = || format!("Session not found: {session_id}");
        let info = self
            .port()
            .get_session(&id)
            .map_err(|error| error.message())?
            .filter(|info| info.time.deleted.is_none())
            .ok_or_else(not_found)?;
        let messages = self.port().messages(&id).map_err(|error| error.message())?;
        let todos = self
            .port()
            .read_todos(&id)
            .map_err(|error| error.message())?;
        let entry = |kind: &str| -> Result<Option<Value>, String> {
            Ok(self
                .port()
                .session_entries(&id, Some(kind))
                .map_err(|error| error.message())?
                .into_iter()
                .last()
                .map(|entry| entry.data))
        };
        let mode = entry(SESSION_ENTRY_EXECUTION_STATE)?.and_then(|data| {
            let mode = serde_json::from_value(data.get("mode")?.clone()).ok()?;
            Some((mode, data.get("planEnabled")?.as_bool().unwrap_or(false)))
        });
        let model = entry(SESSION_ENTRY_MODEL_SELECTION)?
            .and_then(|data| Some(data.get("modelId")?.as_str()?.to_string()));
        let (items, counts) = restore_items(&messages);
        let agent_listing = restore_agent_listing(&messages);
        self.shared().persisted.insert(id);
        Ok(LoadedSession {
            info,
            items,
            todos,
            mode,
            model,
            counts,
            agent_listing,
        })
    }
}

/// The announced agent-listing deltas of saved messages (session-history-hydrator.ts
/// `runtimeMessageMetadataFromPartMetadata`: a text part whose `metadata.runtimeMessage` has the
/// source `agent_listing_delta` and a delta `parseAgentListingDelta` accepts).
fn restore_agent_listing(messages: &[MessageWithParts]) -> Vec<AgentListingDelta> {
    messages
        .iter()
        .filter(|message| matches!(message.info, MessageInfo::User(_)))
        .flat_map(|message| message.parts.iter())
        .filter_map(|part| {
            let MessagePart::Text(text) = part else {
                return None;
            };
            let runtime = text.metadata.as_ref()?.get("runtimeMessage")?;
            if runtime.get("source")?.as_str()? != AGENT_LISTING_SOURCE {
                return None;
            }
            parse_agent_listing_delta(runtime.get("agentListingDelta")?)
        })
        .collect()
}

fn text_of(parts: &[MessagePart]) -> String {
    parts
        .iter()
        .filter_map(|part| match part {
            MessagePart::Text(text) => Some(text.text.as_str()),
            _ => None,
        })
        .collect()
}

fn meta_str<'a>(metadata: &'a Option<Map<String, Value>>, key: &str) -> Option<&'a str> {
    metadata.as_ref()?.get(key)?.as_str()
}

/// Saved messages to the screen's items (one reply per round of model steps).
fn restore_items(messages: &[MessageWithParts]) -> (Vec<RestoredItem>, ResumeCounts) {
    let mut items = Vec::new();
    let mut reply: Option<RestoredReply> = None;
    let mut counts = ResumeCounts {
        applied_message_count: messages.len(),
        message_count: messages.len(),
        ..ResumeCounts::default()
    };
    for message in messages {
        counts.part_count += message.parts.len();
        match &message.info {
            MessageInfo::User(user) => {
                let text = text_of(&message.parts);
                let source = meta_str(&user.metadata, "source")
                    .map(str::to_string)
                    .or_else(|| user.semantics.as_ref().and_then(|s| s.source.clone()));
                if user.synthetic != Some(true) {
                    let guide = meta_str(&user.metadata, "turnSteerDelivery") == Some("guide");
                    match reply.as_mut() {
                        Some(open) if guide => open.parts.push(RestoredPart::FollowUp(text)),
                        _ => {
                            items.extend(reply.take().map(RestoredItem::Reply));
                            items.push(RestoredItem::User(text));
                            reply = Some(RestoredReply::default());
                        }
                    }
                } else if source.as_deref() == Some("background_task")
                    && meta_str(&user.metadata, "inputPresentation") == Some("task_notification")
                {
                    items.extend(reply.take().map(RestoredItem::Reply));
                    items.push(RestoredItem::TaskNotice(text));
                    reply = Some(RestoredReply::default());
                } else {
                    let source = match source.as_deref() {
                        Some("background_task") => "task_notification".to_string(),
                        Some(other) => other.to_string(),
                        None => String::new(),
                    };
                    reply
                        .get_or_insert_with(RestoredReply::default)
                        .parts
                        .push(RestoredPart::Reminder { source, body: text });
                }
            }
            MessageInfo::Assistant(assistant) => {
                let open = reply.get_or_insert_with(RestoredReply::default);
                open.parts.push(RestoredPart::StepStarted);
                for part in &message.parts {
                    match part {
                        MessagePart::Reasoning(reasoning) => {
                            open.parts
                                .push(RestoredPart::Reasoning(reasoning.text.clone()));
                        }
                        MessagePart::Text(text) => {
                            open.parts.push(RestoredPart::Text(text.text.clone()));
                        }
                        MessagePart::StepFinish(finish) => {
                            open.parts.push(RestoredPart::StepFinished {
                                reason: finish.reason.clone(),
                            });
                        }
                        MessagePart::Tool(tool) => {
                            let (input, state) = match &tool.state {
                                ToolState::Completed(done) => (
                                    done.input.clone(),
                                    RestoredToolState::Completed {
                                        output: done.output.clone(),
                                    },
                                ),
                                ToolState::Error(failed) => (
                                    failed.input.clone(),
                                    RestoredToolState::Error {
                                        error: failed.error.clone(),
                                        model_content: meta_str(&failed.metadata, "modelContent")
                                            .map(str::to_string),
                                    },
                                ),
                                ToolState::Pending(pending) => {
                                    counts.interrupted_tool_count += 1;
                                    (pending.input.clone(), RestoredToolState::Interrupted)
                                }
                                ToolState::Running(running) => {
                                    counts.interrupted_tool_count += 1;
                                    (running.input.clone(), RestoredToolState::Interrupted)
                                }
                            };
                            open.parts.push(RestoredPart::Tool(RestoredTool {
                                call_id: tool.call_id.clone(),
                                tool: tool.tool.clone(),
                                input: Value::Object(input),
                                state,
                            }));
                        }
                        _ => {}
                    }
                }
                if let Some(error) = &assistant.error {
                    let message = error
                        .data
                        .as_ref()
                        .and_then(|data| data.get("message"))
                        .and_then(Value::as_str)
                        .unwrap_or(&error.name);
                    open.error = Some(message.to_string());
                }
            }
        }
    }
    items.extend(reply.map(RestoredItem::Reply));
    (items, counts)
}

/// The tools' session port over the store.
struct ScreenSessionPort {
    store: ScreenStore,
}

impl ToolSessionStore for ScreenSessionPort {
    fn read_todos(&self, session_id: &str) -> Result<Vec<TodoItem>, PortError> {
        if let Some(list) = self.store.shared().todos.get(session_id) {
            return Ok(list.clone());
        }
        self.store.port().read_todos(&session_id.to_string())
    }

    fn update_todos(&self, session_id: &str, todos: &[TodoItem]) -> Result<(), PortError> {
        if self.store.saving() {
            let written = self
                .store
                .port()
                .update_todos(&session_id.to_string(), todos);
            match written {
                Ok(()) => return Ok(()),
                Err(error) => {
                    let mut shared = self.store.shared();
                    shared.stopped = true;
                    shared.notice = Some(saving_stopped_notice(&error.message()));
                }
            }
        }
        self.store
            .shared()
            .todos
            .insert(session_id.to_string(), todos.to_vec());
        Ok(())
    }

    fn get_session(&self, session_id: &str) -> Result<Option<SessionInfo>, PortError> {
        self.store.port().get_session(&session_id.to_string())
    }

    fn messages(&self, session_id: &str) -> Result<Vec<MessageWithParts>, PortError> {
        self.store.port().messages(&session_id.to_string())
    }
}

// ---------------------------------------------------------------------------------------------
// The turn recorder
// ---------------------------------------------------------------------------------------------

/// The token usage of one model step (`toTokenUsageInfo`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StepUsage {
    /// Prompt tokens.
    pub input: i64,
    /// Completion tokens.
    pub output: i64,
    /// The total, when the endpoint sent one.
    pub total: Option<i64>,
    /// Reasoning tokens.
    pub reasoning: i64,
    /// Cache reads.
    pub cache_read: i64,
    /// Cache writes.
    pub cache_write: i64,
}

impl StepUsage {
    fn tokens(&self) -> Value {
        let mut tokens = Map::new();
        if let Some(total) = self.total {
            tokens.insert("total".to_string(), json!(total));
        }
        tokens.insert("input".to_string(), json!(self.input));
        tokens.insert("output".to_string(), json!(self.output));
        tokens.insert("reasoning".to_string(), json!(self.reasoning));
        tokens.insert(
            "cache".to_string(),
            json!({ "read": self.cache_read, "write": self.cache_write }),
        );
        Value::Object(tokens)
    }
}

/// How a turn ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnOutcome {
    /// It finished.
    Completed,
    /// The user stopped it (Escape, exit).
    Interrupted,
    /// The endpoint or the loop failed, with the message.
    Failed(String),
}

struct ToolSlot {
    part_id: String,
    message_id: String,
    tool: String,
    input: Value,
    declaration_index: i64,
    started: i64,
}

/// Writes one turn as it happens, in the original's order. Every call returns the notice to
/// show when this write failed (saving stops; later calls do nothing).
pub struct TurnRecorder {
    store: ScreenStore,
    session_id: String,
    turn_id: String,
    /// The user-side message that opened the current round (prompt, follow-up, idle notice).
    round_start: Option<String>,
    /// Message ids written since the round started, in order.
    ordered: Vec<String>,
    /// Model steps finished in this turn (`historyRoundCount`).
    rounds: i64,
    /// The open step's assistant message.
    step: Option<Value>,
    /// The last assistant message written.
    last_assistant: Option<Value>,
    tools: HashMap<String, ToolSlot>,
    declared: i64,
}

impl std::fmt::Debug for TurnRecorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnRecorder")
            .field("rounds", &self.rounds)
            .finish_non_exhaustive()
    }
}

/// The rows of one synthetic user message (synthetic-notice-metadata.ts builders).
struct SyntheticShape {
    message_metadata: Value,
    part_metadata: Value,
    semantics: Value,
    anchor: Value,
}

/// `buildSyntheticUserNoticeSemantics` for a model-only message.
fn hidden_semantics(kind: &str, source: &str) -> Value {
    json!({
        "origin": "agent_runtime",
        "kind": kind,
        "source": source,
        "uiVisibility": "hidden",
        "providerVisibility": "visible",
        "transcriptVisibility": "hidden",
    })
}

impl TurnRecorder {
    fn new_message_id(&mut self) -> String {
        let id = create_message_id(None);
        self.ordered.push(id.clone());
        id
    }

    fn user_message(
        &mut self,
        facts: &SessionFacts,
        text: &str,
        guide: bool,
    ) -> Result<(), String> {
        let created = now_ms();
        let id = create_message_id(None);
        let mut message = json!({
            "id": id,
            "sessionID": self.session_id,
            "role": "user",
            "time": { "created": created },
            "agent": AGENT_NAME,
            "modelSelection": model_selection(&facts.model_id),
            "semantics": {
                "origin": "real_user",
                "kind": "user_prompt",
                "uiVisibility": "visible",
                "providerVisibility": "visible",
                "transcriptVisibility": "visible",
            },
            "anchor": { "turnId": self.turn_id, "origin": "realUser" },
            "tools": facts.tools(),
        });
        if let Some(env_info) = &facts.env_info {
            message["contextSnapshot"] = json!({ "envInfo": env_info });
        }
        if guide {
            message["metadata"] = json!({ "turnSteerDelivery": "guide" });
        }
        self.round_start = Some(id.clone());
        self.ordered = vec![id.clone()];
        self.store.save_message(message)?;
        self.store.save_part(json!({
            "id": create_part_id(None),
            "sessionID": self.session_id,
            "messageID": id,
            "type": "text",
            "text": text,
            "time": { "start": created, "end": created },
        }))
    }

    /// The user's prompt (`persistUserPrompt`), untrimmed; the session row and its entries
    /// first when this is the session's first prompt.
    pub fn user_prompt(&mut self, facts: &SessionFacts, text: &str) -> Result<(), String> {
        self.store.ensure_session(facts, text)?;
        self.user_message(facts, text, false)
    }

    /// The user's input a tool result handed to the turn (a plan review's feedback): a real
    /// user prompt with `metadata.turnSteerDelivery = "guide"`, after the step's assistant
    /// message; the next step's parent.
    pub fn follow_up(&mut self, facts: &SessionFacts, text: &str) -> Result<(), String> {
        self.user_message(facts, text, true)
    }

    /// `persistSyntheticUserNoticeForSession`.
    fn synthetic(
        &mut self,
        facts: &SessionFacts,
        shape: SyntheticShape,
        source: &str,
        body: &str,
    ) -> Result<(), String> {
        let SyntheticShape {
            message_metadata,
            part_metadata,
            semantics,
            anchor,
        } = shape;
        let created = now_ms();
        let id = self.new_message_id();
        self.store.save_message(json!({
            "id": id,
            "sessionID": self.session_id,
            "role": "user",
            "time": { "created": created },
            "agent": AGENT_NAME,
            "metadata": message_metadata,
            "modelSelection": model_selection(&facts.model_id),
            "semantics": semantics,
            "anchor": anchor,
            "source": source,
            "synthetic": true,
            "tools": facts.tools(),
            "visibility": "model-only",
        }))?;
        self.store.save_part(json!({
            "id": create_part_id(None),
            "sessionID": self.session_id,
            "messageID": id,
            "type": "text",
            "text": body,
            "synthetic": true,
            "time": { "start": created, "end": created },
            "metadata": part_metadata,
        }))
    }

    fn background_notice(
        &mut self,
        facts: &SessionFacts,
        body: &str,
        presentation: &str,
    ) -> Result<(), String> {
        let source = "background_task";
        let shape = SyntheticShape {
            message_metadata: json!({
                "inputPresentation": presentation,
                "visibility": "model-only",
                "source": source,
            }),
            part_metadata: json!({
                "inputPresentation": presentation,
                "visibility": "model-only",
                "runtimeMessage": { "source": "legacy_synthetic" },
                "source": source,
            }),
            semantics: hidden_semantics("background_notification", source),
            anchor: json!({ "origin": "backgroundResult" }),
        };
        self.synthetic(facts, shape, source, body)
    }

    /// Completion notices that start a turn while none runs (`persistBackgroundTaskNotificationBatch`,
    /// idle): the round's opening message.
    pub fn task_notice(&mut self, facts: &SessionFacts, body: &str) -> Result<(), String> {
        self.ordered.clear();
        self.background_notice(facts, body, "task_notification")?;
        self.round_start = self.ordered.first().cloned();
        Ok(())
    }

    /// A system reminder attached before a step's request. Saved: `todo_reminder`
    /// (`persistSyntheticUserNoticeForSession`) and `task_notification` (a mid-turn notice,
    /// `task_notification_steer`); `runtime_mode` and `plan_mode_exit` stay in memory in the
    /// original and are not written.
    pub fn reminder(
        &mut self,
        facts: &SessionFacts,
        source: &str,
        body: &str,
    ) -> Result<(), String> {
        match source {
            "todo_reminder" => {
                let shape = SyntheticShape {
                    message_metadata: json!({ "source": source, "visibility": "model-only" }),
                    part_metadata: json!({
                        "runtimeMessage": { "source": source },
                        "source": source,
                        "visibility": "model-only",
                    }),
                    semantics: hidden_semantics("todo_reminder", source),
                    anchor: json!({ "turnId": self.turn_id, "origin": "synthetic" }),
                };
                self.synthetic(facts, shape, source, body)
            }
            "task_notification" => self.background_notice(facts, body, "task_notification_steer"),
            _ => Ok(()),
        }
    }

    /// The agent-type listing of the turn (`appendRuntimeAgentListing`: a synthetic
    /// `system_reminder` message of source `agent_listing_delta` written after the turn's prompt
    /// and before its first step, its part carrying the structured `delta` that a reopened
    /// session trusts; `body` is the listing text without the reminder tags). Pinned by
    /// lanes/t2/agent_listing_probe.ts phases A, C and D.
    pub fn agent_listing(
        &mut self,
        facts: &SessionFacts,
        delta: &AgentListingDelta,
        body: &str,
    ) -> Result<(), String> {
        let source = AGENT_LISTING_SOURCE;
        let delta = serde_json::to_value(delta).map_err(|error| error.to_string())?;
        let shape = SyntheticShape {
            message_metadata: json!({ "source": source, "visibility": "model-only" }),
            part_metadata: json!({
                "runtimeMessage": { "source": source, "agentListingDelta": delta },
                "source": source,
                "visibility": "model-only",
            }),
            semantics: hidden_semantics("system_reminder", source),
            anchor: json!({ "turnId": self.turn_id, "origin": "synthetic" }),
        };
        self.synthetic(facts, shape, source, body)
    }

    /// A model step begins: its assistant message (no `completed` yet) and the step-start part.
    pub fn step_started(&mut self, facts: &SessionFacts) -> Result<(), String> {
        let id = self.new_message_id();
        let message = json!({
            "id": id,
            "sessionID": self.session_id,
            "role": "assistant",
            "time": { "created": now_ms() },
            "parentID": self.round_start.clone().unwrap_or_default(),
            "modelId": facts.model_id,
            "providerId": SCREEN_PROVIDER_ID,
            "mode": mode_value(facts.mode),
            "planEnabled": facts.plan_enabled,
            "agent": AGENT_NAME,
            "path": { "cwd": facts.cwd, "root": facts.start_directory },
            "cost": 0,
            "tokens": StepUsage::default().tokens(),
            "semantics": {
                "origin": "agent_runtime",
                "kind": "assistant_response",
                "uiVisibility": "visible",
                "providerVisibility": "visible",
                "transcriptVisibility": "visible",
            },
            "anchor": { "turnId": self.turn_id },
        });
        self.step = Some(message.clone());
        self.declared = 0;
        self.tools.clear();
        self.store.save_message(message)?;
        self.store.save_part(json!({
            "id": create_part_id(None),
            "sessionID": self.session_id,
            "messageID": id,
            "type": "step-start",
        }))
    }

    fn step_id(&self) -> Option<String> {
        self.step.as_ref()?.get("id")?.as_str().map(str::to_string)
    }

    fn timed_part(&self, kind: &str, text: &str, start: i64, end: i64) -> Result<(), String> {
        let Some(message_id) = self.step_id() else {
            return Ok(());
        };
        self.store.save_part(json!({
            "id": create_part_id(None),
            "sessionID": self.session_id,
            "messageID": message_id,
            "type": kind,
            "text": text,
            "time": { "start": start, "end": end },
        }))
    }

    /// A reasoning part, at its end (or what streamed when the user stopped the step).
    pub fn reasoning(&mut self, text: &str, start_ms: i64, end_ms: i64) -> Result<(), String> {
        self.timed_part("reasoning", text, start_ms, end_ms)
    }

    /// An answer text part, at its end (or what streamed when the user stopped the step).
    pub fn text(&mut self, text: &str, start_ms: i64, end_ms: i64) -> Result<(), String> {
        self.timed_part("text", text, start_ms, end_ms)
    }

    fn tool_part(&self, call_id: &str, slot: &ToolSlot, state: Value) -> Result<(), String> {
        self.store.save_part(json!({
            "id": slot.part_id,
            "sessionID": self.session_id,
            "messageID": slot.message_id,
            "type": "tool",
            "callID": call_id,
            "declarationIndex": slot.declaration_index,
            "tool": slot.tool,
            "metadata": {},
            "state": state,
        }))
    }

    /// A tool call as it arrives (`persistPendingToolPart`); `declarationIndex` counts the calls
    /// of the step.
    pub fn tool_pending(&mut self, call_id: &str, tool: &str, input: &Value) -> Result<(), String> {
        let Some(message_id) = self.step_id() else {
            return Ok(());
        };
        let slot = ToolSlot {
            part_id: create_part_id(None),
            message_id,
            tool: tool.to_string(),
            input: to_record_input(input),
            declaration_index: self.declared,
            started: now_ms(),
        };
        self.declared += 1;
        let raw = zc_json::stringify::to_string(&json!({ "tool": tool, "input": input }));
        let state = json!({ "status": "pending", "input": slot.input, "raw": raw });
        let written = self.tool_part(call_id, &slot, state);
        self.tools.insert(call_id.to_string(), slot);
        written
    }

    /// The call's handler starts (turn-tools.ts `status: "running"`).
    pub fn tool_running(&mut self, call_id: &str) -> Result<(), String> {
        let started = now_ms();
        let Some(slot) = self.tools.get_mut(call_id) else {
            return Ok(());
        };
        slot.started = started;
        let state = json!({
            "status": "running",
            "input": slot.input,
            "title": slot.tool,
            "metadata": {},
            "time": { "start": started },
        });
        let slot = &self.tools[call_id];
        self.tool_part(call_id, slot, state)
    }

    /// The call's result (tool-result-settlement.ts `settleToolResults`): completed with what the
    /// model read, or error with the error's message (and the model's text when it is a string).
    pub fn tool_settled(
        &mut self,
        call_id: &str,
        result: &ToolExecutionResult,
    ) -> Result<(), String> {
        let Some(slot) = self.tools.get(call_id) else {
            return Ok(());
        };
        let now = now_ms();
        let start = if result.started_at > 0 {
            result.started_at
        } else {
            slot.started
        };
        let end = if result.completed_at > 0 {
            result.completed_at
        } else {
            now
        };
        let content = stringify_tool_result_output(result);
        let state = if result.success {
            json!({
                "status": "completed",
                "input": slot.input,
                "output": content,
                "title": slot.tool,
                "metadata": { "schemaVersion": 1 },
                "time": { "start": start, "end": end },
            })
        } else {
            let mut metadata = Map::new();
            if let Some(ModelMessageContent::Text(text)) = &result.model_content {
                metadata.insert("modelContent".to_string(), Value::String(text.clone()));
            }
            json!({
                "status": "error",
                "input": slot.input,
                "error": result.error.as_ref().map_or(content, |error| error.message.clone()),
                "metadata": metadata,
                "time": { "start": start, "end": end },
            })
        };
        self.tool_part(call_id, slot, state)
    }

    fn complete_step(&mut self, update: impl FnOnce(&mut Value)) -> Result<(), String> {
        let Some(mut message) = self.step.take() else {
            return Ok(());
        };
        message["time"]["completed"] = json!(now_ms());
        update(&mut message);
        self.last_assistant = Some(message.clone());
        self.store.save_message(message)
    }

    /// A model step ended: the step-finish part, then its assistant message with `completed`,
    /// `finish` and the tokens.
    pub fn step_finished(&mut self, finish: &str, usage: &StepUsage) -> Result<(), String> {
        let Some(message_id) = self.step_id() else {
            return Ok(());
        };
        self.store.save_part(json!({
            "id": create_part_id(None),
            "sessionID": self.session_id,
            "messageID": message_id,
            "type": "step-finish",
            "reason": finish,
            "cost": 0,
            "tokens": usage.tokens(),
        }))?;
        self.rounds += 1;
        self.complete_step(|message| {
            message["tokens"] = usage.tokens();
            message["finish"] = json!(finish);
        })
    }

    /// The turn ended. Completed: the stable completion anchor on the last assistant message
    /// (`persistStableForkCompletionBoundary`). Interrupted / failed: an open step's assistant
    /// message is completed with the error. Then the session's last outcome.
    pub fn turn_ended(&mut self, outcome: TurnOutcome) -> Result<(), String> {
        let last_outcome = match &outcome {
            TurnOutcome::Completed => {
                self.write_completion_anchor()?;
                SessionLastOutcome::Completed
            }
            TurnOutcome::Interrupted => {
                self.complete_step(|message| {
                    message["error"] = json!({
                        "name": "Error",
                        "data": {
                            "message": "Turn was cancelled.",
                            "code": "TURN_CANCELLED",
                            "attribution": { "providerErrorCode": "20", "retryable": false },
                            "turnResult": "cancelled",
                        },
                    });
                })?;
                SessionLastOutcome::Interrupted
            }
            TurnOutcome::Failed(reason) => {
                let reason = reason.clone();
                self.complete_step(move |message| {
                    message["error"] = json!({ "name": "Error", "data": { "message": reason } });
                })?;
                SessionLastOutcome::Error
            }
        };
        let input = UpdateSessionInput {
            id: self.session_id.clone(),
            last_outcome: Some(last_outcome),
            time_updated: Some(now_ms()),
            ..UpdateSessionInput::default()
        };
        self.store
            .write(|store| store.update_session(&input).map(|_| ()))
    }

    fn write_completion_anchor(&mut self) -> Result<(), String> {
        let (Some(start), Some(mut boundary)) =
            (self.round_start.clone(), self.last_assistant.clone())
        else {
            return Ok(());
        };
        if boundary.get("error").is_some() {
            return Ok(());
        }
        let boundary_id = boundary["id"].as_str().unwrap_or_default().to_string();
        let Some(end) = self.ordered.iter().position(|id| *id == boundary_id) else {
            return Ok(());
        };
        if self.ordered.first() != Some(&start) {
            return Ok(());
        }
        boundary["anchor"] = json!({
            "turnId": self.turn_id,
            "historyRoundCount": self.rounds,
            "orderedMessageIds": self.ordered[..=end],
            "boundaryMessageId": boundary_id,
            "goalBoundary": { "kind": "none" },
        });
        self.store.save_message(boundary)
    }
}

// ---------------------------------------------------------------------------------------------
// The texts of /resume, /continue, /new
// ---------------------------------------------------------------------------------------------

/// cli/src/command-center/formatters.ts `formatResumeResult`.
pub fn format_resume_result(session_id: &str, directory: &str, counts: &ResumeCounts) -> String {
    format!(
        "Resumed session {session_id}.\nDirectory: {directory}\nMessages: {}/{}; parts: {}; interrupted tools: {}",
        counts.applied_message_count,
        counts.message_count,
        counts.part_count,
        counts.interrupted_tool_count
    )
}

/// cli/src/command-center/formatters.ts `formatNewSessionResult`.
pub fn format_new_session_result(session_id: &str) -> String {
    format!("Started new session {session_id}.")
}

/// cli/src/command-center/utils.ts `shortId`.
pub fn short_id(id: &str) -> String {
    if zc_json::utf16::len(id) <= 18 {
        id.to_string()
    } else {
        format!("{}...", zc_json::utf16::slice(id, 0, 15))
    }
}

/// cli/src/command-center/utils.ts `formatTime`: `toISOString()` with a space for the `T`, to
/// the minute (UTC).
pub fn format_time(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let minute_of_day = ms.rem_euclid(86_400_000) / 60_000;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        minute_of_day / 60,
        minute_of_day % 60
    )
}

/// One row of the "Resume Session" selection (selections.ts `sessionToSelectionItem`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSelectionItem {
    /// `/resume <id>`.
    pub command: String,
    /// The session id.
    pub id: String,
    /// The title, else the id.
    pub primary: String,
    /// `<shortId> | <directory>`.
    pub secondary: String,
    /// `<time> | root` or `<time> | fork of <shortId>`.
    pub meta: String,
}

/// selections.ts `buildSessionSelection` items.
pub fn session_selection_items(sessions: &[SessionInfo]) -> Vec<SessionSelectionItem> {
    sessions
        .iter()
        .map(|session| {
            let fork = match &session.parent_id {
                Some(parent) => format!("fork of {}", short_id(parent)),
                None => "root".to_string(),
            };
            SessionSelectionItem {
                command: format!("/resume {}", session.id),
                id: session.id.clone(),
                primary: if session.title.is_empty() {
                    session.id.clone()
                } else {
                    session.title.clone()
                },
                secondary: format!("{} | {}", short_id(&session.id), session.directory),
                meta: format!("{} | {fork}", format_time(session.time.updated)),
            }
        })
        .collect()
}

/// The "Resume Session" selection as a notice (the selection panel is not ported): its title
/// and prompt, then per session the primary line, the secondary and meta line, and the command
/// to type; the selection's empty text when there is none.
pub fn session_list_text(sessions: &[SessionInfo]) -> String {
    let items = session_selection_items(sessions);
    if items.is_empty() {
        return "No saved sessions found for this directory.".to_string();
    }
    let mut text = String::from("Resume Session\nChoose a session to resume.");
    for item in items {
        text.push_str(&format!(
            "\n{}\n  {} | {}\n  {}",
            item.primary, item.secondary, item.meta, item.command
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    //! Expected rows: `lanes/t2/session_rows_probe.ts` and `lanes/t2/session_cases_probe.ts`
    //! (the original's AgentRuntime on a scratch store), with the screen's facts in place of
    //! the probe's test model. Ids and times are masked as the probes mask them. Every database
    //! is a scratch file beside the test executable.
    use super::*;
    use zc_adapters::storage::session_store::rows::SqliteDb;
    use zc_contracts::tools::todo::{TodoPriority, TodoStatus};
    use zc_core::tool::types::ToolExecutionError;

    const SID: &str = "sess_11111111-2222-4333-8444-555555555555";

    fn scratch_db(name: &str) -> String {
        let exe = std::env::current_exe().expect("the test executable");
        let dir = exe
            .parent()
            .expect("its directory")
            .join("chat_store_scratch");
        dir.join(format!("{name}-{}-{}.sqlite", std::process::id(), now_ms()))
            .to_string_lossy()
            .into_owned()
    }

    fn facts() -> SessionFacts {
        SessionFacts {
            session_id: SID.to_string(),
            start_directory: "/w/proj".to_string(),
            cwd: "/w/proj".to_string(),
            model_id: "qwen-local".to_string(),
            mode: CollaborationMode::Build,
            plan_enabled: false,
            env_info: None,
            tool_names: vec!["Read".to_string(), "TodoWrite".to_string()],
        }
    }

    fn is_uuid(s: &str) -> bool {
        s.len() == 36 && [8, 13, 18, 23].iter().all(|i| s.as_bytes()[*i] == b'-')
    }

    fn mask(value: Value) -> Value {
        match value {
            Value::String(s) => Value::String(if s.starts_with("msg_") {
                "msg_<t36>_<uuid>".to_string()
            } else if s.starts_with("part_") {
                "part_<t36>_<uuid>".to_string()
            } else if s.starts_with("turn_") {
                "turn_<uuid>".to_string()
            } else if is_uuid(&s) {
                "<uuid 36>".to_string()
            } else {
                s.replace(SID, "sess_<uuid>")
            }),
            Value::Number(n) if n.as_i64().is_some_and(|n| n > 1_600_000_000_000) => {
                Value::String("<ms time>".to_string())
            }
            Value::Array(items) => Value::Array(items.into_iter().map(mask).collect()),
            Value::Object(map) => {
                Value::Object(map.into_iter().map(|(k, v)| (k, mask(v))).collect())
            }
            other => other,
        }
    }

    /// Object keys sorted: the port's contract structs serialize in field order, the original
    /// in insertion order (user messages and tool parts differ; REQUESTS R18), so rows are
    /// compared by content.
    fn sorted(value: Value) -> Value {
        match value {
            Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
            Value::Object(map) => {
                let mut entries: Vec<(String, Value)> = map.into_iter().collect();
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                Value::Object(entries.into_iter().map(|(k, v)| (k, sorted(v))).collect())
            }
            other => other,
        }
    }

    /// The original's row text (from the probes) in the compared form.
    fn canon(text: &str) -> String {
        zc_json::stringify::to_string(&sorted(serde_json::from_str(text).expect("expected json")))
    }

    /// The `data` column of each row the query returns, masked, keys sorted, as JSON text.
    fn data(path: &str, sql: &str) -> Vec<String> {
        let db = SqliteDb::open(path, 5_000, true).expect("scratch database");
        db.all(sql, &[])
            .expect("query")
            .iter()
            .map(|row| {
                let text = row.text("data").expect("data column");
                let value: Value = serde_json::from_str(&text).expect("json data");
                zc_json::stringify::to_string(&sorted(mask(value)))
            })
            .collect()
    }

    fn column(path: &str, sql: &str, name: &str) -> Vec<Value> {
        let db = SqliteDb::open(path, 5_000, true).expect("scratch database");
        db.all(sql, &[])
            .expect("query")
            .iter()
            .map(|row| row.json(name))
            .collect()
    }

    const MESSAGES: &str = "select data from message order by sequence";
    const PARTS: &str = "select p.data from part p join message m on m.id = p.message_id order by m.sequence, p.sequence";

    fn result(call: &str, tool: &str, success: bool) -> ToolExecutionResult {
        let now = now_ms();
        ToolExecutionResult {
            tool_call_id: call.to_string(),
            tool_name: tool.to_string(),
            success,
            output: Value::Null,
            turn_control: None,
            follow_up_user_input: None,
            model_content: None,
            error: None,
            duration_ms: 1,
            started_at: now,
            completed_at: now,
        }
    }

    fn failed(call: &str, tool: &str, message: &str, model: Option<&str>) -> ToolExecutionResult {
        ToolExecutionResult {
            model_content: model.map(|text| ModelMessageContent::Text(text.to_string())),
            error: Some(ToolExecutionError {
                code: None,
                detail: None,
                type_: "tool_execution_failed".to_string(),
                message: message.to_string(),
                reason_source: None,
            }),
            ..result(call, tool, false)
        }
    }

    const USER_PROMPT: &str = r#"{"role":"user","time":{"created":"<ms time>"},"agent":"zcode-agent","modelSelection":{"providerId":"polybius-endpoint","modelId":"qwen-local"},"semantics":{"origin":"real_user","kind":"user_prompt","uiVisibility":"visible","providerVisibility":"visible","transcriptVisibility":"visible"},"anchor":{"turnId":"turn_<uuid>","origin":"realUser"},"tools":{"Read":true,"TodoWrite":true},"model":{"providerID":"polybius-endpoint","modelID":"qwen-local"}}"#;

    fn assistant(tokens: &str, tail: &str) -> String {
        format!(
            r#"{{"role":"assistant","time":{{"created":"<ms time>","completed":"<ms time>"}},{}"parentID":"msg_<t36>_<uuid>","modelId":"qwen-local","providerId":"polybius-endpoint","mode":"build","planEnabled":false,"agent":"zcode-agent","path":{{"cwd":"/w/proj","root":"/w/proj"}},"cost":0,"tokens":{tokens},{}"semantics":{{"origin":"agent_runtime","kind":"assistant_response","uiVisibility":"visible","providerVisibility":"visible","transcriptVisibility":"visible"}},"anchor":{}}}"#,
            if tail.starts_with("error:") {
                &tail[6..tail.find('|').unwrap_or(tail.len())]
            } else {
                ""
            },
            if let Some(finish) = tail.strip_prefix("finish:") {
                finish.split('|').next().unwrap_or("")
            } else {
                ""
            },
            tail.rsplit('|').next().unwrap_or(""),
        )
    }

    const TOKENS_0: &str = r#"{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}"#;
    const ANCHOR: &str = r#"{"turnId":"turn_<uuid>"}"#;
    const CANCELLED: &str = r#""error":{"name":"Error","data":{"message":"Turn was cancelled.","code":"TURN_CANCELLED","attribution":{"providerErrorCode":"20","retryable":false},"turnResult":"cancelled"}},"#;

    fn todo_input() -> Value {
        json!({ "todos": [{ "content": "Read the note", "status": "in_progress", "priority": "high" }] })
    }

    /// Turn 1 of session_rows_probe.ts on the screen's calls.
    fn write_first_turn(store: &ScreenStore) {
        let facts = facts();
        let mut turn = store.begin_turn(SID);
        turn.user_prompt(&facts, "  Read   the note\n and plan  ")
            .unwrap();
        turn.reminder(&facts, "runtime_mode", "plan mode body")
            .unwrap();
        turn.reminder(&facts, "plan_mode_exit", "exit body")
            .unwrap();
        turn.step_started(&facts).unwrap();
        let t = now_ms();
        turn.reasoning("Plan the work.", t, t + 1).unwrap();
        turn.text("Checking.", t + 1, t + 2).unwrap();
        turn.tool_pending("call_todo", "TodoWrite", &todo_input())
            .unwrap();
        turn.tool_pending(
            "call_read",
            "Read",
            &json!({ "file_path": "/w/proj/note.txt" }),
        )
        .unwrap();
        turn.tool_running("call_todo").unwrap();
        let todos = vec![TodoItem {
            content: "Read the note".to_string(),
            status: TodoStatus::InProgress,
            priority: TodoPriority::High,
        }];
        store.session_port().update_todos(SID, &todos).unwrap();
        let todo_output = json!({ "oldTodos": [], "todos": todo_input()["todos"] });
        let done = ToolExecutionResult {
            output: todo_output,
            ..result("call_todo", "TodoWrite", true)
        };
        turn.tool_settled("call_todo", &done).unwrap();
        turn.tool_running("call_read").unwrap();
        let read = ToolExecutionResult {
            model_content: Some(ModelMessageContent::Text(
                "1\tfirst line\n2\tsecond line\n3\t".to_string(),
            )),
            output: json!({ "content": "ignored" }),
            ..result("call_read", "Read", true)
        };
        turn.tool_settled("call_read", &read).unwrap();
        let usage = StepUsage {
            input: 100,
            output: 20,
            ..StepUsage::default()
        };
        turn.step_finished("tool-calls", &usage).unwrap();
        turn.step_started(&facts).unwrap();
        turn.text("Done.", t + 3, t + 4).unwrap();
        let usage = StepUsage {
            input: 120,
            output: 5,
            ..StepUsage::default()
        };
        turn.step_finished("stop", &usage).unwrap();
        turn.turn_ended(TurnOutcome::Completed).unwrap();
    }

    #[test]
    fn the_data_root_is_the_originals() {
        // session_cases_probe.ts / session_rows_probe.ts "dbpath" lines, home and cwd injected.
        let vars = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let path = |pairs: &[(&str, &str)]| session_db_path(&vars(pairs), Some("/h/me"), "/c/wd");
        assert_eq!(path(&[]).unwrap(), "/h/me/.zcodium/cli/db/db.sqlite");
        assert_eq!(
            path(&[("ZCODE_SESSION_DB_PATH", "~/alt/a.sqlite")]).unwrap(),
            "/h/me/alt/a.sqlite"
        );
        assert_eq!(
            path(&[("ZCODE_SESSION_DB", "rel/b.sqlite")]).unwrap(),
            "/c/wd/rel/b.sqlite"
        );
        assert_eq!(
            path(&[
                ("ZCODE_SESSION_DB_PATH", "/abs/c.sqlite"),
                ("ZCODE_SESSION_DB", "rel/d.sqlite")
            ])
            .unwrap(),
            "/c/wd/rel/d.sqlite"
        );
        assert_eq!(
            path(&[
                ("ZCODE_SESSION_DB", "rel/d.sqlite"),
                ("ZCODE_SESSION_DB_PATH", "/abs/./x/../c.sqlite")
            ])
            .unwrap(),
            "/abs/c.sqlite"
        );
        assert_eq!(
            path(&[("ZCODE_SESSION_DB_PATH", ""), ("HOME", "/x")]).unwrap(),
            "/h/me/.zcodium/cli/db/db.sqlite"
        );
        assert_eq!(
            session_db_path(&[], None, "/c").unwrap_err(),
            "A system error occurred: uv_os_homedir returned ENOENT (no such file or directory)"
        );
        assert_eq!(
            session_db_path(&vars(&[("ZCODE_SESSION_DB", "x.sqlite")]), None, "/c").unwrap(),
            "/c/x.sqlite"
        );
    }

    #[test]
    fn a_turn_is_written_in_the_original_rows() {
        let path = scratch_db("turn");
        let store = ScreenStore::open(&path).unwrap();
        write_first_turn(&store);
        let messages = data(&path, MESSAGES);
        let step1 = assistant(
            r#"{"input":100,"output":20,"reasoning":0,"cache":{"read":0,"write":0}}"#,
            &format!(r#"finish:"finish":"tool-calls",|{ANCHOR}"#),
        );
        let boundary = r#"{"turnId":"turn_<uuid>","historyRoundCount":2,"orderedMessageIds":["msg_<t36>_<uuid>","msg_<t36>_<uuid>","msg_<t36>_<uuid>"],"boundaryMessageId":"msg_<t36>_<uuid>","goalBoundary":{"kind":"none"}}"#;
        let step2 = assistant(
            r#"{"input":120,"output":5,"reasoning":0,"cache":{"read":0,"write":0}}"#,
            &format!(r#"finish:"finish":"stop",|{boundary}"#),
        );
        assert_eq!(
            messages,
            vec![canon(USER_PROMPT), canon(&step1), canon(&step2)]
        );
        let parts = data(&path, PARTS);
        let expected = [
            r#"{"type":"text","text":"  Read   the note\n and plan  ","time":{"start":"<ms time>","end":"<ms time>"}}"#,
            r#"{"type":"step-start"}"#,
            r#"{"type":"reasoning","text":"Plan the work.","time":{"start":"<ms time>","end":"<ms time>"}}"#,
            r#"{"type":"text","text":"Checking.","time":{"start":"<ms time>","end":"<ms time>"}}"#,
            r#"{"type":"tool","callID":"call_todo","declarationIndex":0,"tool":"TodoWrite","metadata":{},"state":{"status":"completed","input":{"todos":[{"content":"Read the note","status":"in_progress","priority":"high"}]},"output":"{\"oldTodos\":[],\"todos\":[{\"content\":\"Read the note\",\"status\":\"in_progress\",\"priority\":\"high\"}]}","title":"TodoWrite","metadata":{"schemaVersion":1},"time":{"start":"<ms time>","end":"<ms time>"}}}"#,
            r#"{"type":"tool","callID":"call_read","declarationIndex":1,"tool":"Read","metadata":{},"state":{"status":"completed","input":{"file_path":"/w/proj/note.txt"},"output":"1\tfirst line\n2\tsecond line\n3\t","title":"Read","metadata":{"schemaVersion":1},"time":{"start":"<ms time>","end":"<ms time>"}}}"#,
            r#"{"type":"step-finish","reason":"tool-calls","cost":0,"tokens":{"input":100,"output":20,"reasoning":0,"cache":{"read":0,"write":0}}}"#,
            r#"{"type":"step-start"}"#,
            r#"{"type":"text","text":"Done.","time":{"start":"<ms time>","end":"<ms time>"}}"#,
            r#"{"type":"step-finish","reason":"stop","cost":0,"tokens":{"input":120,"output":5,"reasoning":0,"cache":{"read":0,"write":0}}}"#,
        ];
        assert_eq!(parts, expected.map(canon));
        // The session row (probe "turn1.row session"), its entries and the todo row.
        let session = "select * from session";
        let col = |name: &str| column(&path, session, name).remove(0);
        assert_eq!(col("id"), json!(SID));
        assert_eq!(col("project_id"), json!("proj_w-proj"));
        assert_eq!(col("slug"), json!(SID));
        assert_eq!(col("directory"), json!("/w/proj"));
        assert_eq!(col("path"), json!("/w/proj"));
        assert_eq!(col("title"), json!("Read the note and plan"));
        assert_eq!(col("version"), json!("0.17.0"));
        assert_eq!(col("permission"), json!(r#"{"mode":"build"}"#));
        assert_eq!(col("task_type"), json!("interactive"));
        assert_eq!(col("title_source"), json!("first_input"));
        assert_eq!(col("last_outcome"), json!("completed"));
        assert_eq!(col("parent_id"), Value::Null);
        assert!(col("trace_id").as_str().is_some_and(is_uuid));
        assert!(col("time_title_updated").as_i64().is_some());
        let entries = "select id, type, data from session_entry order by type";
        assert_eq!(
            column(&path, entries, "id"),
            vec![
                json!(format!("{SID}:runtime-execution-state")),
                json!(format!("{SID}:runtime-model-selection"))
            ]
        );
        assert_eq!(
            data(&path, entries),
            vec![
                canon(r#"{"mode":"build","planEnabled":false}"#),
                canon(
                    r#"{"modelSelection":{"providerId":"polybius-endpoint","modelId":"qwen-local"}}"#
                ),
            ]
        );
        let todo = "select content, status, priority, position from todo";
        assert_eq!(column(&path, todo, "content"), vec![json!("Read the note")]);
        assert_eq!(column(&path, todo, "status"), vec![json!("in_progress")]);
        assert_eq!(column(&path, todo, "priority"), vec![json!("high")]);
        assert_eq!(column(&path, todo, "position"), vec![json!(0)]);
    }

    #[test]
    fn tool_parts_go_pending_then_running() {
        // tool-part-persistence.ts (pending, `raw`) and turn-tools.ts (running).
        let path = scratch_db("pending");
        let store = ScreenStore::open(&path).unwrap();
        let mut turn = store.begin_turn(SID);
        turn.user_prompt(&facts(), "go").unwrap();
        turn.step_started(&facts()).unwrap();
        turn.tool_pending("call_r", "Read", &json!({ "file_path": "/w/a" }))
            .unwrap();
        turn.tool_pending("call_x", "Read", &json!("not an object"))
            .unwrap();
        let tools = "select data from part where data like '%\"tool\"%' order by sequence";
        assert_eq!(
            data(&path, tools),
            vec![
                canon(
                    r#"{"type":"tool","callID":"call_r","declarationIndex":0,"tool":"Read","metadata":{},"state":{"status":"pending","input":{"file_path":"/w/a"},"raw":"{\"tool\":\"Read\",\"input\":{\"file_path\":\"/w/a\"}}"}}"#
                ),
                canon(
                    r#"{"type":"tool","callID":"call_x","declarationIndex":1,"tool":"Read","metadata":{},"state":{"status":"pending","input":{"value":"not an object"},"raw":"{\"tool\":\"Read\",\"input\":\"not an object\"}"}}"#
                ),
            ]
        );
        turn.tool_running("call_r").unwrap();
        assert_eq!(
            data(&path, tools)[0],
            canon(
                r#"{"type":"tool","callID":"call_r","declarationIndex":0,"tool":"Read","metadata":{},"state":{"status":"running","input":{"file_path":"/w/a"},"title":"Read","metadata":{},"time":{"start":"<ms time>"}}}"#
            )
        );
        // Left running: a reopen counts it as interrupted.
        let loaded = store.load(SID).unwrap();
        assert_eq!(loaded.counts.interrupted_tool_count, 2);
    }

    #[test]
    fn escape_and_failures_end_the_turn_as_the_original() {
        // session_cases_probe.ts escape_stream, escape_tool, model_error.
        let facts = facts();
        let stream = scratch_db("escape-stream");
        let store = ScreenStore::open(&stream).unwrap();
        let mut turn = store.begin_turn(SID);
        turn.user_prompt(&facts, "Stream then stop").unwrap();
        turn.step_started(&facts).unwrap();
        let t = now_ms();
        turn.reasoning("Thinking", t, t).unwrap();
        turn.text("Partial", t, t).unwrap();
        turn.turn_ended(TurnOutcome::Interrupted).unwrap();
        assert_eq!(
            data(&stream, MESSAGES)[1],
            canon(&assistant(TOKENS_0, &format!("error:{CANCELLED}|{ANCHOR}")))
        );
        let kinds: Vec<String> = data(&stream, PARTS)
            .iter()
            .map(|p| {
                serde_json::from_str::<Value>(p).unwrap()["type"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(kinds, ["text", "step-start", "reasoning", "text"]);
        assert_eq!(
            column(&stream, "select last_outcome from session", "last_outcome"),
            vec![json!("interrupted")]
        );

        let tool = scratch_db("escape-tool");
        let store = ScreenStore::open(&tool).unwrap();
        let mut turn = store.begin_turn(SID);
        turn.user_prompt(&facts, "Run then stop").unwrap();
        turn.step_started(&facts).unwrap();
        let input = json!({ "command": "sleep 3", "description": "Wait three seconds" });
        turn.tool_pending("call_sleep", "Bash", &input).unwrap();
        turn.tool_running("call_sleep").unwrap();
        let cancelled = failed(
            "call_sleep",
            "Bash",
            "Bash was cancelled and the child process was asked to stop",
            None,
        );
        turn.tool_settled("call_sleep", &cancelled).unwrap();
        turn.step_finished(
            "tool-calls",
            &StepUsage {
                input: 10,
                output: 2,
                ..StepUsage::default()
            },
        )
        .unwrap();
        turn.turn_ended(TurnOutcome::Interrupted).unwrap();
        let parts = data(&tool, PARTS);
        assert_eq!(
            parts[2],
            canon(
                r#"{"type":"tool","callID":"call_sleep","declarationIndex":0,"tool":"Bash","metadata":{},"state":{"status":"error","input":{"command":"sleep 3","description":"Wait three seconds"},"error":"Bash was cancelled and the child process was asked to stop","metadata":{},"time":{"start":"<ms time>","end":"<ms time>"}}}"#
            )
        );
        assert!(parts[3].contains(r#""reason":"tool-calls""#));
        assert!(parts[3].contains(r#""type":"step-finish""#));
        let tokens = r#"{"input":10,"output":2,"reasoning":0,"cache":{"read":0,"write":0}}"#;
        assert_eq!(
            data(&tool, MESSAGES)[1],
            canon(&assistant(
                tokens,
                &format!(r#"finish:"finish":"tool-calls",|{ANCHOR}"#)
            ))
        );
        assert_eq!(
            column(&tool, "select last_outcome from session", "last_outcome"),
            vec![json!("interrupted")]
        );

        let error = scratch_db("model-error");
        let store = ScreenStore::open(&error).unwrap();
        let mut turn = store.begin_turn(SID);
        turn.user_prompt(&facts, "Fail please").unwrap();
        turn.step_started(&facts).unwrap();
        turn.turn_ended(TurnOutcome::Failed("boom from the endpoint".to_string()))
            .unwrap();
        let failure = r#""error":{"name":"Error","data":{"message":"boom from the endpoint"}},"#;
        assert_eq!(
            data(&error, MESSAGES)[1],
            canon(&assistant(TOKENS_0, &format!("error:{failure}|{ANCHOR}")))
        );
        assert_eq!(data(&error, PARTS).len(), 2);
        assert_eq!(
            column(&error, "select last_outcome from session", "last_outcome"),
            vec![json!("error")]
        );
        let loaded = store.load(SID).unwrap();
        let RestoredItem::Reply(reply) = &loaded.items[1] else {
            panic!("a reply")
        };
        assert_eq!(reply.error.as_deref(), Some("boom from the endpoint"));
    }

    #[test]
    fn follow_ups_notices_and_reminders_are_written_as_the_original() {
        // session_cases_probe.ts follow_up, task_notice, plan; session_rows_probe.ts turn 2.
        let facts = facts();
        let path = scratch_db("synthetic");
        let store = ScreenStore::open(&path).unwrap();
        let mut turn = store.begin_turn(SID);
        turn.user_prompt(&facts, "Read the note").unwrap();
        turn.reminder(&facts, "todo_reminder", "TODO BODY").unwrap();
        turn.step_started(&facts).unwrap();
        turn.tool_pending("call_read", "Read", &json!({ "file_path": "/w/n" }))
            .unwrap();
        turn.tool_running("call_read").unwrap();
        turn.tool_settled(
            "call_read",
            &ToolExecutionResult {
                output: json!("x"),
                ..result("call_read", "Read", true)
            },
        )
        .unwrap();
        turn.step_finished("tool-calls", &StepUsage::default())
            .unwrap();
        turn.follow_up(&facts, "Use the other file").unwrap();
        turn.reminder(&facts, "task_notification", "NOTICE MID")
            .unwrap();
        turn.step_started(&facts).unwrap();
        turn.text("Step 2.", now_ms(), now_ms()).unwrap();
        turn.step_finished("stop", &StepUsage::default()).unwrap();
        turn.turn_ended(TurnOutcome::Completed).unwrap();
        let mut idle = store.begin_turn(SID);
        idle.task_notice(&facts, "NOTICE ONE\n\nNOTICE TWO")
            .unwrap();
        idle.step_started(&facts).unwrap();
        idle.step_finished("stop", &StepUsage::default()).unwrap();
        idle.turn_ended(TurnOutcome::Completed).unwrap();

        let messages = data(&path, MESSAGES);
        assert_eq!(messages.len(), 8);
        assert_eq!(
            messages[1],
            canon(
                r#"{"role":"user","time":{"created":"<ms time>"},"agent":"zcode-agent","metadata":{"source":"todo_reminder","visibility":"model-only"},"modelSelection":{"providerId":"polybius-endpoint","modelId":"qwen-local"},"semantics":{"origin":"agent_runtime","kind":"todo_reminder","source":"todo_reminder","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"},"anchor":{"turnId":"turn_<uuid>","origin":"synthetic"},"source":"todo_reminder","synthetic":true,"tools":{"Read":true,"TodoWrite":true},"visibility":"model-only","model":{"providerID":"polybius-endpoint","modelID":"qwen-local"}}"#
            )
        );
        assert_eq!(
            messages[3],
            canon(&USER_PROMPT.replace(
                r#""tools""#,
                r#""metadata":{"turnSteerDelivery":"guide"},"tools""#
            ))
        );
        let notice = |presentation: &str| {
            format!(
                r#"{{"role":"user","time":{{"created":"<ms time>"}},"agent":"zcode-agent","metadata":{{"inputPresentation":"{presentation}","visibility":"model-only","source":"background_task"}},"modelSelection":{{"providerId":"polybius-endpoint","modelId":"qwen-local"}},"semantics":{{"origin":"agent_runtime","kind":"background_notification","source":"background_task","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"}},"anchor":{{"origin":"backgroundResult"}},"source":"background_task","synthetic":true,"tools":{{"Read":true,"TodoWrite":true}},"visibility":"model-only","model":{{"providerID":"polybius-endpoint","modelID":"qwen-local"}}}}"#
            )
        };
        assert_eq!(messages[4], canon(&notice("task_notification_steer")));
        assert_eq!(messages[6], canon(&notice("task_notification")));
        let parts = data(&path, PARTS);
        assert_eq!(
            parts[1],
            canon(
                r#"{"type":"text","text":"TODO BODY","synthetic":true,"time":{"start":"<ms time>","end":"<ms time>"},"metadata":{"runtimeMessage":{"source":"todo_reminder"},"source":"todo_reminder","visibility":"model-only"}}"#
            )
        );
        let mid = parts.iter().find(|p| p.contains("NOTICE MID")).unwrap();
        assert_eq!(
            mid,
            &canon(
                r#"{"type":"text","text":"NOTICE MID","synthetic":true,"time":{"start":"<ms time>","end":"<ms time>"},"metadata":{"inputPresentation":"task_notification_steer","visibility":"model-only","runtimeMessage":{"source":"legacy_synthetic"},"source":"background_task"}}"#
            )
        );
        // Parents: step 1 -> the prompt, step 2 -> the follow-up, the idle turn -> its notice.
        let db = SqliteDb::open(&path, 5_000, true).unwrap();
        let rows = db
            .all("select id, data from message order by sequence", &[])
            .unwrap();
        let ids: Vec<String> = rows.iter().map(|r| r.text("id").unwrap()).collect();
        let parent = |i: usize| -> String {
            let v: Value = serde_json::from_str(&rows[i].text("data").unwrap()).unwrap();
            v["parentID"].as_str().unwrap_or_default().to_string()
        };
        assert_eq!(
            (parent(2), parent(5), parent(7)),
            (ids[0].clone(), ids[3].clone(), ids[6].clone())
        );
        // The completion anchor of the follow-up round: follow-up, notice, step 2.
        let step2: Value = serde_json::from_str(&rows[5].text("data").unwrap()).unwrap();
        assert_eq!(step2["anchor"]["historyRoundCount"], json!(2));
        assert_eq!(
            step2["anchor"]["orderedMessageIds"],
            json!([ids[3], ids[4], ids[5]])
        );
        let idle_step: Value = serde_json::from_str(&rows[7].text("data").unwrap()).unwrap();
        assert_eq!(
            idle_step["anchor"]["orderedMessageIds"],
            json!([ids[6], ids[7]])
        );
        assert_eq!(idle_step["anchor"]["historyRoundCount"], json!(1));

        // Reopened: the same rounds as the screen had them.
        let loaded = store.load(SID).unwrap();
        let reminder = |source: &str, body: &str| RestoredPart::Reminder {
            source: source.to_string(),
            body: body.to_string(),
        };
        let RestoredItem::Reply(first) = &loaded.items[1] else {
            panic!("reply")
        };
        assert_eq!(first.parts[0], reminder("todo_reminder", "TODO BODY"));
        assert!(
            first
                .parts
                .contains(&RestoredPart::FollowUp("Use the other file".to_string()))
        );
        assert!(
            first
                .parts
                .contains(&reminder("task_notification", "NOTICE MID"))
        );
        assert_eq!(
            loaded.items[2],
            RestoredItem::TaskNotice("NOTICE ONE\n\nNOTICE TWO".to_string())
        );
        assert_eq!(loaded.items.len(), 4);
    }

    #[test]
    fn refused_calls_are_written_as_the_original() {
        // session_cases_probe.ts refused: denied, invalid input, unknown tool.
        let facts = facts();
        let path = scratch_db("refused");
        let store = ScreenStore::open(&path).unwrap();
        let mut turn = store.begin_turn(SID);
        turn.user_prompt(&facts, "Write a file").unwrap();
        turn.step_started(&facts).unwrap();
        let calls = [
            (
                "call_write",
                "Write",
                failed(
                    "call_write",
                    "Write",
                    "No permission client configured for Write",
                    None,
                ),
            ),
            (
                "call_todo",
                "TodoWrite",
                failed(
                    "call_todo",
                    "TodoWrite",
                    "Tool input failed inputSchema validation",
                    Some(
                        "<tool_use_error>InputValidationError: TodoWrite failed due to the following issue:\nAn unexpected parameter `activeForm` was provided</tool_use_error>",
                    ),
                ),
            ),
            (
                "call_none",
                "NoSuchTool",
                failed(
                    "call_none",
                    "NoSuchTool",
                    "Tool not found: NoSuchTool",
                    None,
                ),
            ),
        ];
        for (call, tool, _) in &calls {
            turn.tool_pending(call, tool, &json!({ "a": 1 })).unwrap();
        }
        for (call, _, outcome) in &calls {
            turn.tool_running(call).unwrap();
            turn.tool_settled(call, outcome).unwrap();
        }
        let states: Vec<Value> = data(&path, PARTS)
            .iter()
            .filter_map(|p| {
                let v: Value = serde_json::from_str(p).unwrap();
                (v["type"] == "tool").then(|| {
                    json!([
                        v["state"]["status"],
                        v["state"]["error"],
                        v["state"]["metadata"]
                    ])
                })
            })
            .collect();
        assert_eq!(
            states,
            vec![
                json!(["error", "No permission client configured for Write", {}]),
                json!(["error", "Tool input failed inputSchema validation", { "modelContent": "<tool_use_error>InputValidationError: TodoWrite failed due to the following issue:\nAn unexpected parameter `activeForm` was provided</tool_use_error>" }]),
                json!(["error", "Tool not found: NoSuchTool", {}]),
            ]
        );
        // stringifyToolResultOutput: model content, else the error's message, else the output.
        let mut plain = failed("c", "T", "", None);
        plain.output = json!({ "k": 1 });
        assert_eq!(stringify_tool_result_output(&plain), r#"{"k":1}"#);
        plain.error = None;
        plain.output = Value::Null;
        assert_eq!(stringify_tool_result_output(&plain), "");
    }

    const EXPLORE_LINE: &str = "- Explore: Read-only search agent for broad fan-out searches - when answering means sweeping many files, directories, or naming conventions and you only need the conclusion, not the file dumps. It reads excerpts rather than whole files, so it locates code; it doesn't review or audit it. Specify search breadth: \"medium\" for moderate exploration, \"very thorough\" for multiple locations and naming conventions. (Tools: Read, Bash, WebFetch, WebSearch, TodoWrite)";
    const GENERAL_PURPOSE_LINE: &str = "- general-purpose: General-purpose agent for researching complex questions, searching for code, and executing multi-step tasks. When you are searching for a keyword or file and are not confident that you will find the right match in the first few tries use this agent to perform the search for you. (Tools: *)";

    #[test]
    fn the_agent_listing_is_written_and_reopened_as_the_original() {
        // agent_listing_probe.ts: A (built-in types), C (reviewer added), D (reviewer gone); the
        // reopened state against B (nothing changed), C and D.
        use zc_core::runtime::helpers::agent_listing::collect_runtime_agent_listing;
        use zc_core::subagent::definitions::create_agent_definitions_reader;
        let reviewer: zc_shared::subagent_profile::AgentProfile = serde_json::from_value(json!({
            "name": "reviewer",
            "description": "Reviews a diff.",
            "systemPrompt": "Review the diff.",
            "tools": ["Read"],
            "source": "project",
        }))
        .unwrap();
        let built_in = create_agent_definitions_reader(&[], None)();
        let with_reviewer = create_agent_definitions_reader(&[reviewer], None)();
        let tools = vec!["Agent".to_string()];
        // The probe's runtime has the embedded search branch on (Explore's tool list).
        let listing = |definitions, announced: &[AgentListingDelta]| {
            collect_runtime_agent_listing(definitions, announced, &tools, true)
        };
        let facts = facts();
        let path = scratch_db("listing");
        let store = ScreenStore::open(&path).unwrap();
        let mut announced = Vec::new();
        let mut bodies = Vec::new();
        for (prompt, definitions) in [
            ("A prompt", &built_in),
            ("C prompt", &with_reviewer),
            ("D prompt", &built_in),
        ] {
            let mut turn = store.begin_turn(SID);
            turn.user_prompt(&facts, prompt).unwrap();
            let found = listing(definitions, &announced).expect("a listing");
            turn.agent_listing(&facts, &found.delta, &found.content)
                .unwrap();
            turn.step_started(&facts).unwrap();
            turn.text("answer.", now_ms(), now_ms()).unwrap();
            turn.step_finished("stop", &StepUsage::default()).unwrap();
            turn.turn_ended(TurnOutcome::Completed).unwrap();
            announced.push(found.delta);
            bodies.push(found.content);
        }
        let expected_bodies = [
            format!(
                "Available agent types for the Agent tool:\n{EXPLORE_LINE}\n{GENERAL_PURPOSE_LINE}\n\nWhen you launch multiple agents for independent work, send them in a single message with multiple tool uses so they run concurrently."
            ),
            "New agent types are now available for the Agent tool:\n- reviewer: Reviews a diff. (Tools: Read)".to_string(),
            "The following agent types are no longer available:\n- reviewer\n\nThis is ambient context \u{2014} do not narrate it to the user unless they ask or it is directly relevant to their request.".to_string(),
        ];
        assert_eq!(bodies, expected_bodies);
        let deltas = [
            json!({ "addedTypes": ["Explore", "general-purpose"], "addedLines": [EXPLORE_LINE, GENERAL_PURPOSE_LINE], "removedTypes": [], "isInitial": true, "showConcurrencyNote": true }),
            json!({ "addedTypes": ["reviewer"], "addedLines": ["- reviewer: Reviews a diff. (Tools: Read)"], "removedTypes": [], "isInitial": false, "showConcurrencyNote": true }),
            json!({ "addedTypes": [], "addedLines": [], "removedTypes": ["reviewer"], "isInitial": false, "showConcurrencyNote": true }),
        ];
        // Rows (A.msg1, C.msg6, D.msg9 and their parts): after the prompt, before the step.
        let messages = data(&path, MESSAGES);
        assert_eq!(messages.len(), 9);
        let listing_message = canon(
            r#"{"role":"user","time":{"created":"<ms time>"},"agent":"zcode-agent","metadata":{"source":"agent_listing_delta","visibility":"model-only"},"modelSelection":{"providerId":"polybius-endpoint","modelId":"qwen-local"},"semantics":{"origin":"agent_runtime","kind":"system_reminder","source":"agent_listing_delta","uiVisibility":"hidden","providerVisibility":"visible","transcriptVisibility":"hidden"},"anchor":{"turnId":"turn_<uuid>","origin":"synthetic"},"source":"agent_listing_delta","synthetic":true,"tools":{"Read":true,"TodoWrite":true},"visibility":"model-only","model":{"providerID":"polybius-endpoint","modelID":"qwen-local"}}"#,
        );
        for index in [1, 4, 7] {
            assert_eq!(messages[index], listing_message, "message {index}");
        }
        let parts = data(&path, PARTS);
        assert_eq!(parts.len(), 15);
        for (turn, index) in [1, 6, 11].into_iter().enumerate() {
            let expected = json!({
                "type": "text",
                "text": expected_bodies[turn],
                "synthetic": true,
                "time": { "start": "<ms time>", "end": "<ms time>" },
                "metadata": {
                    "runtimeMessage": { "source": "agent_listing_delta", "agentListingDelta": deltas[turn] },
                    "source": "agent_listing_delta",
                    "visibility": "model-only",
                },
            });
            assert_eq!(parts[index], canon(&expected.to_string()), "part {index}");
        }
        // The step's parent is the prompt; the round's ordered ids: prompt, listing, step.
        let db = SqliteDb::open(&path, 5_000, true).unwrap();
        let rows = db
            .all("select id, data from message order by sequence", &[])
            .unwrap();
        let ids: Vec<String> = rows.iter().map(|r| r.text("id").unwrap()).collect();
        let step: Value = serde_json::from_str(&rows[2].text("data").unwrap()).unwrap();
        assert_eq!(step["parentID"], json!(ids[0]));
        assert_eq!(
            step["anchor"]["orderedMessageIds"],
            json!([ids[0], ids[1], ids[2]])
        );
        // Reopened: the deltas in saved order; the screen's collector over them decides as the
        // original's resumed runtime: B nothing, C the reviewer, D its removal.
        let loaded = store.load(SID).unwrap();
        assert_eq!(loaded.agent_listing, announced);
        assert_eq!(listing(&built_in, &loaded.agent_listing[..1]), None);
        assert_eq!(
            listing(&with_reviewer, &loaded.agent_listing[..1]).map(|found| found.delta),
            Some(announced[1].clone())
        );
        assert_eq!(
            listing(&built_in, &loaded.agent_listing[..2]).map(|found| found.delta),
            Some(announced[2].clone())
        );
        assert_eq!(listing(&built_in, &loaded.agent_listing), None);
        let RestoredItem::Reply(first) = &loaded.items[1] else {
            panic!("reply")
        };
        assert_eq!(
            first.parts[0],
            RestoredPart::Reminder {
                source: "agent_listing_delta".to_string(),
                body: expected_bodies[0].clone(),
            }
        );
        // A malformed delta (a type without its line) counts as none, as the hydrator has it;
        // its text stays a reminder of the reply.
        let bad_path = scratch_db("listing-bad");
        let bad_store = ScreenStore::open(&bad_path).unwrap();
        let mut turn = bad_store.begin_turn(SID);
        turn.user_prompt(&facts, "A prompt").unwrap();
        let bad = AgentListingDelta {
            added_types: vec!["x".to_string()],
            ..AgentListingDelta::default()
        };
        turn.agent_listing(&facts, &bad, "BODY").unwrap();
        let reopened = bad_store.load(SID).unwrap();
        assert!(reopened.agent_listing.is_empty());
        let RestoredItem::Reply(reply) = &reopened.items[1] else {
            panic!("reply")
        };
        assert_eq!(
            reply.parts,
            [RestoredPart::Reminder {
                source: "agent_listing_delta".to_string(),
                body: "BODY".to_string(),
            }]
        );
    }

    #[test]
    fn a_validation_failure_and_a_call_cancelled_before_it_started_are_written_as_the_original() {
        // agent_listing_probe.ts V (TaskOutput with an empty id: validateInput refuses it) and X
        // (Write, the second call of a step, never started after an Escape during the first).
        use crate::chat_session::ChatSession;
        use crate::chat_tools::{ChatTools, failed_execution};
        use zc_contracts::errors::index::CoreErrorType;
        use zc_core::tool::types::ExecutableToolCall;
        let facts = facts();
        let path = scratch_db("refused-early");
        let store = ScreenStore::open(&path).unwrap();
        let mut turn = store.begin_turn(SID);
        turn.user_prompt(&facts, "V prompt").unwrap();
        turn.step_started(&facts).unwrap();
        let call = |id: &str, name: &str, input: Value| ExecutableToolCall {
            id: id.to_string(),
            name: name.to_string(),
            input,
        };
        // The screen's own result for V.
        let v = call(
            "call_v",
            "TaskOutput",
            json!({ "task_id": "", "block": false }),
        );
        let tools = ChatTools::new(ChatSession::new("/w/proj"));
        let outcome = tools.execute(&v, &zc_rt::CancelToken::new(), None);
        turn.tool_pending(&v.id, &v.name, &v.input).unwrap();
        turn.tool_settled(&v.id, &outcome.execution).unwrap();
        let x = call(
            "call_write",
            "Write",
            json!({ "file_path": "/w/proj/never.txt", "content": "x" }),
        );
        turn.tool_pending(&x.id, &x.name, &x.input).unwrap();
        turn.tool_settled(
            &x.id,
            &failed_execution(
                &x,
                CoreErrorType::ToolCancelled,
                "Tool execution cancelled".to_string(),
                None,
            ),
        )
        .unwrap();
        let tool_parts: Vec<Value> = data(&path, PARTS)
            .iter()
            .filter_map(|p| {
                let v: Value = serde_json::from_str(p).unwrap();
                (v["type"] == "tool").then(|| {
                    json!([
                        v["tool"],
                        v["state"]["status"],
                        v["state"]["input"],
                        v["state"]["error"],
                        v["state"]["metadata"],
                        v["metadata"],
                        v["state"]["time"]["start"],
                        v["state"]["time"]["end"],
                    ])
                })
            })
            .collect();
        assert_eq!(
            tool_parts,
            vec![
                json!(["TaskOutput", "error", { "task_id": "", "block": false }, "Task ID is required", { "modelContent": "<tool_use_error>Task ID is required</tool_use_error>" }, {}, "<ms time>", "<ms time>"]),
                json!(["Write", "error", { "file_path": "/w/proj/never.txt", "content": "x" }, "Tool execution cancelled", {}, {}, "<ms time>", "<ms time>"]),
            ]
        );
    }

    #[test]
    fn a_saved_session_reopens() {
        let path = scratch_db("reopen");
        let store = ScreenStore::open(&path).unwrap();
        write_first_turn(&store);
        store
            .set_execution_state(SID, CollaborationMode::Plan, true)
            .unwrap();
        store.set_model(SID, "other-model").unwrap();
        // A second program run on the same file.
        let again = ScreenStore::open(&path).unwrap();
        let loaded = again.load(SID).unwrap();
        assert_eq!(
            loaded.counts,
            ResumeCounts {
                applied_message_count: 3,
                message_count: 3,
                part_count: 10,
                interrupted_tool_count: 0
            }
        );
        assert_eq!(
            format_resume_result(SID, &loaded.info.directory, &loaded.counts),
            format!(
                "Resumed session {SID}.\nDirectory: /w/proj\nMessages: 3/3; parts: 10; interrupted tools: 0"
            )
        );
        assert_eq!(loaded.mode, Some((CollaborationMode::Plan, true)));
        assert_eq!(loaded.model.as_deref(), Some("other-model"));
        assert_eq!(loaded.todos.len(), 1);
        assert_eq!(
            loaded.items[0],
            RestoredItem::User("  Read   the note\n and plan  ".to_string())
        );
        let RestoredItem::Reply(reply) = &loaded.items[1] else {
            panic!("reply")
        };
        let kinds: Vec<&str> = reply
            .parts
            .iter()
            .map(|p| match p {
                RestoredPart::StepStarted => "start",
                RestoredPart::Reasoning(_) => "reasoning",
                RestoredPart::Text(_) => "text",
                RestoredPart::Tool(_) => "tool",
                RestoredPart::StepFinished { .. } => "finish",
                _ => "other",
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "start",
                "reasoning",
                "text",
                "tool",
                "tool",
                "finish",
                "start",
                "text",
                "finish"
            ]
        );
        let RestoredPart::Tool(read) = &reply.parts[4] else {
            panic!("tool")
        };
        assert_eq!(
            read.state.model_text(),
            "1\tfirst line\n2\tsecond line\n3\t"
        );
        assert_eq!(read.input, json!({ "file_path": "/w/proj/note.txt" }));
        // ReadSessionContext's port sees the session; another prompt adds no second row.
        let port = again.session_port();
        assert_eq!(
            port.get_session(SID).unwrap().map(|s| s.title),
            Some("Read the note and plan".to_string())
        );
        assert_eq!(port.messages(SID).unwrap().len(), 3);
        let mut next = again.begin_turn(SID);
        next.user_prompt(&facts(), "And then?").unwrap();
        assert_eq!(
            column(&path, "select count(*) as n from session", "n"),
            vec![json!(1)]
        );
        assert_eq!(
            column(&path, "select title from session", "title"),
            vec![json!("Read the note and plan")]
        );
        // Listing: exact directory, newest first; another directory lists nothing.
        let listed = again.list_sessions("/w/proj", 50).unwrap();
        assert_eq!(
            listed.iter().map(|s| s.id.clone()).collect::<Vec<_>>(),
            vec![SID.to_string()]
        );
        assert_eq!(
            again.latest_session("/w/proj").unwrap().map(|s| s.id),
            Some(SID.to_string())
        );
        assert!(again.list_sessions("/w/proj/sub", 50).unwrap().is_empty());
        assert_eq!(
            again.load("sess_nope").unwrap_err(),
            "Session not found: sess_nope"
        );
        let text = session_list_text(&listed);
        assert!(text.starts_with(
            "Resume Session\nChoose a session to resume.\nRead the note and plan\n  sess_11111111-2... | /w/proj | "
        ));
        assert!(text.ends_with(&format!(" | root\n  /resume {SID}")));
    }

    #[test]
    fn a_failed_write_stops_saving_with_one_notice() {
        // D3: the store that cannot open, and a write that fails.
        let blocker = scratch_db("blocker");
        let store = ScreenStore::open(&blocker).unwrap();
        let below = format!("{blocker}/inside/db.sqlite");
        assert!(ScreenStore::open(&below).is_err());
        store.store.close().unwrap();
        let mut turn = store.begin_turn(SID);
        let first = turn.user_prompt(&facts(), "lost").unwrap_err();
        assert!(
            first.starts_with("Saving this session stopped: "),
            "{first}"
        );
        assert!(!store.saving());
        assert_eq!(turn.step_started(&facts()), Ok(()));
        assert_eq!(turn.turn_ended(TurnOutcome::Completed), Ok(()));
        // Todos stay in memory once saving stopped.
        let port = store.session_port();
        let todos = vec![TodoItem {
            content: "c".to_string(),
            status: TodoStatus::Pending,
            priority: TodoPriority::Low,
        }];
        port.update_todos(SID, &todos).unwrap();
        assert_eq!(port.read_todos(SID).unwrap(), todos);
        assert_eq!(store.take_notice(), None);
    }

    #[test]
    fn texts_of_the_session_commands() {
        assert_eq!(
            format_new_session_result(SID),
            format!("Started new session {SID}.")
        );
        assert_eq!(
            RESUME_CONTINUE_CONFLICT,
            "--resume and --continue cannot be used together."
        );
        assert_eq!(
            no_resumable_session("/w"),
            "No resumable session found for /w"
        );
        assert_eq!(short_id("sess_short"), "sess_short");
        assert_eq!(short_id(SID), "sess_11111111-2...");
        assert_eq!(format_time(0), "1970-01-01 00:00");
        assert_eq!(format_time(1_796_119_850_766), "2026-12-01 10:10");
        assert_eq!(format_time(951_782_400_000 + 59_999), "2000-02-29 00:00");
        assert_eq!(
            session_list_text(&[]),
            "No saved sessions found for this directory."
        );
        assert_eq!(
            title_from_input("  Read   the note\n and plan  "),
            "Read the note and plan"
        );
        assert_eq!(title_from_input(" \n "), "Untitled session");
        let long = "a".repeat(61);
        assert_eq!(title_from_input(&long), format!("{}...", "a".repeat(57)));
        assert_eq!(slugify("/Media/1TB-NVMe/x y"), "media-1tb-nvme-x-y");
        assert_eq!(slugify("///"), "session");
        assert_eq!(project_id_from_directory("/w/proj"), "proj_w-proj");
    }
}
