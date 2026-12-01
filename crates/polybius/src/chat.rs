//! `chat`: `polybius chat`, the chat screen.
//!
//! A conversation with one model over the OpenAI chat-completions wire format, with ZCodium's
//! agent loop and its tools (`chat_agent`, `chat_tools`), drawn with `zc-term` in the layout of
//! the original TUI (see `chat_view`). The system prompt is ZCodium's (`chat_session`). The
//! conversation is saved in the original's session database (lane t2's `chat_store`; off with
//! `--no-save` or `POLYBIUS_SAVE=off`) and reopened with `--resume`, `--continue`, `/resume`
//! and `/continue`; `/new` (alias `/clear`) starts a new session.
//!
//! One thread owns the terminal and all state; every turn runs on its own thread and reports
//! through a mailbox (`chat_client::NetEvent`).

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use zc_rt::{CancelReason, CancelToken, Mailbox, Sender, mailbox};
use zc_term::event::{Event, KeyCode, KeyEvent, Mods, MouseButton, MouseKind};
use zc_term::layout::layout;
use zc_term::node::Rect;
use zc_term::paint::paint;
use zc_term::raw::MouseMode;
use zc_term::term::{Terminal, TerminalOptions};
use zc_term::theme::Theme;
use zc_term::widgets::scroll::ScrollState;
use zc_term::widgets::textarea::{Outcome, TextArea, TextAreaStyles};

use zc_aisdk::prompt::ModelMessage;
use zc_contracts::interfaces::context_source_port::ResolvedUserInstructions;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_tui::app_approval::handle_approval_key;
use zc_tui::app_locale::default_tui_copy;
use zc_tui::app_mode::{TuiSetModeResult, switch_tui_mode};
use zc_tui::app_model::ApprovalPrompt;
use zc_tui::app_permission::apply_approval_queue_update;

use crate::chat_agent::{TurnInput, TurnSpec, spawn_notice_turn, spawn_turn};
use crate::chat_approval::{self, ApprovalEvent, ScreenPrompter};
use crate::chat_client::{Endpoint, NetEvent, Sampling, TurnEnd, fetch_models, spawn_models};
use crate::chat_home;
use crate::chat_memory::Memory;
use crate::chat_parts::{PartKind, ReminderPart, ReplyPart, notice_history_entry};
use crate::chat_session::{self, ChatSession, PrefixInput};
use crate::chat_state::{Conversation, Item};
use crate::chat_store::{self, LoadedSession, ScreenStore};
use crate::chat_tools::ChatTools;
use crate::chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED;
use crate::chat_view::{
    COMMANDS, Frame, GLOW_LETTERS, SPINNER_FRAME_MS, SPINNER_FRAMES, SuggestAction, TRANSCRIPT, Ui,
    build, metrics, panel_content_width, screen_mode_label, suggestion_action, thought_row_at,
};
use zc_core::runtime::helpers::agent_listing::collect_runtime_agent_listing;
use zc_core::runtime::helpers::runtime_reminders::ReminderHistoryEntry;
use zc_core::subagent::definitions::create_agent_definitions_reader;
use zc_core::subagent::listing::AGENT_LISTING_DELTA_SOURCE;

/// The endpoint used when neither the flag nor the environment names one: the one the build
/// was given in `POLYBIUS_DEFAULT_BASE_URL`, otherwise the default port of a local llama.cpp
/// server. A build for one machine can so carry that machine's endpoint without the source
/// naming it.
pub const DEFAULT_BASE_URL: &str = match option_env!("POLYBIUS_DEFAULT_BASE_URL") {
    Some(url) => url,
    None => "http://127.0.0.1:8080/v1",
};

/// How `polybius chat` was started.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatOptions {
    /// Where requests go.
    pub endpoint: Endpoint,
    /// The model; `None` takes the first one the endpoint lists.
    pub model: Option<String>,
    /// ZCodium's custom system prompt (it replaces the body of the system prompt).
    pub system: Option<String>,
    /// Sampling settings set on the command line.
    pub sampling: Sampling,
    /// Thinking text starts unfolded.
    pub thinking_shown: bool,
    /// Light colours instead of dark ones.
    pub light: bool,
    /// Without a custom system prompt, send the instruction file of the home directory
    /// (`CLAUDE.md`, then `AGENTS.md`) as the user's default instructions.
    pub home_file: bool,
    /// Only ask the endpoint for its models, print them and leave.
    pub check: bool,
    /// The permission mode the session starts in (`--mode`, `POLYBIUS_MODE`; build by default).
    pub mode: CollaborationMode,
    /// Start with the yolo toggle on (`--yolo`): guarded mode, returning to `mode` when off.
    pub yolo: bool,
    /// The built-in memory (XKS-Memory); off with `--no-memory` or `POLYBIUS_MEMORY=off`.
    pub memory: bool,
    /// `--resume ID`: reopen that saved session before the first draw.
    pub resume: Option<String>,
    /// `--continue` / `-c`: reopen the newest saved session of the working directory.
    pub continue_session: bool,
    /// Save the conversation in the original's session database; off with `--no-save` or
    /// `POLYBIUS_SAVE=off` (the screen's own switch, BRIEF-7).
    pub save: bool,
}

/// `--resume` or `--continue` with saving switched off (the screen's own text).
pub const RESUME_NEEDS_SAVE: &str = "--resume and --continue read the saved sessions; they cannot be used with --no-save or POLYBIUS_SAVE=off.";

/// The wake of the idle delivery (R14): every completion notice the session's port queues posts
/// [`NetEvent::TaskNotice`] into the screen's mailbox (called from the tracker's thread).
pub fn install_notice_wake(session: &ChatSession, tx: &Sender<NetEvent>) {
    let tx = tx.clone();
    session
        .exec
        .set_background_task_notice_wake(Arc::new(move || {
            let _ = tx.send(NetEvent::TaskNotice);
        }));
}

/// The idle delivery of completion notices (R14; ZCodium's `drainRuntimeCommandQueue` with
/// `runTaskNotificationBatch`, which runs after every turn and when a notice is queued while no
/// turn runs): when no turn runs, takes every queued notice as one body (the texts joined by a
/// blank line) and opens the notice turn that answers it in `chat` with the request prefix
/// `prefix` makes. Returns the turn and the messages of its first request for
/// `chat_agent::spawn_notice_turn`; `None` while a turn runs (its next request takes the
/// notices) or when nothing is queued. No user row, no prompt history entry.
pub fn begin_idle_notice_turn(
    chat: &mut Conversation,
    session: &ChatSession,
    prefix: impl FnOnce(&Conversation) -> Vec<ModelMessage>,
) -> Option<(u64, Vec<ModelMessage>)> {
    if chat.is_streaming() {
        return None;
    }
    let body = session.exec.take_background_task_notice_batch()?;
    let prefix = prefix(chat);
    Some(chat.begin_notice_turn(&body, &prefix))
}

/// Enter while a turn runs, as the original's terminal interface answers it
/// (app-submit.ts `submitDuringActiveTurn` on the runtime's `queued`, lanes/t3/queue_probe.ts):
/// the input box is emptied, the input joins the queue panel and the status says
/// `Input queued.` or `Input queued (n pending).`. Returns that status.
pub fn queue_input(queued: &mut Vec<String>, text: &str) -> String {
    queued.push(text.to_string());
    if queued.len() > 1 {
        format!("Input queued ({} pending).", queued.len())
    } else {
        "Input queued.".to_string()
    }
}

/// What the screen does with its queue when a turn ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueStep {
    /// Nothing is queued.
    Nothing,
    /// The turn completed: the oldest input starts the next turn as the user's prompt; the
    /// others stay queued for the turns after it.
    Start(String),
    /// The turn was stopped or failed: every queued input goes back into the input box, one per
    /// line, in front of what is typed there; nothing is sent.
    Restore(String),
}

/// The queue at a turn's end. THE ORIGINAL'S TERMINAL INTERFACE DROPS ITS QUEUE HERE: it empties
/// the panel at `TurnComplete` and `TurnError` and no layer of the CLI ever sends the input
/// (queue_probe.ts: one model call in the 1.5 s after the turn, none carrying the input, also
/// with a tool call in between). The screen instead follows the original's desktop path, whose
/// queue the protocol layer promotes head first when the session is idle and the queue is not
/// held (zcode-protocol-v4/queue-auto-drain.ts `shouldAutoDrainV4QueueHead`; a cancelled or
/// failed turn holds it, turn.ts), and hands a held queue back to the input box.
pub fn queue_after_turn(queued: &mut Vec<String>, end: &TurnEnd, typed: &str) -> QueueStep {
    if queued.is_empty() {
        return QueueStep::Nothing;
    }
    if *end == TurnEnd::Complete {
        return QueueStep::Start(queued.remove(0));
    }
    let mut texts = std::mem::take(queued);
    if !typed.is_empty() {
        texts.push(typed.to_string());
    }
    QueueStep::Restore(texts.join("\n"))
}

/// The request prefix of a turn (system prompt, environment, instructions, skill listing): the
/// session's environment facts and date, as ZCodium keeps them for the whole session (the start
/// directory, not the one a Bash `cd` moved to).
pub fn turn_prefix(
    chat: &Conversation,
    home_path: Option<&std::path::Path>,
    session: &ChatSession,
    model: &str,
    tool_names: Vec<String>,
) -> Vec<ModelMessage> {
    let instructions = turn_instructions(chat, home_path);
    let custom = match (&chat.system, &chat.system_label) {
        (Some(text), None) => Some(text.as_str()),
        _ => None,
    };
    chat_session::request_prefix(PrefixInput {
        env_info: &session.env_info,
        model,
        current_date: &session.current_date,
        instructions,
        custom_system_prompt: custom,
        tool_names,
        skills: session.skill_outcome.as_ref(),
    })
}

/// The user's instructions of a turn: the home file's text with its path, when the instructions
/// came from that file (a custom system prompt is no instruction file).
pub fn turn_instructions(
    chat: &Conversation,
    home_path: Option<&std::path::Path>,
) -> Option<ResolvedUserInstructions> {
    match (&chat.system, home_path, &chat.system_label) {
        (Some(text), Some(path), Some(_)) => Some(chat_session::home_instructions(path, text)),
        _ => None,
    }
}

/// The usage text of the subcommand.
pub const USAGE: &str = "usage: polybius chat [--base-url URL] [--model ID] [--system TEXT] \
[--temperature N] [--top-p N] [--max-tokens N] [--theme dark|light] [--thinking shown|folded] \
[--mode build|edit|plan|yolo|guarded] [--yolo] [--no-memory] [--no-home-file] [--check] \
[--resume ID] [--continue|-c] [--no-save]\n\
environment: POLYBIUS_BASE_URL, POLYBIUS_MODEL, POLYBIUS_SYSTEM, POLYBIUS_API_KEY, POLYBIUS_MODE,\n\
POLYBIUS_MEMORY=off, POLYBIUS_SAVE=off\n\
sessions are saved in ZCodium's database (~/.zcodium/cli/db/db.sqlite, ZCODE_ variables move it);\n\
--resume ID reopens one, --continue the newest of this directory; --no-save: nothing is saved in this run\n\
--yolo (also f5 and /yolo on the screen): tool calls run without asking, dangerous commands still ask\n\
(the original's guarded mode); --mode: the permission mode (build asks before changes; plan only reads;\n\
yolo, shown as Unrestricted, asks for nothing); shift+tab cycles plan, build, guarded, yolo; /mode switches\n\
--no-memory: no built-in memory (XKS-Memory) for this run\n\
the system prompt is ZCodium's; ~/CLAUDE.md or ~/AGENTS.md is sent with it as your default instructions;\n\
--system TEXT is ZCodium's custom system prompt: it replaces the prompt's body and the instruction file is not sent";

/// Reads the arguments after `chat`. `env` looks up an environment variable.
pub fn parse_args(
    args: &[String],
    env: impl Fn(&str) -> Option<String>,
) -> Result<ChatOptions, String> {
    let set = |name: &str| env(name).filter(|value| !value.trim().is_empty());
    let mut base_url = set("POLYBIUS_BASE_URL").unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
    let mut model = set("POLYBIUS_MODEL");
    let mut system = set("POLYBIUS_SYSTEM");
    let mut sampling = Sampling::default();
    let (mut light, mut check) = (false, false);
    let mut home_file = true;
    let mut thinking_shown = false;
    let mut mode = match set("POLYBIUS_MODE") {
        Some(value) => parse_mode(&value)?,
        None => CollaborationMode::Build,
    };
    let mut yolo = false;
    let mut memory = set("POLYBIUS_MEMORY").is_none_or(|value| value.trim() != "off");
    let mut save = set("POLYBIUS_SAVE").is_none_or(|value| value.trim() != "off");
    let mut resume: Option<String> = None;
    let mut continue_session = false;
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let mut value = || {
            rest.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))
        };
        match flag.as_str() {
            "--base-url" => base_url = value()?,
            "--model" => model = Some(value()?),
            "--system" => system = Some(value()?),
            "--temperature" => sampling.temperature = Some(number(flag, &value()?)?),
            "--top-p" => sampling.top_p = Some(number(flag, &value()?)?),
            "--max-tokens" => {
                let text = value()?;
                sampling.max_tokens = Some(
                    text.parse()
                        .map_err(|_| format!("{flag}: {text:?} is not a whole number"))?,
                );
            }
            "--theme" => {
                let name = value()?;
                light = match name.as_str() {
                    "light" => true,
                    "dark" => false,
                    _ => return Err(format!("--theme: {name:?} is neither dark nor light")),
                };
            }
            "--thinking" => {
                let name = value()?;
                thinking_shown = match name.as_str() {
                    "shown" => true,
                    "folded" => false,
                    _ => return Err(format!("--thinking: {name:?} is neither shown nor folded")),
                };
            }
            "--mode" => mode = parse_mode(&value()?)?,
            "--yolo" => yolo = true,
            "--no-memory" => memory = false,
            "--no-home-file" => home_file = false,
            "--check" => check = true,
            "--resume" => resume = Some(value()?),
            "--continue" | "-c" => continue_session = true,
            "--no-save" => save = false,
            _ => return Err(format!("unknown argument {flag:?}\n{USAGE}")),
        }
    }
    // cli/src/resume.ts: both at once is refused before anything starts.
    if resume.is_some() && continue_session {
        return Err(chat_store::RESUME_CONTINUE_CONFLICT.to_string());
    }
    if !save && (resume.is_some() || continue_session) {
        return Err(RESUME_NEEDS_SAVE.to_string());
    }
    Ok(ChatOptions {
        endpoint: Endpoint::new(&base_url, set("POLYBIUS_API_KEY")),
        model,
        system,
        sampling,
        thinking_shown,
        light,
        home_file,
        check,
        mode,
        yolo,
        memory,
        resume,
        continue_session,
        save,
    })
}

/// The `/mode` command (command-center/handlers/mode.ts): without an argument the current mode
/// and the ones on offer; with one of plan, build, edit, guarded, yolo (any case) the switch.
pub fn mode_command(session: &ChatSession, args: &str) -> String {
    const AVAILABLE: &str = "plan, build, guarded, yolo";
    let current = session.tui_mode();
    if args.is_empty() {
        return format!(
            "Current mode: {}. Available modes: {AVAILABLE}.",
            current.as_str()
        );
    }
    let requested = match args.to_lowercase().as_str() {
        "plan" => CollaborationMode::Plan,
        "build" => CollaborationMode::Build,
        "edit" => CollaborationMode::Edit,
        "guarded" => CollaborationMode::Guarded,
        "yolo" => CollaborationMode::Yolo,
        _ => return format!("Unsupported mode: {args}. Available modes: {AVAILABLE}."),
    };
    session.set_mode(requested);
    // The original's text, and for the two modes the screen renames, its name here.
    let shown = match requested {
        CollaborationMode::Guarded => " On this screen: yolo, dangerous commands still ask.",
        CollaborationMode::Yolo => " On this screen: Unrestricted, nothing asks.",
        _ => "",
    };
    format!("Mode switched to {}.{shown}", requested.as_str())
}

/// `/resume` or `/continue` while the run saves nothing (the screen's own text).
pub const SAVING_OFF: &str = "Sessions are not saved in this run (--no-save, POLYBIUS_SAVE=off, or the database could not be opened).";

/// Reopens the saved session `loaded` (REQUESTS R15 G2; `--resume`, `--continue`, `/resume
/// <id>`, `/continue`): the transcript is replaced by the saved one (prompts, answers, thought
/// rows, tool rows, idle notices in their place), the session continues under the saved id
/// with the saved todo list in the sidebar, the saved mode and plan flag (no store write), the
/// reminder history the restored turns make, and the agent listing counted as announced. The
/// endpoint's model stays (the screen talks to one model). Returns the original's answer
/// (`formatResumeResult`).
pub fn reopen_session(
    chat: &mut Conversation,
    session: &mut ChatSession,
    loaded: &LoadedSession,
) -> String {
    chat.clear();
    session.reopen(&loaded.info.id);
    let tools = ChatTools::new(session.clone());
    chat.restore(&loaded.items, |call| tools.new_call(call));
    chat.todos = loaded.todos.clone();
    if let Some((mode, plan_enabled)) = loaded.mode {
        session.restore_mode(mode, plan_enabled);
    }
    restore_agent_listing(chat, session, &tools.names());
    let mut entries = Vec::new();
    for item in &chat.items {
        match item {
            Item::User(_) => entries.push(ReminderHistoryEntry::real_user()),
            Item::TaskNotice(_) => entries.push(notice_history_entry()),
            Item::Reply(reply) => entries.extend(reply.parts.reminder_entries()),
            Item::Notice { .. } => {}
        }
    }
    session.extend_reminder_history(entries);
    chat_store::format_resume_result(&loaded.info.id, &loaded.info.directory, &loaded.counts)
}

/// R-AGENT-2 on the screen's side: the store does not save the agent listing reminder
/// (`TurnRecorder::reminder` keeps only `todo_reminder` and `task_notification`), so a reopened
/// session that has a reply counts the listing of the agent types as announced (the structured
/// delta in `ChatSession::agent_listing`) and puts its reminder back in front of the first
/// reply's first step, where the live turn sent it. The built-in agent types are fixed in this
/// build, so the rebuilt listing is the one that was sent.
fn restore_agent_listing(chat: &mut Conversation, session: &ChatSession, names: &[String]) {
    let Some(at) = chat
        .items
        .iter()
        .position(|item| matches!(item, Item::Reply(_)))
    else {
        return;
    };
    let definitions = create_agent_definitions_reader(&[], None)();
    let Some(listing) =
        collect_runtime_agent_listing(&definitions, &[], names, EMBEDDED_SEARCH_BRANCH_ENABLED)
    else {
        return;
    };
    session.record_agent_listing(listing.delta);
    chat.part_ids += 1;
    let id = chat.part_ids;
    let Item::Reply(reply) = &mut chat.items[at] else {
        return;
    };
    let listed = reply.parts.parts.iter().any(|part| {
        matches!(&part.kind, PartKind::Reminder(reminder) if reminder.source == AGENT_LISTING_DELTA_SOURCE)
    });
    if !listed {
        reply.parts.parts.insert(
            0,
            ReplyPart {
                id,
                step: 1,
                kind: PartKind::Reminder(ReminderPart {
                    source: AGENT_LISTING_DELTA_SOURCE.to_string(),
                    body: listing.content,
                }),
            },
        );
    }
}

/// The session commands (REQUESTS R15 G; command-center/create.ts and slash-commands.ts): `/new`
/// and its alias `/clear` start a new session, `/resume` lists the directory's saved sessions,
/// `/resume <id>` and `/continue [<id>]` reopen one (`/continue` alone: the newest). `cancel` is
/// the running turn's token: a command that replaces the conversation stops that turn and the
/// session's background tasks first. Answers go into the transcript. Returns false for any
/// other command.
pub fn session_command(
    name: &str,
    argument: &str,
    chat: &mut Conversation,
    session: &mut ChatSession,
    cancel: Option<&CancelToken>,
) -> bool {
    let stop = |session: &ChatSession| {
        if let Some(cancel) = cancel {
            cancel.cancel(CancelReason::User);
        }
        session.stop_background_tasks();
    };
    match name {
        "/new" | "/clear" => {
            if !argument.is_empty() {
                chat.notice("Usage: /new", false);
                return true;
            }
            stop(session);
            chat.clear();
            session.reset();
            chat.notice(
                chat_store::format_new_session_result(&session.session_id),
                false,
            );
        }
        "/resume" | "/continue" => {
            let Some(store) = session.store.clone() else {
                chat.notice(SAVING_OFF, true);
                return true;
            };
            let directory = session.working_directory.clone();
            if name == "/resume" && argument.is_empty() {
                match store.list_sessions(&directory, 50) {
                    Ok(list) => chat.notice(chat_store::session_list_text(&list), false),
                    Err(text) => chat.notice(text, true),
                }
                return true;
            }
            let id = if argument.is_empty() {
                match store.latest_session(&directory) {
                    Ok(Some(info)) => info.id,
                    Ok(None) => {
                        chat.notice(chat_store::no_resumable_session(&directory), true);
                        return true;
                    }
                    Err(text) => {
                        chat.notice(text, true);
                        return true;
                    }
                }
            } else {
                argument.to_string()
            };
            match store.load(&id) {
                Ok(loaded) => {
                    stop(session);
                    let text = reopen_session(chat, session, &loaded);
                    chat.notice(text, false);
                }
                Err(text) => chat.notice(text, true),
            }
        }
        _ => return false,
    }
    true
}

/// The `--mode` value as the original CLI reads it (`run.ts`): build, edit, plan, yolo or
/// guarded, with its error text for anything else.
fn parse_mode(value: &str) -> Result<CollaborationMode, String> {
    match value {
        "build" => Ok(CollaborationMode::Build),
        "edit" => Ok(CollaborationMode::Edit),
        "plan" => Ok(CollaborationMode::Plan),
        "yolo" => Ok(CollaborationMode::Yolo),
        "guarded" => Ok(CollaborationMode::Guarded),
        _ => Err(format!(
            "Unsupported --mode value: {value}. Supported modes: build, edit, plan, yolo, guarded."
        )),
    }
}

fn number(flag: &str, text: &str) -> Result<f64, String> {
    text.parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| format!("{flag}: {text:?} is not a number"))
}

/// The instruction file of the home directory, when it is to be sent: no custom system prompt
/// was given and the lookup is not switched off.
fn home_system(options: &ChatOptions) -> Result<Option<chat_home::HomeFile>, String> {
    if !options.home_file || options.system.is_some() {
        return Ok(None);
    }
    match chat_home::home_dir() {
        Some(home) => chat_home::load(&home),
        None => Ok(None),
    }
}

/// What the screen starts with besides its options: the session database (REQUESTS R15 B).
#[derive(Debug, Default)]
pub struct StartStore {
    /// The open database (`None`: saving is off, or it could not be opened).
    pub store: Option<ScreenStore>,
    /// The notice of a database that could not be opened (the run goes on unsaved).
    pub notice: Option<String>,
    /// The session `--resume` or `--continue` reopens.
    pub loaded: Option<LoadedSession>,
}

/// The saved session `--continue` (the newest root session of `cwd`) or `--resume ID` names,
/// read from `store` (cli/src/resume.ts). `Err` is the text the original prints before it
/// exits: `No resumable session found for directory: <cwd>`, `Session not found: <id>`.
pub fn start_session(
    store: &ScreenStore,
    options: &ChatOptions,
    cwd: &str,
) -> Result<Option<LoadedSession>, String> {
    if options.continue_session {
        let latest = store
            .latest_session(cwd)?
            .ok_or_else(|| chat_store::no_resumable_session(cwd))?;
        return store.load(&latest.id).map(Some);
    }
    match &options.resume {
        Some(id) => store.load(id).map(Some),
        None => Ok(None),
    }
}

/// Opens the user's session database (the original's path and `ZCODE_` variables) unless
/// saving is off. Only the screen calls this, never a test. A database that cannot be opened
/// is one notice and an unsaved run, except when `--resume` or `--continue` needs it.
fn open_start_store(options: &ChatOptions, cwd: &str) -> Result<StartStore, String> {
    let mut start = StartStore::default();
    if !options.save {
        return Ok(start);
    }
    let vars: Vec<(String, String)> = std::env::vars().collect();
    let home = zc_libs::fsx::home_dir().map(|path| path.to_string_lossy().into_owned());
    let opened = chat_store::session_db_path(&vars, home.as_deref(), cwd)
        .and_then(|path| ScreenStore::open(&path));
    match opened {
        Ok(store) => {
            start.loaded = start_session(&store, options, cwd)?;
            start.store = Some(store);
        }
        Err(reason) if options.resume.is_some() || options.continue_session => {
            return Err(chat_store::open_failed_notice(&reason));
        }
        Err(reason) => start.notice = Some(chat_store::open_failed_notice(&reason)),
    }
    Ok(start)
}

/// The directory the screen runs in (the session's start directory).
fn start_directory() -> String {
    std::env::current_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_else(|_| "/".to_string())
}

/// Runs the subcommand: the model check or the screen. Returns a one-line summary.
pub fn run(options: ChatOptions) -> Result<String, String> {
    if options.check {
        let models = fetch_models(&options.endpoint)?;
        let system = match home_system(&options) {
            Ok(Some(file)) => format!(
                "instructions: {} ({} characters)",
                file.label,
                file.text.chars().count()
            ),
            Ok(None) if options.system.is_some() => {
                "custom system prompt given on the command line".to_string()
            }
            Ok(None) => "instructions: none".to_string(),
            Err(reason) => format!("instructions not used: {reason}"),
        };
        return Ok(format!(
            "{} answers; models: {}; {system}",
            options.endpoint.base_url,
            models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    // The saved session to reopen is found before the terminal opens: a missing one is the
    // original's error text on stderr and exit status 1.
    let start = open_start_store(&options, &start_directory())?;
    let terminal = Terminal::open_with(&TerminalOptions {
        mouse: MouseMode::Click,
        focus_events: false,
        ..TerminalOptions::default()
    })
    .map_err(|err| format!("cannot open the terminal: {err}"))?;
    let mut app = App::new(options, terminal, start);
    let outcome = app.run();
    // Whatever ended the loop (quit, or a terminal error): no command the screen started
    // outlives it.
    app.session.shut_down();
    outcome
}

/// What a key or command asks the loop to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flow {
    Continue,
    Quit,
}

struct App {
    options: ChatOptions,
    terminal: Terminal,
    theme: Theme,
    chat: Conversation,
    composer: TextArea,
    scroll: ScrollState,
    ui: Ui,
    tx: Sender<NetEvent>,
    rx: Mailbox<NetEvent>,
    cancel: Option<CancelToken>,
    history: Vec<String>,
    history_at: Option<usize>,
    draft: String,
    started: Instant,
    flash_until: Option<Instant>,
    turn_started: Option<Instant>,
    transcript_rect: Option<Rect>,
    /// The part the square has taken letters from: part id, thinking or answer, bytes.
    glow_source: (u64, bool, usize),
    /// Letters of the stream the square has not shown yet.
    glow_pending: VecDeque<char>,
    /// The input text the command panel's selection belongs to.
    suggest_text: String,
    /// What the tools share (working directory, read-file state).
    session: ChatSession,
    /// Where the instruction file of the system prompt is, when it came from a file.
    home_path: Option<std::path::PathBuf>,
    /// Tool calls waiting for the user's decision; the first one is the panel.
    approvals: Vec<ApprovalPrompt>,
    /// The requester's status text while the queue is not empty.
    approval_status: Option<String>,
    /// A completion notice was queued or a turn ended: look for notices to deliver once no
    /// turn runs (R14).
    notice_due: bool,
    /// How the turn that just ended ended (the queue's next step, `queue_after_turn`).
    turn_end: Option<TurnEnd>,
    /// The input box shows the busy placeholder (`Type to queue input`).
    busy_placeholder: bool,
    dirty: bool,
}

impl App {
    fn new(options: ChatOptions, terminal: Terminal, start: StartStore) -> App {
        let theme = if options.light {
            Theme::light()
        } else {
            Theme::dark()
        };
        let (tx, rx) = mailbox();
        let composer = TextArea::new()
            .with_styles(TextAreaStyles::from_theme(&theme))
            .with_placeholder("Type a prompt");
        let mut chat = Conversation::new(options.model.clone(), options.system.clone());
        let mut home_path = None;
        match home_system(&options) {
            Ok(Some(file)) => {
                chat.system = Some(file.text);
                chat.system_label = Some(file.label);
                home_path = Some(file.path);
            }
            Ok(None) => {}
            Err(reason) => chat.notice(reason, true),
        }
        let working_directory = start_directory();
        let thinking_shown = options.thinking_shown;
        let memory = if options.memory {
            Memory::start()
        } else {
            Memory::off("turned off at start")
        };
        // The skills of the user's home and the project (ZCodium's default skill roots).
        let skills = zc_adapters::skills::index::NodeSkillAdapter::new(
            zc_adapters::skills::index::NodeSkillAdapterOptions::default(),
        );
        let mut session = ChatSession::new(&working_directory)
            .with_memory(memory)
            .with_skills(Arc::new(skills));
        if let Some(store) = start.store {
            session = session.with_store(store);
        }
        if let Some(notice) = start.notice {
            chat.notice(notice, true);
        }
        session.set_mode(options.mode);
        if options.yolo {
            session.set_yolo(Some(true));
        }
        install_notice_wake(&session, &tx);
        let tools = ChatTools::new(session.clone()).names();
        // `--resume` / `--continue`: the saved conversation, before the first draw.
        if let Some(loaded) = &start.loaded {
            let text = reopen_session(&mut chat, &mut session, loaded);
            chat.notice(text, false);
        }
        App {
            options,
            terminal,
            theme,
            chat,
            composer,
            scroll: ScrollState::following(),
            ui: Ui {
                show_reasoning: thinking_shown,
                tools,
                ..Ui::default()
            },
            tx,
            rx,
            cancel: None,
            history: Vec::new(),
            history_at: None,
            draft: String::new(),
            started: Instant::now(),
            flash_until: None,
            turn_started: None,
            transcript_rect: None,
            glow_source: (0, false, 0),
            glow_pending: VecDeque::new(),
            suggest_text: String::new(),
            session,
            home_path,
            approvals: Vec::new(),
            approval_status: None,
            notice_due: false,
            turn_end: None,
            busy_placeholder: false,
            dirty: true,
        }
    }

    fn run(&mut self) -> Result<String, String> {
        spawn_models(self.options.endpoint.clone(), self.tx.clone());
        loop {
            while let Some(event) = self.rx.try_recv() {
                match event {
                    NetEvent::Approval { event, .. } => {
                        self.approval_event(event);
                        self.dirty = true;
                    }
                    NetEvent::TaskNotice => self.notice_due = true,
                    other => {
                        // Notices queued while the turn ran and not taken by its requests are
                        // delivered after its end; the queue takes its next step.
                        if let NetEvent::Ended { end, .. } = &other {
                            self.notice_due = true;
                            self.turn_end = Some(end.clone());
                        }
                        self.dirty |= self.chat.apply(other);
                    }
                }
            }
            if !self.chat.is_streaming() {
                self.cancel = None;
                // A store write that failed outside a turn (a mode or model switch).
                if let Some(text) = self.session.take_store_notice() {
                    self.chat.notice(text, true);
                    self.dirty = true;
                }
                // The user's queued input goes first, then the notices (after that turn).
                if let Some(end) = self.turn_end.take() {
                    self.after_turn(&end);
                }
                if self.notice_due && !self.chat.is_streaming() {
                    self.deliver_notices();
                }
            }
            // The input box's placeholder while a turn runs (`InputPane`: `busyPlaceholder`).
            let busy = self.chat.is_streaming();
            if busy != self.busy_placeholder {
                self.busy_placeholder = busy;
                let copy = default_tui_copy();
                let composer = std::mem::replace(&mut self.composer, TextArea::new());
                self.composer = composer.with_placeholder(if busy {
                    copy.input.busy_placeholder
                } else {
                    copy.input.placeholder
                });
                self.dirty = true;
            }
            self.tick();
            self.feed_glow();
            self.sync_suggestions();
            if self.dirty {
                self.draw()?;
                self.dirty = false;
            }
            let animated = self.chat.is_streaming() || self.flash_until.is_some();
            let wait = Duration::from_millis(if animated { 33 } else { 200 });
            let Some(event) = self
                .terminal
                .poll_event(wait)
                .map_err(|err| format!("input failed: {err}"))?
            else {
                continue;
            };
            self.dirty = true;
            if self.handle(event)? == Flow::Quit {
                break;
            }
        }
        self.interrupt();
        // A turn stopped by leaving writes its interrupted end into the session store: wait
        // for its end (3 s at most) before the process goes.
        let deadline = Instant::now() + Duration::from_secs(3);
        let never = CancelToken::new();
        while self.chat.is_streaming() && Instant::now() < deadline {
            match self.rx.recv_timeout(Duration::from_millis(50), &never) {
                Ok(Some(event)) => {
                    self.chat.apply(event);
                }
                Ok(None) => {}
                Err(_) => break,
            }
        }
        // The turns sent to the memory are stored before the screen leaves.
        self.session.memory.flush();
        let prompts = self
            .chat
            .items
            .iter()
            .filter(|item| matches!(item, Item::User(_)))
            .count();
        Ok(format!("chat ended after {prompts} prompts"))
    }

    /// Feeds the square: collects the letters that arrived since the last frame and hands a
    /// share of the backlog to the screen, so that the cells light up one letter after the
    /// other at the pace of the stream, not a whole chunk at once.
    fn feed_glow(&mut self) {
        let fresh: Option<Vec<char>> = self.chat.active_reply().map(|reply| {
            let Some((part, thinking, text)) = reply.parts.streaming_text() else {
                return Vec::new();
            };
            if (self.glow_source.0, self.glow_source.1) != (part, thinking) {
                self.glow_source = (part, thinking, 0);
            }
            // Text only grows, so the remembered length is a character boundary.
            let from = self.glow_source.2.min(text.len());
            self.glow_source.2 = text.len();
            text[from..]
                .chars()
                .filter(char::is_ascii_alphabetic)
                .collect()
        });
        let Some(fresh) = fresh else {
            self.glow_pending.clear();
            if self.ui.glow.take().is_some() {
                self.dirty = true;
            }
            return;
        };
        self.glow_pending.extend(fresh);
        if self.glow_pending.is_empty() {
            return;
        }
        // A quarter of the backlog a frame: it never falls far behind and never jumps.
        let step = self.glow_pending.len().div_ceil(4);
        let shown = self.ui.glow.get_or_insert_with(String::new);
        shown.extend(self.glow_pending.drain(..step));
        let extra = shown.len().saturating_sub(GLOW_LETTERS);
        shown.drain(..extra);
        self.dirty = true;
    }

    /// Advances the spinner and ends an expired status message.
    fn tick(&mut self) {
        if self.chat.is_streaming() {
            let age_ms = self.turn_started.map(|sent| {
                u64::try_from(sent.elapsed().as_millis()).unwrap_or(u64::MAX) / 100 * 100
            });
            if age_ms != self.ui.elapsed_ms {
                self.ui.elapsed_ms = age_ms;
                self.dirty = true;
            }
            let age = age_ms.map(|millis| millis / 1000);
            if age != self.ui.elapsed_s {
                self.ui.elapsed_s = age;
                self.dirty = true;
            }
            let elapsed = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(0);
            let frame = (elapsed / SPINNER_FRAME_MS) as usize % SPINNER_FRAMES.len();
            if frame != self.ui.spinner {
                self.ui.spinner = frame;
                self.dirty = true;
            }
        }
        if self
            .flash_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.flash_until = None;
            self.ui.flash = None;
            self.dirty = true;
        }
    }

    fn flash(&mut self, text: impl Into<String>) {
        self.ui.flash = Some(text.into());
        self.flash_until = Some(Instant::now() + Duration::from_secs(3));
    }

    fn draw(&mut self) -> Result<(), String> {
        let (cols, rows) = self.terminal.size();
        // The TUI's mode: `plan` while plan mode is on (EnterPlanMode and ExitPlanMode switch
        // it during a turn).
        self.ui.mode = self.session.tui_mode();
        self.ui.memory = self.session.memory.status_line();
        // A plan review takes the plan rows the terminal leaves it and keeps its scroll inside.
        if let Some(review) = self
            .approvals
            .first_mut()
            .and_then(|approval| approval.plan_review.as_mut())
        {
            chat_approval::fit_plan_review(
                review,
                panel_content_width(cols, self.ui.sidebar),
                rows,
            );
        }
        self.ui.panel = self.approvals.first().map(|approval| {
            chat_approval::bottom_panel(
                approval,
                panel_content_width(cols, self.ui.sidebar),
                self.approval_status.clone(),
            )
        });
        let host = self.options.endpoint.host().to_string();
        let tree_of = |app: &App| {
            let frame = Frame {
                chat: &app.chat,
                composer: &app.composer,
                scroll: &app.scroll,
                theme: &app.theme,
                ui: &app.ui,
                host: &host,
                cols,
                rows,
            };
            layout(&build(&frame), Rect::from_size(cols, rows))
        };
        let mut tree = tree_of(self);
        if let Some(metrics) = tree.scroll_metrics(TRANSCRIPT) {
            let before = self.scroll.offset();
            self.scroll.apply_metrics(metrics);
            // The first layout used the old offset; when following the tail moved it, lay out
            // again so that the frame shows the newest row.
            if self.scroll.offset() != before {
                tree = tree_of(self);
            }
        }
        self.transcript_rect = tree.rect_of(TRANSCRIPT);
        self.terminal.draw(|grid| {
            grid.clear();
            paint(&tree, grid);
        });
        self.terminal
            .flush()
            .map_err(|err| format!("flush failed: {err}"))
    }

    fn handle(&mut self, event: Event) -> Result<Flow, String> {
        match event {
            Event::Key(key) => self.key(key),
            Event::Mouse(mouse) => {
                if self.ui.mouse_scroll
                    && !self.scroll.handle_mouse(&mouse)
                    && matches!(mouse.kind, MouseKind::Up(MouseButton::Left))
                {
                    self.click(mouse.x, mouse.y);
                }
                Ok(Flow::Continue)
            }
            // The input box is hidden while a tool call waits for the user: nothing is pasted.
            // (A plan review takes the paste into its feedback field.)
            Event::Paste(text) if !self.approvals.is_empty() => {
                chat_approval::plan_review_paste(&mut self.approvals, &text);
                Ok(Flow::Continue)
            }
            Event::Paste(text) => {
                self.composer.handle_paste(&text);
                self.history_at = None;
                Ok(Flow::Continue)
            }
            Event::Resize(..) | Event::Focus(_) | Event::Reply(_) => Ok(Flow::Continue),
        }
    }

    /// A change of the approval queue or a status text from a turn's requester.
    fn approval_event(&mut self, event: ApprovalEvent) {
        match event {
            ApprovalEvent::Queue(update) => {
                apply_approval_queue_update(&mut self.approvals, update);
                if self.approvals.is_empty() {
                    self.approval_status = None;
                }
            }
            ApprovalEvent::Status(status) => self.approval_status = Some(status),
        }
    }

    /// While a tool call waits for the user every key belongs to the approval panel, as in the
    /// original: up and down choose, Enter confirms, Escape denies, the rest does nothing.
    fn approval_key(&mut self, key: &KeyEvent) {
        // The plan review of ExitPlanMode has its own keys (the screen's, see chat_approval).
        if self
            .approvals
            .first()
            .is_some_and(|approval| approval.plan_review.is_some())
        {
            match chat_approval::plan_review_key(key, &mut self.approvals, chat_approval::wall_ms())
            {
                chat_approval::PlanReviewOutcome::Open => {}
                chat_approval::PlanReviewOutcome::Hint(text)
                | chat_approval::PlanReviewOutcome::Answered(text) => self.flash(text),
            }
            if self.approvals.is_empty() {
                self.approval_status = None;
            }
            return;
        }
        let mut status = None;
        handle_approval_key(
            &chat_approval::tui_key(key),
            &mut self.approvals,
            &mut |text| status = Some(text),
            chat_approval::wall_ms(),
        );
        if let Some(status) = status {
            self.flash(status);
        }
        if self.approvals.is_empty() {
            self.approval_status = None;
        }
    }

    fn key(&mut self, key: KeyEvent) -> Result<Flow, String> {
        if !self.approvals.is_empty() {
            self.approval_key(&key);
            return Ok(Flow::Continue);
        }
        // Shift+Tab cycles the permission mode (`isModeSwitchKey`): plan, build, guarded, yolo.
        // The status names the mode with the screen's label (`yolo` for guarded, `Unrestricted`
        // for the original's yolo).
        if key.code == KeyCode::BackTab {
            let session = self.session.clone();
            let mut set_mode = |mode: CollaborationMode| {
                session.set_mode(mode);
                Ok(TuiSetModeResult {
                    mode,
                    response: Some(format!("Mode switched to {}.", screen_mode_label(mode))),
                })
            };
            let (_, status) = switch_tui_mode(self.session.tui_mode(), Some(&mut set_mode));
            self.flash(status);
            return Ok(Flow::Continue);
        }
        // THE USER'S ORDER: F5 toggles yolo (guarded mode) on and off.
        if key.code == KeyCode::F(5) {
            let status = self.session.set_yolo(None);
            self.flash(status);
            return Ok(Flow::Continue);
        }
        if let Some(flow) = self.suggestion_key(&key)? {
            return Ok(flow);
        }
        let ctrl = key.mods.contains(Mods::CTRL);
        match key.code {
            KeyCode::Char('c') if ctrl => {
                if self.chat.is_streaming() {
                    self.interrupt();
                } else if !self.composer.is_empty() {
                    self.composer.set_text("");
                    self.history_at = None;
                } else {
                    return Ok(Flow::Quit);
                }
            }
            KeyCode::Char('d') if ctrl && self.composer.is_empty() => return Ok(Flow::Quit),
            KeyCode::Char('l') if ctrl => self.terminal.invalidate(),
            KeyCode::Esc => self.interrupt(),
            KeyCode::F(2) => {
                self.ui.mouse_scroll = !self.ui.mouse_scroll;
                let mode = if self.ui.mouse_scroll {
                    MouseMode::Click
                } else {
                    MouseMode::Off
                };
                self.terminal
                    .raw_mut()
                    .set_mouse(mode)
                    .map_err(|err| format!("cannot switch the mouse mode: {err}"))?;
                self.flash(if self.ui.mouse_scroll {
                    "mouse: the wheel scrolls the transcript"
                } else {
                    "mouse: released, select text with the terminal"
                });
            }
            KeyCode::F(3) => self.ui.toggle_all(),
            KeyCode::F(4) => self.ui.sidebar = !self.ui.sidebar,
            KeyCode::PageUp => {
                self.scroll.page_up();
            }
            KeyCode::PageDown => {
                self.scroll.page_down();
            }
            KeyCode::Home if ctrl => {
                self.scroll.scroll_to_top();
            }
            KeyCode::End if ctrl => self.follow_tail(),
            KeyCode::Enter if key.mods.intersects(Mods::SHIFT | Mods::ALT) => {
                self.composer.insert_newline();
                self.history_at = None;
            }
            _ => match self.composer.handle(&key) {
                Outcome::Submit => return self.submit(),
                Outcome::HistoryPrev => self.recall(false),
                Outcome::HistoryNext => self.recall(true),
                Outcome::Changed => self.history_at = None,
                Outcome::Handled | Outcome::Ignored => {}
            },
        }
        Ok(Flow::Continue)
    }

    /// A click on a thought row folds or unfolds that one reply's thinking.
    fn click(&mut self, x: u16, y: u16) {
        let Some(rect) = self.transcript_rect else {
            return;
        };
        if !rect.contains(i32::from(x), i32::from(y)) {
            return;
        }
        // The transcript has one row of padding above its first row.
        let row = usize::try_from(i32::from(y) - rect.y).unwrap_or(0) + self.scroll.offset();
        let Some(line) = row.checked_sub(1) else {
            return;
        };
        let width = metrics(self.terminal.size().0, self.ui.sidebar).text;
        if let Some(part) = thought_row_at(&self.chat, width, &self.theme, &self.ui, line) {
            self.ui.toggle(part);
        }
    }

    fn follow_tail(&mut self) {
        self.scroll.set_follow_tail(true);
        self.scroll.scroll_to_bottom();
    }

    /// Escape: cancels the running turn and stops every background task (their process groups
    /// end; the coordinator's order, lane t2's R10).
    fn interrupt(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel(CancelReason::User);
        }
        self.session.stop_background_tasks();
    }

    /// A changed input starts the command panel over: first row selected, panel open.
    fn sync_suggestions(&mut self) {
        let text = self.composer.text();
        if text != self.suggest_text {
            self.suggest_text = text;
            self.ui.command_index = 0;
            self.ui.command_dismissed = false;
        }
    }

    /// The keys of the open command panel. `None` when the key is not for the panel.
    fn suggestion_key(&mut self, key: &KeyEvent) -> Result<Option<Flow>, String> {
        let action = suggestion_action(key.code, key.mods, &self.composer.text(), &self.ui);
        match action {
            None => return Ok(None),
            Some(SuggestAction::Select(index)) => self.ui.command_index = index,
            Some(SuggestAction::Fill(name)) => {
                self.composer.set_text(&format!("{name} "));
                self.composer.move_buffer_end(false);
                self.history_at = None;
            }
            Some(SuggestAction::Run(name)) => {
                self.composer.set_text("");
                self.history_at = None;
                return self.command(name).map(Some);
            }
            Some(SuggestAction::Dismiss) => self.ui.command_dismissed = true,
        }
        Ok(Some(Flow::Continue))
    }

    /// Up on the first row and Down on the last row walk through earlier prompts.
    fn recall(&mut self, newer: bool) {
        if self.history.is_empty() {
            return;
        }
        let next = match (self.history_at, newer) {
            (None, false) => {
                self.draft = self.composer.text();
                Some(self.history.len() - 1)
            }
            (None, true) => return,
            (Some(at), false) => Some(at.saturating_sub(1)),
            (Some(at), true) if at + 1 < self.history.len() => Some(at + 1),
            (Some(_), true) => None,
        };
        let text = match next {
            Some(at) => self.history[at].clone(),
            None => std::mem::take(&mut self.draft),
        };
        self.history_at = next;
        self.composer.set_text(&text);
        self.composer.move_buffer_end(false);
    }

    fn submit(&mut self) -> Result<Flow, String> {
        let text = self.composer.text();
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return Ok(Flow::Continue);
        }
        if trimmed.starts_with('/') {
            self.composer.set_text("");
            self.history_at = None;
            return self.command(&trimmed);
        }
        // A turn runs: the input is queued (`queue_input`) and the box is emptied; the input
        // history keeps it (`recordAcceptedInputHistory(..., "steered_input")`).
        if self.chat.is_streaming() {
            self.history.push(trimmed.clone());
            self.history_at = None;
            self.composer.set_text("");
            let status = queue_input(&mut self.ui.queued, &trimmed);
            self.flash(status);
            return Ok(Flow::Continue);
        }
        if self.chat.model.is_none() {
            self.flash("no model yet: the server has not listed one (/model <id> sets one)");
            spawn_models(self.options.endpoint.clone(), self.tx.clone());
            return Ok(Flow::Continue);
        }
        self.history.push(trimmed.clone());
        self.history_at = None;
        self.composer.set_text("");
        self.start_turn(&trimmed);
        Ok(Flow::Continue)
    }

    fn start_turn(&mut self, text: &str) {
        let Some(model) = self.chat.model.clone() else {
            return;
        };
        let tools = ChatTools::new(self.session.clone());
        let prefix = turn_prefix(
            &self.chat,
            self.home_path.as_deref(),
            &self.session,
            &model,
            tools.names(),
        );
        let (turn, messages) = self.chat.begin_turn(text, &prefix);
        self.launch(TurnInput::Prompt, turn, messages, model, tools);
    }

    /// The queue's step after a turn (`queue_after_turn`): the next queued prompt starts, or a
    /// held queue goes back into the input box.
    fn after_turn(&mut self, end: &TurnEnd) {
        match queue_after_turn(&mut self.ui.queued, end, &self.composer.text()) {
            QueueStep::Nothing => {}
            QueueStep::Start(text) => self.start_turn(&text),
            QueueStep::Restore(text) => {
                self.composer.set_text(&text);
                self.composer.move_buffer_end(false);
                self.history_at = None;
                self.flash("the turn ended early: the queued input is back in the input box");
            }
        }
    }

    /// Starts a notice turn when no turn runs and notices are queued (R14's idle delivery).
    /// Without a model the notices stay queued and are looked for again on the next frame.
    fn deliver_notices(&mut self) {
        let Some(model) = self.chat.model.clone() else {
            return;
        };
        self.notice_due = false;
        let tools = ChatTools::new(self.session.clone());
        let names = tools.names();
        let home_path = self.home_path.clone();
        let session = &self.session;
        let started = begin_idle_notice_turn(&mut self.chat, session, |chat| {
            turn_prefix(chat, home_path.as_deref(), session, &model, names)
        });
        if let Some((turn, messages)) = started {
            self.launch(TurnInput::TaskNotice, turn, messages, model, tools);
            self.dirty = true;
        }
    }

    /// Spawns the turn `chat` has just opened, with the screen's permission requester.
    fn launch(
        &mut self,
        input: TurnInput,
        turn: u64,
        messages: Vec<ModelMessage>,
        model: String,
        mut tools: ChatTools,
    ) {
        tools.set_prompter(Arc::new(ScreenPrompter::new(
            self.tx.clone(),
            turn,
            self.session.clone(),
        )));
        // A subagent whose profile injects the user's instructions gets the turn's.
        tools.set_user_instructions(turn_instructions(&self.chat, self.home_path.as_deref()));
        let cancel = CancelToken::new();
        let spec = TurnSpec {
            turn,
            endpoint: self.options.endpoint.clone(),
            model,
            sampling: self.options.sampling.clone(),
            live_stats: self.chat.live_stats(),
            messages,
            tools,
            fetch: None,
            cancel: cancel.clone(),
            tx: self.tx.clone(),
        };
        match input {
            TurnInput::Prompt => spawn_turn(spec),
            TurnInput::TaskNotice => spawn_notice_turn(spec),
        }
        self.cancel = Some(cancel);
        self.turn_started = Some(Instant::now());
        self.follow_tail();
    }

    fn command(&mut self, line: &str) -> Result<Flow, String> {
        let (name, argument) = match line.split_once(char::is_whitespace) {
            Some((name, rest)) => (name, rest.trim()),
            None => (line, ""),
        };
        match name {
            "/quit" | "/exit" => return Ok(Flow::Quit),
            "/new" | "/clear" | "/resume" | "/continue" => {
                session_command(
                    name,
                    argument,
                    &mut self.chat,
                    &mut self.session,
                    self.cancel.as_ref(),
                );
                self.follow_tail();
            }
            "/help" => {
                let mut text = String::from("Commands:");
                for (command, summary) in COMMANDS {
                    text.push_str(&format!("\n  {command:<11}{summary}"));
                }
                text.push_str(
                    "\nKeys: enter sends, shift+enter or ctrl+j starts a new line, esc interrupts, \
page up and page down scroll, ctrl+end returns to the newest row, up and down on the first and \
last row recall earlier prompts, f2 hands the mouse back to the terminal for selecting text, \
with the command list open, up and down pick a command, tab fills it in, enter runs it, escape closes the list; f3 folds or unfolds all thinking (a click on a Thought row does one), f4 hides the sidebar, ctrl+c leaves.",
                );
                self.chat.notice(text, false);
                self.follow_tail();
            }
            "/mode" => {
                let text = mode_command(&self.session, argument);
                self.chat.notice(text, false);
                self.follow_tail();
            }
            "/memory" => {
                if argument == "last" {
                    let text = match &self.chat.last_recall {
                        Some(block) => block.clone(),
                        None => "the memory recalled nothing for the last prompt".to_string(),
                    };
                    self.chat.notice(text, false);
                } else {
                    // `command` can wait (0.15 s typical, 30 s at worst): it runs on its own
                    // thread and its answer comes back as a notice.
                    let memory = self.session.memory.clone();
                    let tx = self.tx.clone();
                    let args = argument.to_string();
                    drop(zc_rt::registry::spawn(
                        "polybius-memory-command",
                        move || {
                            let _ = tx.send(NetEvent::Notice {
                                text: memory.command(&args),
                                error: false,
                            });
                        },
                    ));
                }
                self.follow_tail();
            }
            "/yolo" => {
                let on = match argument {
                    "" => None,
                    "on" => Some(true),
                    "off" => Some(false),
                    other => {
                        self.chat
                            .notice(format!("/yolo takes on or off, not {other:?}"), true);
                        return Ok(Flow::Continue);
                    }
                };
                let status = self.session.set_yolo(on);
                self.flash(status.clone());
                self.chat.notice(status, false);
                self.follow_tail();
            }
            "/model" => {
                if argument.is_empty() {
                    let listed = if self.chat.models.is_empty() {
                        "the server has listed none".to_string()
                    } else {
                        self.chat
                            .models
                            .iter()
                            .map(|model| model.id.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    let current = self.chat.model.as_deref().unwrap_or("none");
                    self.chat
                        .notice(format!("model: {current}\nlisted: {listed}"), false);
                    spawn_models(self.options.endpoint.clone(), self.tx.clone());
                } else {
                    self.chat.model = Some(argument.to_string());
                    self.session.record_model(argument);
                    self.chat.notice(format!("model set to {argument}"), false);
                }
                self.follow_tail();
            }
            "/system" => {
                if argument.is_empty() {
                    let text = match (&self.chat.system, &self.chat.system_label) {
                        (Some(system), Some(label)) => format!(
                            "instructions: from {label}, {} characters, sent with ZCodium's system prompt (/system reload reads it again)",
                            system.chars().count()
                        ),
                        (Some(system), None) => format!("custom system prompt: {system}"),
                        (None, _) => {
                            "instructions: none; the system prompt is ZCodium's".to_string()
                        }
                    };
                    self.chat.notice(text, false);
                } else if matches!(argument, "none" | "off" | "clear") {
                    self.chat.system = None;
                    self.chat.system_label = None;
                    self.chat
                        .notice("instructions and custom system prompt removed", false);
                } else if argument == "reload" {
                    match chat_home::home_dir().map(|home| chat_home::load(&home)) {
                        Some(Ok(Some(file))) => {
                            self.chat.notice(
                                format!(
                                    "instructions read from {}, {} characters; they apply from the next prompt",
                                    file.label,
                                    file.text.chars().count()
                                ),
                                false,
                            );
                            self.chat.system = Some(file.text);
                            self.chat.system_label = Some(file.label);
                            self.home_path = Some(file.path);
                        }
                        Some(Ok(None)) | None => self.chat.notice(
                            "no CLAUDE.md or AGENTS.md with text in the home directory",
                            true,
                        ),
                        Some(Err(reason)) => self.chat.notice(reason, true),
                    }
                } else {
                    self.chat.system = Some(argument.to_string());
                    self.chat.system_label = None;
                    self.chat
                        .notice(
                            "custom system prompt set (it replaces the prompt's body); it applies from the next prompt",
                            false,
                        );
                }
                self.follow_tail();
            }
            "/copy" => match self.chat.last_answer().map(|reply| reply.text()) {
                Some(text) => {
                    self.terminal
                        .copy_to_clipboard(&text)
                        .map_err(|err| format!("clipboard write failed: {err}"))?;
                    self.flash(format!(
                        "copied {} characters (needs a terminal that accepts OSC 52)",
                        text.chars().count()
                    ));
                }
                None => self.flash("there is no answer to copy yet"),
            },
            "/retry" => {
                if self.chat.is_streaming() {
                    self.flash("the model is still answering: esc interrupts it");
                } else if let Some(at) = self
                    .chat
                    .items
                    .iter()
                    .rposition(|item| matches!(item, Item::User(_)))
                {
                    let Item::User(text) = self.chat.items[at].clone() else {
                        return Ok(Flow::Continue);
                    };
                    self.chat.items.truncate(at);
                    self.start_turn(&text);
                } else {
                    self.flash("there is no prompt to send again");
                }
            }
            _ => {
                self.chat
                    .notice(format!("unknown command {name}: /help lists them"), true);
                self.follow_tail();
            }
        }
        Ok(Flow::Continue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|text| (*text).to_string()).collect()
    }

    #[test]
    fn the_session_options_resume_continue_and_the_save_switch() {
        let none = |_: &str| None;
        // REQUESTS R15 A; the conflict text is cli/src/resume.ts's (lane t2's constant).
        assert_eq!(
            parse_args(&args(&["--resume", "x", "-c"]), none).unwrap_err(),
            chat_store::RESUME_CONTINUE_CONFLICT
        );
        let continued = parse_args(&args(&["-c"]), none).unwrap();
        assert!(continued.continue_session && continued.resume.is_none());
        assert!(
            parse_args(&args(&["--continue"]), none)
                .unwrap()
                .continue_session
        );
        let resumed = parse_args(&args(&["--resume", "x"]), none).unwrap();
        assert_eq!(resumed.resume.as_deref(), Some("x"));
        assert!(!resumed.continue_session);
        assert!(parse_args(&args(&["--resume"]), none).is_err());
        // Saving is on unless switched off (the screen's own switch).
        assert!(parse_args(&[], none).unwrap().save);
        assert!(!parse_args(&args(&["--no-save"]), none).unwrap().save);
        let off = |name: &str| (name == "POLYBIUS_SAVE").then(|| "off".to_string());
        assert!(!parse_args(&[], off).unwrap().save);
        assert_eq!(
            parse_args(&args(&["--resume", "x"]), off).unwrap_err(),
            RESUME_NEEDS_SAVE
        );
        assert!(USAGE.contains("[--resume ID] [--continue|-c] [--no-save]"));
    }

    #[test]
    fn defaults_come_from_the_environment_and_flags_win() {
        let none = |_: &str| None;
        let plain = parse_args(&[], none).unwrap();
        assert_eq!(plain.endpoint.base_url, DEFAULT_BASE_URL);
        assert_eq!(plain.model, None);
        assert_eq!(plain.sampling, Sampling::default());
        assert!(!plain.check && !plain.light && plain.home_file);

        let env = |name: &str| match name {
            "POLYBIUS_BASE_URL" => Some("http://host:1/v1/".to_string()),
            "POLYBIUS_MODEL" => Some("env-model".to_string()),
            "POLYBIUS_API_KEY" => Some("k".to_string()),
            "POLYBIUS_SYSTEM" => Some("  ".to_string()),
            _ => None,
        };
        let from_env = parse_args(&[], env).unwrap();
        assert_eq!(from_env.endpoint.base_url, "http://host:1/v1");
        assert_eq!(from_env.endpoint.api_key.as_deref(), Some("k"));
        assert_eq!(from_env.model.as_deref(), Some("env-model"));
        assert_eq!(from_env.system, None);

        let flags = parse_args(
            &args(&[
                "--base-url",
                "http://other:2/v1",
                "--model",
                "m",
                "--system",
                "be brief",
                "--temperature",
                "0.5",
                "--top-p",
                "0.95",
                "--max-tokens",
                "64",
                "--theme",
                "light",
                "--no-home-file",
                "--check",
            ]),
            env,
        )
        .unwrap();
        assert_eq!(flags.endpoint.base_url, "http://other:2/v1");
        assert_eq!(flags.model.as_deref(), Some("m"));
        assert_eq!(flags.system.as_deref(), Some("be brief"));
        assert_eq!(
            flags.sampling,
            Sampling {
                temperature: Some(0.5),
                top_p: Some(0.95),
                max_tokens: Some(64)
            }
        );
        assert!(flags.check && flags.light && !flags.home_file);
    }

    #[test]
    fn bad_arguments_are_refused_with_a_reason() {
        let none = |_: &str| None;
        let error = |list: &[&str]| parse_args(&args(list), none).unwrap_err();
        assert!(error(&["--model"]).starts_with("--model needs a value"));
        assert!(error(&["--temperature", "warm"]).contains("is not a number"));
        assert!(error(&["--max-tokens", "1.5"]).contains("is not a whole number"));
        assert!(error(&["--theme", "blue"]).contains("neither dark nor light"));
        assert!(error(&["--nope"]).starts_with("unknown argument \"--nope\""));
        assert_eq!(
            error(&["--mode", "fast"]),
            "Unsupported --mode value: fast. Supported modes: build, edit, plan, yolo, guarded."
        );
    }

    /// `--mode` and `POLYBIUS_MODE`; the `/mode` command's texts as the original's command
    /// center answers them (lanes/t3/mode_probe.ts, `command` lines).
    #[test]
    fn the_mode_starts_from_the_flag_and_the_command_switches_it() {
        let none = |_: &str| None;
        assert_eq!(
            parse_args(&[], none).unwrap().mode,
            CollaborationMode::Build
        );
        assert_eq!(
            parse_args(&args(&["--mode", "guarded"]), none)
                .unwrap()
                .mode,
            CollaborationMode::Guarded
        );
        let yolo = |name: &str| (name == "POLYBIUS_MODE").then(|| "yolo".to_string());
        assert_eq!(parse_args(&[], yolo).unwrap().mode, CollaborationMode::Yolo);
        let session = ChatSession::new("/nonexistent-polybius-mode");
        let texts: Vec<String> = ["", "Guarded", "edit", "auto", "nope", ""]
            .iter()
            .map(|args| mode_command(&session, args))
            .collect();
        assert_eq!(
            texts,
            [
                "Current mode: build. Available modes: plan, build, guarded, yolo.",
                "Mode switched to guarded. On this screen: yolo, dangerous commands still ask.",
                "Mode switched to edit.",
                "Unsupported mode: auto. Available modes: plan, build, guarded, yolo.",
                "Unsupported mode: nope. Available modes: plan, build, guarded, yolo.",
                "Current mode: edit. Available modes: plan, build, guarded, yolo."
            ]
        );
        assert_eq!(session.mode().mode, CollaborationMode::Edit);
    }

    /// The user's yolo toggle: `--yolo` at start; on goes to guarded and remembers the mode, off
    /// returns to it; the memory switch.
    #[test]
    fn the_yolo_toggle_and_the_memory_switch() {
        let none = |_: &str| None;
        let options = parse_args(&args(&["--yolo", "--mode", "plan"]), none).unwrap();
        assert!(options.yolo);
        assert_eq!(options.mode, CollaborationMode::Plan);
        assert!(options.memory);
        assert!(!parse_args(&args(&["--no-memory"]), none).unwrap().memory);
        let off = |name: &str| (name == "POLYBIUS_MEMORY").then(|| "off".to_string());
        assert!(!parse_args(&[], off).unwrap().memory);
        let session = ChatSession::new("/nonexistent-polybius-yolo");
        session.set_mode(CollaborationMode::Plan);
        assert!(session.set_yolo(None).starts_with("yolo ON:"));
        assert_eq!(session.mode().mode, CollaborationMode::Guarded);
        assert!(session.yolo_on());
        assert!(
            session
                .set_yolo(Some(true))
                .starts_with("yolo is already on")
        );
        assert_eq!(session.set_yolo(None), "yolo off: back to Plan.");
        assert_eq!(session.tui_mode(), CollaborationMode::Plan);
        assert_eq!(session.set_yolo(Some(false)), "yolo is already off.");
    }

    /// Plan mode is a flag on top of the permission mode, as in ZCodium's runtime: `/mode plan`
    /// keeps the mode below, another mode clears the flag, and turning plan mode off (by a mode
    /// switch or ExitPlanMode) makes the next request carry the exit notice; turning it on drops
    /// a pending notice.
    #[test]
    fn plan_mode_sits_on_top_of_the_permission_mode() {
        let session = ChatSession::new("/nonexistent-polybius-plan");
        session.set_mode(CollaborationMode::Guarded);
        assert_eq!(mode_command(&session, "plan"), "Mode switched to plan.");
        assert_eq!(session.mode().mode, CollaborationMode::Guarded);
        assert_eq!(session.mode().plan_enabled, Some(true));
        assert_eq!(session.tui_mode(), CollaborationMode::Plan);
        assert!(!session.take_plan_exit_reminder());
        assert_eq!(
            mode_command(&session, ""),
            "Current mode: plan. Available modes: plan, build, guarded, yolo."
        );
        session.set_mode(CollaborationMode::Build);
        assert_eq!(session.tui_mode(), CollaborationMode::Build);
        assert!(session.take_plan_exit_reminder());
        assert!(!session.take_plan_exit_reminder());
        session.set_mode(CollaborationMode::Plan);
        session.set_mode(CollaborationMode::Build);
        session.set_mode(CollaborationMode::Plan);
        assert!(!session.take_plan_exit_reminder());
    }

    /// Enter while a turn runs: the statuses of the original (lanes/t3/queue_probe.ts
    /// `busy.statuses`, `status.queued2`); at the turn's end a completed turn starts the oldest
    /// input and keeps the rest, a stopped or failed one hands everything back to the input box
    /// in front of what is typed there.
    #[test]
    fn prompts_sent_during_a_turn_are_queued_and_taken_up_after_it() {
        let mut queued = Vec::new();
        assert_eq!(queue_input(&mut queued, "first"), "Input queued.");
        assert_eq!(
            queue_input(&mut queued, "second"),
            "Input queued (2 pending)."
        );
        assert_eq!(
            queue_after_turn(&mut queued, &TurnEnd::Complete, ""),
            QueueStep::Start("first".to_string())
        );
        assert_eq!(queued, ["second"]);
        assert_eq!(
            queue_after_turn(&mut queued, &TurnEnd::Complete, "typing"),
            QueueStep::Start("second".to_string())
        );
        assert_eq!(
            queue_after_turn(&mut queued, &TurnEnd::Complete, ""),
            QueueStep::Nothing
        );
        for end in [TurnEnd::Stopped, TurnEnd::Failed("boom".to_string())] {
            let mut queued = vec!["one".to_string(), "two".to_string()];
            assert_eq!(
                queue_after_turn(&mut queued, &end, "draft"),
                QueueStep::Restore("one\ntwo\ndraft".to_string())
            );
            assert!(queued.is_empty());
            let mut queued = vec!["one".to_string()];
            assert_eq!(
                queue_after_turn(&mut queued, &end, ""),
                QueueStep::Restore("one".to_string())
            );
        }
    }
}
