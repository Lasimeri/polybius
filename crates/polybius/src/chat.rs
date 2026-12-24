//! `chat`: `polybius chat`, the chat screen.
//!
//! A conversation with one model over the OpenAI chat-completions wire format, with ZCodium's
//! agent loop and its tools (`chat_agent`, `chat_tools`), drawn with `zc-term` in the layout of
//! the original TUI (see `chat_view`). The system prompt is ZCodium's (`chat_session`). The
//! conversation is saved in the original's session database (lane t2's `chat_store`; off with
//! `--no-save` or `POLYBIUS_SAVE=off`) and reopened with `--resume`, `--continue`, `/resume`
//! and `/continue`; `/new` (alias `/clear`) starts a new session.
//!
//! The `/resume` menu (the user's order of 2026-12-02; the original's session picker, pinned by
//! lanes/t3/resume_menu_probe.ts and lanes/t3/resume_menu_frames_probe.ts): `/resume` without an
//! argument answers `Select a session to resume.` and opens the CLI's `buildSessionSelection`
//! ([`resume_selection`]) above the input box ([`resume_menu_command`]); its keys are the
//! original's `handleSelectionKey` ([`resume_menu_key`]); Enter runs `/resume <id>` as if typed
//! (it goes into the input history, as the command center records it). `/resume <id>` is
//! unchanged. Deviations, the coordinator's order: (1) `/continue` without an argument opens
//! the same menu while the directory has two saved sessions or more (the original reopens the
//! newest; with one session it still does); (2) `--resume` without an id opens the menu at
//! start (the original refuses: `Option '--resume <value>' argument missing`); (3) the rows show
//! no prompt count yet: the store cannot give one without writing (`ScreenStore::load` settles
//! queued inputs and recovers compactions) or reading every message of up to 50 sessions, so it
//! is lane t2's request R-T3-RESUME-1 (lanes/t3/REQUESTS.md); (4) the row of the session the
//! screen shows is marked `current` (`chat_view::CURRENT_SESSION_MARK`). The menu takes every
//! key, the mode keys too, as the original's selection does, except while a server's question is
//! shown (the question replaces the input box and hides the menu); the mouse does nothing to it.
//!
//! One thread owns the terminal and all state; every turn runs on its own thread and reports
//! through a mailbox (`chat_client::NetEvent`).
//!
//! The start (BRIEF-20): `run` loads lane t4's one configuration value (`chat_config::
//! ScreenConfig`: the original's files and variables, the screen's options last; never writes)
//! and `open_screen` starts from it: the endpoint and model ([`configure_options`]: the screen's
//! own endpoint as before for `--base-url`, `--model`, the `POLYBIUS_*` variables or no
//! configured model; else the configured model's endpoint, headers, reasoning rule, window and
//! output budget; a configuration that cannot run fails every turn with `Model creation
//! failed`), every notice of the configuration as a dim row, the permission defaults, the memory
//! switch, the MCP servers and the session database of the same value. Deliberate differences:
//! a configured provider is never asked for its model list (the model and window are the
//! declaration's), so its requests carry no llama.cpp statistics fields, as the original's never
//! do; `--yolo` stays the screen's switch on top of the start mode and is no configuration
//! layer (see [`screen_config_inputs`]).
//!
//! `/model` and `/effort` (R-CFG-13, [`configured_model_command`]): on a configured model they
//! answer as the original's handlers, switch the session's endpoint and save the selection; on
//! the screen's own endpoint `/model` is the screen's as before. Deliberate differences: nothing
//! is written at start (the original writes its legacy import into the personal file when its
//! app starts, so the screen's first save writes import and selection at once); the list names a
//! provider by its id (the original by its `providerName`: REQUESTS R-T3-CFG-4); a model of an
//! API format the screen does not speak is refused with the screen's own text; the sidebar's
//! `model` row and the input box's footer show `provider/model (level)` of a configured session.
//!
//! A configured session saved and reopened (BRIEF-23, [`apply_pending_selection`]; pinned by
//! `lanes/t3/resume_selection_probe.ts`): the session keeps its registry selection
//! (`ChatSession::selection`) and the default for new sessions (the start's selection, then
//! every saved one). `/new` goes on with that default; a reopened session (`-c`, `--resume`,
//! `/resume`, `/continue`, `/fork`) with the selection it stored when the registry still has
//! it, else it stays unbound as the original's does (`/model` says `Current model: not
//! selected.`, a prompt fails with `Model creation failed`, no fallback to the default).
//! Deliberate differences: the original prepares a resume at start lazily (its `/model` says
//! `not selected` until the first prompt), the screen binds the stored selection before its
//! first frame, the state the original reaches after that prompt; a session that stored the
//! screen's own endpoint (`polybius-endpoint`: every session the store writes until lane t2's
//! R-T3-SEL-1) goes on with the default for new sessions, and the screen's own endpoint
//! reopens as before. Not yet wired, waiting for R-T3-SEL-1: the store writes the configured
//! provider and level ([`loaded_selection`] reads what the store gives today).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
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
use zc_contracts::config::{UiLocale, UiThemePreference};
use zc_contracts::interfaces::context_source_port::ResolvedUserInstructions;
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_core::system_reminder::incoming_message::format_incoming_message;
use zc_tui::app_approval::handle_approval_key;
use zc_tui::app_locale::default_tui_copy;
use zc_tui::app_mode::{TuiSetModeResult, switch_tui_mode};
use zc_tui::app_model::ApprovalPrompt;
use zc_tui::app_permission::apply_approval_queue_update;
use zc_tui::app_selection_keyboard::handle_selection_key;
use zc_tui::app_selection_state::create_selection_state;
use zc_tui::types::{TuiSelection, TuiSelectionItem, TuiSelectionPlacement};

use crate::chat_agent::{
    TurnInput, TurnSpec, spawn_compact_command, spawn_notice_turn, spawn_subagent_message_turn,
    spawn_turn,
};
use crate::chat_approval::{self, ApprovalEvent, ScreenPrompter};
use crate::chat_client::{
    CompactionEvent, Endpoint, EndpointNetwork, ModelInfo, NetEvent, Sampling, TurnEnd,
    fetch_models, spawn_models,
};
use crate::chat_compact;
use crate::chat_compact::{AUTO_COMPACT_DEFAULT, AutoCompact};
use crate::chat_config::{self, ScreenCommandLine, ScreenConfig, ScreenConfigInputs, ScreenModel};
use crate::chat_home;
use crate::chat_mcp;
use crate::chat_memory::Memory;
use crate::chat_parts::{PartKind, ReminderPart};
use crate::chat_session::{
    self, ChatSession, PendingSelection, PrefixInput, QueuedTicket, SessionFeatures, TitleTransport,
};
use crate::chat_state::{Conversation, Item};
use crate::chat_store::{self, LoadedSession, QueuedPromptEnd, ScreenStore, TurnOutcome};
use crate::chat_subagent::{SubagentRow, SubagentRowStatus, registry_selection_endpoint};
use crate::chat_tools::ChatTools;
use crate::chat_view::{
    CHILD_TRANSCRIPT, COMMANDS, ChildView, ClickTarget, Frame, GLOW_LETTERS, InstructionFile,
    ResumeMenu, SPINNER_FRAME_MS, SPINNER_FRAMES, SuggestAction, TRANSCRIPT, Ui, build,
    click_target, metrics, panel_content_width, screen_mode_label, subagent_order,
    subagent_status_label, suggestion_action, thought_row_at,
};
use zc_contracts::interfaces::input_history_port::InputHistoryKind;
use zc_contracts::interfaces::session_store_port::{SessionInfo, SessionLastOutcome};
use zc_contracts::skills::index::SkillPort;
use zc_core::permission::service::PermissionConfig;
use zc_provider::config::provider_config::ProviderApiType;
use zc_shared::model_selection::{ModelSelection, ModelSelectionOptions};
use zc_shared::runtime_env::EnvRecord;
use zc_tui::app_compact_timeline::compact_command_from_text;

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
    /// `--mode` or `POLYBIUS_MODE` named the start mode (else the project's last mode is the
    /// start mode, R20 item 7).
    pub mode_given: bool,
    /// Start with the yolo toggle on (`--yolo`): guarded mode, returning to `mode` when off.
    pub yolo: bool,
    /// The built-in memory (XKS-Memory); off with `--no-memory` or `POLYBIUS_MEMORY=off`.
    pub memory: bool,
    /// `--resume ID`: reopen that saved session before the first draw.
    pub resume: Option<String>,
    /// `--resume` without an id (nothing after it, or another option next): open the `/resume`
    /// menu at start (a DEVIATION, the coordinator's order: the original refuses with
    /// `Option '--resume <value>' argument missing`).
    pub resume_menu: bool,
    /// `--continue` / `-c`: reopen the newest saved session of the working directory.
    pub continue_session: bool,
    /// Save the conversation in the original's session database; off with `--no-save` or
    /// `POLYBIUS_SAVE=off` (the screen's own switch, BRIEF-7).
    pub save: bool,
    /// `--context-window N` / `POLYBIUS_CONTEXT_WINDOW=N` (R23b, D6.1): the window in tokens the
    /// screen works against instead of the server's.
    pub context_window: Option<u64>,
    /// `--auto-compact 75|80|90|95|off` / `POLYBIUS_AUTO_COMPACT` (R27, the user's order): the
    /// automatic compaction setting for this run; it wins over the project's stored setting and
    /// is not stored. `None`: the stored one, else 95.
    pub auto_compact: Option<AutoCompact>,
    /// What was typed, apart from what it resolved to (the configuration's layers, R-CFG-5).
    pub typed: TypedOptions,
    /// `--runtime` / `POLYBIUS_RUNTIME=1` (EXPERIMENTAL, lane t18): prompt turns run on the
    /// ported runtime (`chat_runtime`) instead of the screen's own loop. Off by default.
    pub runtime: bool,
}

/// The options the configuration's layers need as typed (R-CFG-5): `parse_args` folds
/// `POLYBIUS_BASE_URL` and the build's default URL into [`ChatOptions::endpoint`], the
/// configuration must know whether `--base-url` / `--model` were given at all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TypedOptions {
    /// `--base-url`.
    pub base_url: Option<String>,
    /// `--model`.
    pub model: Option<String>,
    /// `POLYBIUS_MODE`, parsed.
    pub env_mode: Option<CollaborationMode>,
    /// `--mode`, parsed.
    pub mode: Option<CollaborationMode>,
    /// `--theme` as typed (R-CFG-10: without it the configuration's `ui.theme` decides).
    pub theme: Option<String>,
    /// The locale the environment names (`LC_ALL`, `LC_MESSAGES`, `LANG`, `LANGUAGE`, as the
    /// original's `detectLocale` reads them), when it is a supported one: what `auto` means.
    pub detected_locale: Option<&'static str>,
}

/// The locales `/locale` offers (`CONFIGURABLE_LOCALES` of handlers/locale.ts).
pub const CONFIGURABLE_LOCALES: [&str; 4] = ["auto", "en-US", "zh-CN", "fa-IR"];

/// i18n's `normalizeLocale`: the supported locale a locale text names (encoding and modifier
/// cut off, `_` read as `-`; `C` and `POSIX` name none; any `en`, `zh`, `fa` tag maps to the
/// supported one of its language).
fn normalize_locale(value: &str) -> Option<&'static str> {
    let trimmed = value.trim_matches(zc_json::number::is_js_whitespace);
    let base = trimmed.split('.').next().unwrap_or_default();
    let tag = base.split('@').next().unwrap_or_default().replace('_', "-");
    let lower = tag.to_lowercase();
    if tag.is_empty() || lower == "c" || lower == "posix" {
        return None;
    }
    if let Some(exact) = CONFIGURABLE_LOCALES[1..]
        .iter()
        .find(|supported| **supported == tag)
    {
        return Some(exact);
    }
    let language = |code: &str| lower == code || lower.starts_with(&format!("{code}-"));
    [("en", "en-US"), ("zh", "zh-CN"), ("fa", "fa-IR")]
        .iter()
        .find(|(code, _)| language(code))
        .map(|(_, locale)| *locale)
}

/// i18n's `detectLocale` over the environment (the runtime's `Intl` locale, the original's last
/// candidate, has no counterpart here): the first supported locale of `LC_ALL`, `LC_MESSAGES`,
/// `LANG`, then each entry of `LANGUAGE` (a `:` list).
pub fn detect_locale(env: impl Fn(&str) -> Option<String>) -> Option<&'static str> {
    let mut candidates: Vec<String> = Vec::new();
    for key in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        let Some(value) = env(key).filter(|value| !value.is_empty()) else {
            continue;
        };
        let value = value
            .trim_matches(zc_json::number::is_js_whitespace)
            .to_string();
        if value.is_empty() {
            continue;
        }
        if key == "LANGUAGE" {
            candidates.extend(
                value
                    .split(':')
                    .map(|part| part.trim_matches(zc_json::number::is_js_whitespace))
                    .filter(|part| !part.is_empty())
                    .map(str::to_string),
            );
        } else {
            candidates.push(value);
        }
    }
    candidates
        .iter()
        .find_map(|candidate| normalize_locale(candidate))
}

/// i18n's `resolveLocale`: the locale `setting` means (`auto`: the detected one), `en-US` by
/// default.
pub fn effective_locale(setting: UiLocale, detected: Option<&str>) -> &'static str {
    let candidate = match setting {
        UiLocale::Auto => detected,
        other => Some(ui_locale_tag(other)),
    };
    candidate.and_then(normalize_locale).unwrap_or("en-US")
}

/// The tag of a UI locale setting.
pub fn ui_locale_tag(locale: UiLocale) -> &'static str {
    match locale {
        UiLocale::EnUs => "en-US",
        UiLocale::ZhCn => "zh-CN",
        UiLocale::FaIr => "fa-IR",
        UiLocale::Auto => "auto",
    }
}

/// R-CFG-10: the screen is English only; a locale the configuration (or `/locale`) makes the
/// effective one is noted once (the screen's own text).
pub fn locale_notice(locale: &str) -> Option<String> {
    (locale != "en-US")
        .then(|| format!("config: the UI locale is {locale}; this screen is shown in English only"))
}

/// The `/locale` command (cli/src/command-center/handlers/locale.ts, texts pinned by
/// `lanes/t3/config_screen_probe.ts` part L): without an argument (or `status`, `list`) the
/// current locale and the ones on offer; an unsupported one is refused; a supported one is saved
/// into the user file through the loaded configuration ([`ScreenConfig::save_locale`], the
/// original's `updateUiLocaleInFileConfig`) and becomes `current` (`auto`: the detected locale,
/// else `en-US`); a failed save keeps `current`.
pub fn locale_command(
    config: &ScreenConfig,
    current: &mut String,
    detected: Option<&str>,
    args: &str,
) -> String {
    let available = CONFIGURABLE_LOCALES.join(", ");
    if args.is_empty() || args == "status" || args == "list" {
        return format!(
            "Current locale: {current}.\nAvailable locales: {available}.\nUse /locale <locale> to switch and persist the UI locale."
        );
    }
    let requested = args.trim_matches(zc_json::number::is_js_whitespace);
    let setting = match requested {
        "auto" => UiLocale::Auto,
        "en-US" => UiLocale::EnUs,
        "zh-CN" => UiLocale::ZhCn,
        "fa-IR" => UiLocale::FaIr,
        _ => return format!("Unsupported locale: {args}. Available locales: {available}."),
    };
    match config.save_locale(setting) {
        Ok(saved) => {
            let locale = effective_locale(setting, detected);
            *current = locale.to_string();
            let effective = if requested == locale {
                format!("Locale switched to {locale}.")
            } else {
                format!("Locale set to {requested}; effective locale is {locale}.")
            };
            format!("{effective}\nConfig: {}", saved.path)
        }
        Err(message) => format!("Unable to switch locale: {message}"),
    }
}

/// One selectable model of the configuration's registry, as the original's `toModelOption`
/// (bootstrap/src/app/provider-registry-selection.ts) gives it to `/model`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelOption {
    /// The provider id.
    pub provider_id: String,
    /// The model id (also the original's `label`).
    pub model_id: String,
    /// The provider's label (`providerName ?? providerId`; the screen has the id only:
    /// REQUESTS R-T3-CFG-4).
    pub provider_label: String,
    /// The published reasoning levels (`optionSpecs.reasoningLevel.values`).
    pub levels: Vec<String>,
}

impl ModelOption {
    /// `provider/model`.
    pub fn reference(&self) -> String {
        format!("{}/{}", self.provider_id, self.model_id)
    }

    /// The catalog's default level: the last published one (`reasoning.values.at(-1)`).
    pub fn default_level(&self) -> Option<&str> {
        self.levels.last().map(String::as_str)
    }
}

/// R-CFG-13: the configuration's selectable models in the registry's order.
pub fn model_options(config: &ScreenConfig) -> Vec<ModelOption> {
    let mut options = Vec::new();
    for (provider_id, models) in config.registry_models() {
        for model_id in models {
            let selection = zc_shared::model_selection::ModelSelection {
                provider_id: provider_id.clone(),
                model_id: model_id.clone(),
                options: None,
            };
            let levels = config
                .endpoint_for(&selection)
                .and_then(|endpoint| endpoint.reasoning)
                .map(|rule| rule.levels)
                .unwrap_or_default();
            options.push(ModelOption {
                provider_label: provider_id.clone(),
                provider_id: provider_id.clone(),
                model_id,
                levels,
            });
        }
    }
    options
}

/// R-CFG-13: the session runs on a model of the configuration's registry (not the screen's own
/// endpoint, not refused): `/model` and `/effort` then act on the registry.
pub fn on_configured_model(options: &ChatOptions) -> bool {
    options.endpoint.provider_id != chat_session::PROVIDER_ID && options.endpoint.refusal.is_none()
}

/// R-CFG-13: the active `provider/model (level)` of a configured session, shown by the sidebar
/// and the input box's footer; `None` on the screen's own endpoint (they show the model id as
/// before).
pub fn selection_label(options: &ChatOptions) -> Option<String> {
    if !on_configured_model(options) {
        return None;
    }
    let model = options.model.as_deref().unwrap_or_default();
    let level = options
        .endpoint
        .reasoning
        .as_ref()
        .and_then(|rule| rule.level.as_deref())
        .map(|level| format!(" ({level})"))
        .unwrap_or_default();
    Some(format!("{}/{model}{level}", options.endpoint.provider_id))
}

/// BRIEF-23: the registry selection of a configured session (provider, model, level), as the
/// original's session holds it; `None` on the screen's own endpoint and while unbound.
pub fn session_selection(options: &ChatOptions) -> Option<ModelSelection> {
    if !on_configured_model(options) {
        return None;
    }
    Some(ModelSelection {
        provider_id: options.endpoint.provider_id.clone(),
        model_id: options.model.clone()?,
        options: options
            .endpoint
            .reasoning
            .as_ref()
            .and_then(|rule| rule.level.clone())
            .map(|level| ModelSelectionOptions {
                reasoning_level: Some(level),
            }),
    })
}

/// BRIEF-23: the screen runs on the configuration's registry (its start model is a configured
/// one, not the screen's own endpoint of `--base-url`, `--model`, the variables or the build's
/// default): `/model` lists the registry even while a reopened session is unbound.
pub fn registry_screen(config: &ScreenConfig) -> bool {
    matches!(config.model(), ScreenModel::Configured { .. })
}

/// The screen's dispatch of `/model`, `/effort` and `/variant` (`App::command`): true when
/// [`configured_model_command`] answers the command: `/effort` and `/variant` always, `/model`
/// on a configured model or on a registry screen whose session is unbound (the original lists
/// the registry with `Current model: not selected.`); false for the own endpoint's `/model`
/// and every other command.
pub fn routes_to_registry(name: &str, options: &ChatOptions, config: &ScreenConfig) -> bool {
    match name {
        "/effort" | "/variant" => true,
        "/model" => on_configured_model(options) || registry_screen(config),
        _ => false,
    }
}

/// Puts the session on the registry's `endpoint` of `selection` (the network settings kept):
/// options, the conversation's model and window, the session's window and selection. Neither
/// stored nor saved (the callers do what the original does after it).
fn bind_selection(
    options: &mut ChatOptions,
    chat: &mut Conversation,
    session: &ChatSession,
    selection: &ModelSelection,
    endpoint: &chat_config::ScreenEndpoint,
) {
    let network = options.endpoint.network.clone();
    options.endpoint = Endpoint {
        network,
        ..Endpoint::configured(endpoint)
    };
    options.model = Some(selection.model_id.clone());
    chat.model = Some(selection.model_id.clone());
    chat.refusal = None;
    chat.apply(NetEvent::Models(Ok(vec![ModelInfo {
        id: selection.model_id.clone(),
        llama_cpp: false,
        context_window: endpoint.context_window,
    }])));
    session.set_server_context_window(chat.server_context_window());
    session.set_selection(session_selection(options));
}

/// An unbound session (the original's `setSessionModelSelection(undefined)`): no model, every
/// turn fails with `Model creation failed` before any request, until `/model` selects one.
fn unbind_selection(options: &mut ChatOptions, chat: &mut Conversation, session: &ChatSession) {
    let network = options.endpoint.network.clone();
    options.endpoint = Endpoint {
        network,
        ..Endpoint::refused(chat_config::MODEL_CREATION_FAILED_MESSAGE)
    };
    options.model = None;
    chat.model = None;
    chat.refusal = Some(chat_config::MODEL_CREATION_FAILED_MESSAGE.to_string());
    session.set_selection(None);
}

/// The selection a reopened session stored, as lane t2's `LoadedSession` gives it today: the
/// model id of its `runtime/model_selection` entry, whose provider the store writes as
/// `polybius-endpoint` for every session (`chat_store::SCREEN_PROVIDER_ID`) and without a
/// level. Lane t2's R-T3-SEL-1 item 4 (`LoadedSession::selection`) replaces it with the stored
/// provider and level.
pub fn loaded_selection(loaded: &LoadedSession) -> Option<ModelSelection> {
    loaded.model.clone().map(|model_id| ModelSelection {
        provider_id: chat_store::SCREEN_PROVIDER_ID.to_string(),
        model_id,
        options: None,
    })
}

/// BRIEF-23: what a registry screen does with its selection after the session changed
/// (`ChatSession::take_pending_selection`; nothing on the screen's own endpoint). `/new`: the
/// default for new sessions (the original creates its new app from the personal file's
/// default). A reopened session: the selection it stored when the registry still has it with a
/// level it publishes (`restorePersistedModelSelection`, bootstrap create-app.ts, through
/// `registry.validateSelection`), else unbound (no fallback to the default: case `gone-default`
/// of `lanes/t3/resume_selection_probe.ts`); a session that stored the screen's own endpoint
/// goes on with the default for new sessions (the screen's deviation, see the module text).
/// Nothing is stored or saved: the session's entry already holds the selection, and a resume
/// leaves the personal file's default as it is (probe case `switch`, B4).
pub fn apply_pending_selection(
    options: &mut ChatOptions,
    chat: &mut Conversation,
    session: &ChatSession,
    config: &ScreenConfig,
) {
    let Some(pending) = session.take_pending_selection() else {
        return;
    };
    if !registry_screen(config) {
        return;
    }
    let target = match pending {
        PendingSelection::Reopened(Some(stored))
            if stored.provider_id != chat_store::SCREEN_PROVIDER_ID =>
        {
            Some(stored)
        }
        PendingSelection::Reopened(None) => None,
        PendingSelection::Reopened(Some(_)) | PendingSelection::New => session.default_selection(),
    };
    let bound = target.and_then(|selection| {
        registry_selection_endpoint(config, &selection)
            .ok()
            .map(|endpoint| (selection, endpoint))
    });
    match bound {
        Some((selection, endpoint)) => {
            bind_selection(options, chat, session, &selection, &endpoint)
        }
        None => unbind_selection(options, chat, session),
    }
}

/// The usage line of `/effort` (cli/src/command-center/handlers/effort.ts).
const EFFORT_COMMAND_USAGE: &str = "Use /effort <level>, /variant <level>, or /effort list.";

/// R-CFG-13: `/model`, `/effort` and its alias `/variant` on a configured session, as the
/// original's handlers answer them (cli/src/command-center/handlers/model.ts and effort.ts;
/// pinned by `lanes/t3/model_command_probe.ts`). `/model` (or `list`) lists the registry's
/// models; `/model <provider/model[$level]>` switches to it with the given level, else the
/// catalog's default (the last published level); `/effort` (or `list`) lists the levels;
/// `/effort <level>` (case-insensitive) switches the level. A switch replaces the session's
/// endpoint with the registry's (the network settings kept), shows the model's window, records
/// the model in the session store and saves the selection as the personal file's default
/// (`ScreenConfig::save_default_selection`, the original's `rememberCurrentModelSelection`); a
/// failed save keeps the switch and appends the original's warning. A model of an API format the
/// screen does not speak is refused with the screen's own notice text. On the screen's own
/// endpoint `/effort` answers as the original does for a model without levels; `/model` is not
/// handled here.
pub fn configured_model_command(
    name: &str,
    argument: &str,
    options: &mut ChatOptions,
    chat: &mut Conversation,
    session: &ChatSession,
    config: &ScreenConfig,
) -> String {
    if name == "/model" {
        return model_switch_command(argument, options, chat, session, config);
    }
    let levels = options
        .endpoint
        .reasoning
        .as_ref()
        .map(|rule| rule.levels.clone())
        .unwrap_or_default();
    if !on_configured_model(options) || levels.is_empty() {
        return "Reasoning effort selection is not available for the current model.".to_string();
    }
    let current = options
        .endpoint
        .reasoning
        .as_ref()
        .and_then(|rule| rule.level.clone());
    if argument.is_empty() || argument.to_lowercase() == "list" {
        let mut lines = vec![
            format!(
                "Current reasoning effort: {}.",
                current.as_deref().unwrap_or("not selected")
            ),
            "Available reasoning efforts:".to_string(),
        ];
        for level in &levels {
            let mark = if current.as_deref() == Some(level) {
                " (current)"
            } else {
                ""
            };
            lines.push(format!("- {level}{mark}"));
        }
        lines.push(EFFORT_COMMAND_USAGE.to_string());
        return lines.join("\n");
    }
    let requested = levels
        .iter()
        .find(|level| *level == argument || level.to_lowercase() == argument.to_lowercase())
        .cloned()
        .unwrap_or_else(|| argument.to_string());
    if !levels.contains(&requested) {
        return format!(
            "Unable to switch reasoning effort: Unsupported reasoning effort: {requested}. Available efforts: {}.",
            levels.join(", ")
        );
    }
    if let Some(rule) = options.endpoint.reasoning.as_mut() {
        rule.level = Some(requested.clone());
    }
    session.set_selection(session_selection(options));
    let warning = remember_selection(options, session, config);
    format!("Reasoning effort switched to {requested}.{warning}")
}

/// `/model` of a configured session (see [`configured_model_command`]).
fn model_switch_command(
    argument: &str,
    options: &mut ChatOptions,
    chat: &mut Conversation,
    session: &ChatSession,
    config: &ScreenConfig,
) -> String {
    let catalog = model_options(config);
    if argument.is_empty() || argument == "list" {
        let current = format!(
            "Current model: {}.",
            options
                .model
                .as_ref()
                .map(|model| format!("{}/{model}", options.endpoint.provider_id))
                .unwrap_or_else(|| "not selected".to_string())
        );
        if catalog.is_empty() {
            return format!("{current}\nNo selectable models are configured.");
        }
        let mut lines = vec![current, "Available models:".to_string()];
        for option in &catalog {
            lines.push(format!(
                "- {} ({}; {})",
                option.reference(),
                option.model_id,
                option.provider_label
            ));
        }
        lines.push(
            "Use /model <provider/model> to select a model, then /effort <level> to change reasoning effort."
                .to_string(),
        );
        return lines.join("\n");
    }
    match resolve_model_selection(argument, &catalog).and_then(|selection| {
        let endpoint = config
            .endpoint_for(&selection)
            .ok_or_else(|| format!("Model is not available: {argument}"))?;
        if endpoint.api_type != ProviderApiType::OpenaiChatCompletions {
            let api_type = serde_json::to_value(endpoint.api_type)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_default();
            return Err(format!(
                "{}: {api_type} is not spoken by this screen yet",
                endpoint.provider_id
            ));
        }
        Ok((selection, endpoint))
    }) {
        Ok((selection, endpoint)) => {
            bind_selection(options, chat, session, &selection, &endpoint);
            session.record_model(&selection.model_id);
            let level = selection
                .options
                .as_ref()
                .and_then(|options| options.reasoning_level.clone())
                .unwrap_or_default();
            let warning = remember_selection(options, session, config);
            format!(
                "Model switched to {}/{} ({level}).{warning}",
                selection.provider_id, selection.model_id
            )
        }
        Err(message) => format!("Unable to switch model: {message}"),
    }
}

/// `resolveTuiModelSelection`: the catalog entry named exactly `provider/model`, else the picker
/// value (`provider/model[$level]`, `parseModelPickerValue`), checked against the catalog; the
/// level is the requested one, else the catalog's default, and must be one the model publishes.
pub fn resolve_model_selection(
    argument: &str,
    catalog: &[ModelOption],
) -> Result<zc_shared::model_selection::ModelSelection, String> {
    let requested = match catalog.iter().find(|option| option.reference() == argument) {
        Some(option) => zc_shared::model_selection::ModelSelection {
            provider_id: option.provider_id.clone(),
            model_id: option.model_id.clone(),
            options: None,
        },
        None => zc_shared::model_selection::parse_model_picker_value(argument)
            .map_err(|error| error.to_string())?,
    };
    let option = catalog
        .iter()
        .find(|option| {
            option.provider_id == requested.provider_id && option.model_id == requested.model_id
        })
        .ok_or_else(|| format!("Model is not available: {argument}"))?;
    let level = requested
        .options
        .as_ref()
        .and_then(|options| options.reasoning_level.clone())
        .or_else(|| option.default_level().map(str::to_string))
        .filter(|level| option.levels.contains(level))
        .ok_or_else(|| {
            let levels = option.levels.join(", ");
            format!(
                "Select a supported reasoning effort: {}",
                if levels.is_empty() {
                    "none available"
                } else {
                    &levels
                }
            )
        })?;
    Ok(zc_shared::model_selection::ModelSelection {
        provider_id: requested.provider_id,
        model_id: requested.model_id,
        options: Some(zc_shared::model_selection::ModelSelectionOptions {
            reasoning_level: Some(level),
        }),
    })
}

/// `rememberCurrentModelSelection` (cli/src/command-center/model-selection.ts): the session's
/// model and level saved as the personal file's default selection; the switch stands either
/// way, a failure is the original's warning appended to the answer (`""` when saved). A saved
/// selection is the session's default for new sessions from then on (BRIEF-23).
fn remember_selection(
    options: &ChatOptions,
    session: &ChatSession,
    config: &ScreenConfig,
) -> String {
    let level = options
        .endpoint
        .reasoning
        .as_ref()
        .and_then(|rule| rule.level.clone());
    let (Some(model_id), Some(level)) = (options.model.clone(), level) else {
        return chat_config::selection_save_warning(chat_config::SELECTION_INCOMPLETE_MESSAGE);
    };
    let selection = zc_shared::model_selection::ModelSelection {
        provider_id: options.endpoint.provider_id.clone(),
        model_id,
        options: Some(zc_shared::model_selection::ModelSelectionOptions {
            reasoning_level: Some(level),
        }),
    };
    match config.save_default_selection(Some(&selection)) {
        Ok(_) => {
            session.set_default_selection(Some(selection));
            String::new()
        }
        Err(message) => chat_config::selection_save_warning(&message),
    }
}

/// `--resume` or `--continue` with saving switched off (the screen's own text).
pub const RESUME_NEEDS_SAVE: &str = "--resume and --continue read the saved sessions; they cannot be used with --no-save or POLYBIUS_SAVE=off.";

/// The wake of the idle delivery (R14): every completion notice the session's port queues and
/// every response a subagent queues (RespondToCoordinator) posts [`NetEvent::TaskNotice`] into
/// the screen's mailbox (called from the tracker's or the child's thread).
pub fn install_notice_wake(session: &ChatSession, tx: &Sender<NetEvent>) {
    let notices = tx.clone();
    session
        .exec
        .set_background_task_notice_wake(Arc::new(move || {
            let _ = notices.send(NetEvent::TaskNotice);
        }));
    let responses = tx.clone();
    session.subagent_messages.set_wake(Arc::new(move || {
        let _ = responses.send(NetEvent::TaskNotice);
    }));
}

/// The idle delivery of a subagent's response (ZCodium's `drainRuntimeCommandQueue` running a
/// `subagent-message` command as its own turn): when no turn runs, takes the oldest queued
/// response and opens the turn that answers it in `chat`, its user message
/// `format_incoming_message(response, SubagentReply)` (lanes/t3/respond_probe.ts
/// `B.parent.3.tail`). `None` while a turn runs (its next request takes the responses) or when
/// none is queued. The screen delivers responses before notices.
pub fn begin_idle_subagent_message_turn(
    chat: &mut Conversation,
    session: &ChatSession,
    prefix: impl FnOnce(&Conversation) -> Vec<ModelMessage>,
) -> Option<(u64, Vec<ModelMessage>)> {
    if chat.is_streaming() {
        return None;
    }
    let response = session.subagent_messages.take_first()?;
    let text = format_incoming_message(&response, RuntimeInputPresentation::SubagentReply);
    let prefix = prefix(chat);
    Some(chat.begin_subagent_message_turn(&text, &prefix))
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

/// The input history Up and Down walk (R20 item 2; ZCodium's `useInputHistory`,
/// tui/src/app-input-history.ts, on `recallPreviousInputHistory`): with a session store, the
/// project's recorded inputs across sessions and runs, newest first; without one (saving off),
/// this run's inputs. Every accepted input is recorded first (`recordAcceptedInputHistory`), so
/// the newest is the input just sent.
pub struct InputHistory {
    store: Option<ScreenStore>,
    directory: String,
    own: Vec<String>,
    /// How many inputs back the box shows (the original's `inputHistoryIndexRef`; 0: none).
    index: usize,
    /// What was typed before the first Up (given back after the newest on Down).
    draft: Option<String>,
}

impl InputHistory {
    /// The history of the project `directory` (the session's working directory) in `store`.
    pub fn new(store: Option<ScreenStore>, directory: &str) -> InputHistory {
        InputHistory {
            store,
            directory: directory.to_string(),
            own: Vec::new(),
            index: 0,
            draft: None,
        }
    }

    /// An accepted input of session `session_id` (a prompt that starts a turn, one queued behind
    /// a running turn, a typed slash command); the walk starts again from the newest.
    pub fn record(&mut self, session_id: &str, text: &str, kind: InputHistoryKind) {
        self.own.push(text.to_string());
        if let Some(store) = &self.store {
            let _ = store.record_input_history(&self.directory, session_id, text, kind);
        }
        self.reset();
    }

    /// The walk ends (the box was edited or emptied): the next Up shows the newest again.
    pub fn reset(&mut self) {
        self.index = 0;
        self.draft = None;
    }

    /// The input `skip` back from the newest.
    fn recall(&self, skip: usize) -> Option<String> {
        let text = match &self.store {
            Some(store) => {
                store
                    .recall_previous_input_history(&self.directory, i64::try_from(skip).ok()?)?
                    .text
            }
            None => self.own.iter().rev().nth(skip)?.clone(),
        };
        (!text.is_empty()).then_some(text)
    }

    /// Up (`recallPreviousInput`): the input before the one shown, `typed` kept as the draft at
    /// the first step; `None` when there is none (the box keeps its text).
    pub fn older(&mut self, typed: &str) -> Option<String> {
        if self.draft.is_none() {
            self.draft = Some(typed.to_string());
        }
        let text = self.recall(self.index)?;
        self.index += 1;
        Some(text)
    }

    /// Down (`recallNextInput`): the newer input, the draft after the newest; `None` when no
    /// walk runs or the newer input cannot be read (the box keeps its text).
    pub fn newer(&mut self) -> Option<String> {
        let draft = self.draft.clone()?;
        if self.index <= 1 {
            self.reset();
            return Some(draft);
        }
        self.index -= 1;
        self.recall(self.index - 1)
    }
}

/// Whether a typed slash command goes into the input history: every one but `/login` with an
/// API key method (command-center/history.ts `shouldRecordSlashCommand`, its pattern
/// `(?:^|\s)(?:bigmodel|zai)-coding-plan-api-key(?:\s|$)` on the arguments).
pub fn records_slash_command(line: &str) -> bool {
    let (name, args) = line
        .split_once(zc_json::number::is_js_whitespace)
        .unwrap_or((line, ""));
    name != "/login"
        || !args
            .split(zc_json::number::is_js_whitespace)
            .any(|word| word == "bigmodel-coding-plan-api-key" || word == "zai-coding-plan-api-key")
}

/// Whether a slash command entered while a turn runs acts at once: `/model` and `/effort`
/// (`/variant`) only (cli/src/tui-prompt-handler.ts `sendInput`; both configure the next turn,
/// the running one keeps its model). Every other one, known or not, is queued
/// (lanes/t18/busy_command_probe.out, BUSY rows). Two commands of this screen alone act at once
/// too, as their twins do: `/agents` (a click on a subagent in the sidebar), with which a
/// subagent is watched while its turn runs, and `/yolo` (F5).
pub fn runs_during_a_turn(line: &str) -> bool {
    let name = line
        .split_once(zc_json::number::is_js_whitespace)
        .map_or(line, |(name, _)| name);
    matches!(
        name,
        "/model" | "/effort" | "/variant" | "/agents" | "/yolo"
    )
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
    let instructions = turn_instructions(chat, home_path, session);
    let custom = match (&chat.system, &chat.system_label) {
        (Some(text), None) => Some(text.as_str()),
        _ => None,
    };
    // Run 11 (item 3): the model line names the configured provider's own id (the original
    // writes `local/m` for a user file's provider `local`, lanes/t18/model_line_probe.ts);
    // the screen's own endpoint is `polybius`.
    let provider = session
        .selection()
        .map(|selection| selection.provider_id.to_string());
    chat_session::request_prefix(PrefixInput {
        env_info: &session.env_info,
        provider_id: provider.as_deref(),
        model,
        current_date: &session.current_date,
        instructions,
        custom_system_prompt: custom,
        tool_names,
        skills: session.skill_outcome.as_ref(),
    })
}

/// The user's instructions of a turn: the home file's text ([`home_file_instructions`]), then
/// the original's instruction files the session's context source read (R-CFG-11:
/// `~/.polybius/AGENTS.md`, the nearest project `AGENTS.md`), [`with_home_file`]. The original's
/// files do not depend on the custom system prompt, as in the original (its request user
/// context is built either way).
pub fn turn_instructions(
    chat: &Conversation,
    home_path: Option<&std::path::Path>,
    session: &ChatSession,
) -> Option<ResolvedUserInstructions> {
    with_home_file(
        home_file_instructions(chat, home_path),
        session.instruction_files.as_ref(),
    )
}

/// This program's own home file with its path, when the instructions came from that file (a
/// custom system prompt is no instruction file). The original has no such file.
pub fn home_file_instructions(
    chat: &Conversation,
    home_path: Option<&std::path::Path>,
) -> Option<ResolvedUserInstructions> {
    match (&chat.system, home_path, &chat.system_label) {
        (Some(text), Some(path), Some(_)) => Some(chat_session::home_instructions(path, text)),
        _ => None,
    }
}

/// The home file before the instruction `files` the original's context source found: a file the
/// home file already is left out, merged as the original merges its sources
/// (`mergeInstructionSources`).
pub fn with_home_file(
    home: Option<ResolvedUserInstructions>,
    files: Option<&ResolvedUserInstructions>,
) -> Option<ResolvedUserInstructions> {
    let Some(files) = files else {
        return home;
    };
    let mut sources = home.and_then(|home| home.sources).unwrap_or_default();
    for source in files.sources.iter().flatten() {
        let path = zc_adapters::context::resolve(&source.file_path);
        if !sources
            .iter()
            .any(|kept| zc_adapters::context::resolve(&kept.file_path) == path)
        {
            sources.push(source.clone());
        }
    }
    zc_adapters::context::merge_instruction_sources(sources)
}

/// BRIEF-22 step 0: the original's instruction files a turn sends besides the screen's home
/// file, for the sidebar: the sources [`turn_instructions`] adds after the home file (a file the
/// home file already is left out), without a source the request renders as nothing (its body
/// trims to empty, `build_instruction_source_content`). Each is named relative to the start
/// directory when it lies there and that directory is not the home, with `~/` under `home`, else
/// by its whole path.
pub fn sent_instruction_files(
    chat: &Conversation,
    home_path: Option<&std::path::Path>,
    session: &ChatSession,
    home: &str,
) -> Vec<InstructionFile> {
    let Some(files) = &session.instruction_files else {
        return Vec::new();
    };
    let home_file = match (&chat.system, home_path, &chat.system_label) {
        (Some(_), Some(path), Some(_)) => Some(zc_adapters::context::resolve(path)),
        _ => None,
    };
    let start = session.working_directory.as_str();
    let label = |file_path: &str| {
        let path = Path::new(file_path);
        let under = |root: &str| {
            (!root.is_empty())
                .then(|| path.strip_prefix(root).ok())
                .flatten()
        };
        match (under(start).filter(|_| start != home), under(home)) {
            (Some(relative), _) => relative.display().to_string(),
            (None, Some(relative)) => format!("~/{}", relative.display()),
            (None, None) => file_path.to_string(),
        }
    };
    files
        .sources
        .iter()
        .flatten()
        .filter(|source| source.truncated || !source.content.trim().is_empty())
        .filter(|source| {
            home_file.as_ref() != Some(&zc_adapters::context::resolve(&source.file_path))
        })
        .map(|source| InstructionFile {
            label: label(&source.file_path),
            chars: source.content.chars().count() as u64,
        })
        .collect()
}

/// The usage text of the subcommand.
pub const USAGE: &str = concat!(
    "usage: polybius chat [--base-url URL] [--model ID] [--system TEXT] \
[--temperature N] [--top-p N] [--max-tokens N] [--theme dark|light] [--thinking shown|folded] \
[--mode build|edit|plan|yolo|guarded] [--yolo] [--no-memory] [--no-home-file] [--check] \
[--resume [ID]] [--continue|-c] [--no-save] [--context-window N] [--auto-compact 75|80|90|95|off]\n\
environment: POLYBIUS_BASE_URL, POLYBIUS_MODEL, POLYBIUS_SYSTEM, POLYBIUS_API_KEY, POLYBIUS_MODE,\n\
POLYBIUS_MEMORY=off, POLYBIUS_SAVE=off, POLYBIUS_CONTEXT_WINDOW=N, POLYBIUS_AUTO_COMPACT=95\n\
--context-window N: the context window in tokens, instead of the one the server reports\n\
--auto-compact: compact automatically at 75, 80, 90 or 95 (default) percent of the window, or off\n\
(off: a full context stops the request; /compact still works; /autocompact changes it on the screen)\n\
sessions are saved in ~/",
    zc_shared::data_root_dir_name!(),
    "/cli/db/db.sqlite (POLYBIUS_ or ZCODE_ variables move it);\n\
--resume ID reopens one, --resume alone opens a menu of them (also /resume on the screen),\n\
--continue the newest of this directory; --no-save: nothing is saved in this run\n\
--yolo (also f5 and /yolo on the screen): tool calls run without asking, dangerous commands still ask\n\
(the original's guarded mode); --mode: the permission mode (build asks before changes; plan only reads;\n\
yolo, shown as Unrestricted, asks for nothing); shift+tab cycles plan, build, guarded, yolo; /mode switches\n\
--no-memory: no built-in memory (XKS-Memory) for this run\n\
--runtime (also POLYBIUS_RUNTIME=1): EXPERIMENTAL: prompts run on the ported ZCodium runtime\n\
the system prompt is ZCodium's; ~/CLAUDE.md or ~/AGENTS.md is sent with it as your default instructions;\n\
--system TEXT is ZCodium's custom system prompt: it replaces the prompt's body and the instruction file is not sent"
);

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
    let mut mode_given = false;
    let mut typed = TypedOptions::default();
    let mut mode = match set("POLYBIUS_MODE") {
        Some(value) => {
            mode_given = true;
            let parsed = parse_mode(&value)?;
            typed.env_mode = Some(parsed);
            parsed
        }
        None => CollaborationMode::Build,
    };
    let mut yolo = false;
    let mut runtime = crate::chat_runtime::runtime_switch_from_env(&env);
    let mut memory = set("POLYBIUS_MEMORY").is_none_or(|value| value.trim() != "off");
    let mut save = set("POLYBIUS_SAVE").is_none_or(|value| value.trim() != "off");
    let mut resume: Option<String> = None;
    let mut resume_menu = false;
    let mut continue_session = false;
    let mut context_window = match set("POLYBIUS_CONTEXT_WINDOW") {
        Some(value) => Some(
            chat_compact::parse_context_window_option(&value)
                .map_err(|error| format!("POLYBIUS_CONTEXT_WINDOW: {error}"))?,
        ),
        None => None,
    };
    let mut auto_compact = match set("POLYBIUS_AUTO_COMPACT") {
        Some(value) => Some(
            chat_compact::parse_auto_compact(&value)
                .map_err(|error| format!("POLYBIUS_AUTO_COMPACT: {error}"))?,
        ),
        None => None,
    };
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        // `--resume` takes the next argument as the id unless there is none or it is another
        // option: then the menu opens at start (DEVIATION 2, see the module text).
        if flag == "--resume" {
            match rest.as_slice().first() {
                Some(next) if !next.starts_with('-') => resume = rest.next().cloned(),
                _ => resume_menu = true,
            }
            continue;
        }
        let mut value = || {
            rest.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))
        };
        match flag.as_str() {
            "--base-url" => {
                base_url = value()?;
                typed.base_url = Some(base_url.clone());
            }
            "--model" => {
                model = Some(value()?);
                typed.model = model.clone();
            }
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
                typed.theme = Some(name.clone());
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
            "--mode" => {
                mode = parse_mode(&value()?)?;
                typed.mode = Some(mode);
                mode_given = true;
            }
            "--yolo" => yolo = true,
            "--runtime" => runtime = true,
            "--no-memory" => memory = false,
            "--no-home-file" => home_file = false,
            "--check" => check = true,
            "--continue" | "-c" => continue_session = true,
            "--no-save" => save = false,
            "--context-window" => {
                context_window = Some(chat_compact::parse_context_window_option(&value()?)?);
            }
            "--auto-compact" => {
                auto_compact = Some(
                    chat_compact::parse_auto_compact(&value()?)
                        .map_err(|error| format!("--auto-compact: {error}"))?,
                );
            }
            _ => return Err(format!("unknown argument {flag:?}\n{USAGE}")),
        }
    }
    // cli/src/resume.ts: both at once is refused before anything starts (the menu counts as
    // `--resume`).
    let resumes = resume.is_some() || resume_menu;
    if resumes && continue_session {
        return Err(chat_store::RESUME_CONTINUE_CONFLICT.to_string());
    }
    if !save && (resumes || continue_session) {
        return Err(RESUME_NEEDS_SAVE.to_string());
    }
    typed.detected_locale = detect_locale(&env);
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
        mode_given,
        yolo,
        memory,
        resume,
        resume_menu,
        continue_session,
        save,
        context_window,
        auto_compact,
        typed,
        runtime,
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
    session.remember_project_mode();
    // The original's text, and for the two modes the screen renames, its name here.
    let shown = match requested {
        CollaborationMode::Guarded => " On this screen: yolo, dangerous commands still ask.",
        CollaborationMode::Yolo => " On this screen: Unrestricted, nothing asks.",
        _ => "",
    };
    format!("Mode switched to {}.{shown}", requested.as_str())
}

/// The mode the screen starts in (R20 item 7; create-app.ts reads `readProjectPermissionMode`
/// only when the start configuration names no mode): the one `--mode`, `POLYBIUS_MODE` or
/// `--yolo` named, else the last mode chosen in the project of the session's directory
/// (`ScreenStore::project_mode`), else build. A start mode is configuration, not a switch: it is
/// not saved as the project's mode (lanes/t3/project_mode_probe.ts `fourth.start.with.mode.build`).
/// A reopened session's own saved mode wins over it afterwards (`reopen_session`).
pub fn apply_start_mode(session: &ChatSession, options: &ChatOptions) {
    let project = if options.mode_given || options.yolo {
        None
    } else {
        session
            .store
            .as_ref()
            .and_then(|store| store.project_mode(&session.working_directory))
    };
    session.set_mode(project.unwrap_or(options.mode));
    if options.yolo {
        session.set_yolo(Some(true));
    }
}

/// Enter while a turn runs, with the session store's ledger (R20 item 9): [`queue_input`], and
/// the prompt's `TurnSteerQueued` row (`ChatSession::admit_queued_prompt`) kept in `tickets` in
/// the queue's order (`None`: nothing saved for it).
pub fn queue_prompt(
    session: &ChatSession,
    queued: &mut Vec<String>,
    tickets: &mut Vec<Option<QueuedTicket>>,
    text: &str,
) -> String {
    tickets.push(session.admit_queued_prompt(text));
    queue_input(queued, text)
}

/// [`queue_after_turn`] with the ledger (R20 item 9): the prompt that starts the next turn
/// promotes its row with its message (`ChatSession::promote_next_prompt`); the prompts handed
/// back to the input box because the turn was stopped or failed are dropped from the queue
/// with that reason (`turn_cancelled`, `turn_failed`: the runtime discards a cancelled or failed
/// turn's pending inputs whatever the interface does with their text).
pub fn queue_step(
    session: &ChatSession,
    queued: &mut Vec<String>,
    tickets: &mut Vec<Option<QueuedTicket>>,
    end: &TurnEnd,
    typed: &str,
) -> QueueStep {
    let step = queue_after_turn(queued, end, typed);
    match &step {
        QueueStep::Nothing => {}
        QueueStep::Start(_) => {
            let ticket = if tickets.is_empty() {
                None
            } else {
                tickets.remove(0)
            };
            session.promote_next_prompt(ticket);
        }
        QueueStep::Restore(_) => {
            let reason = match end {
                TurnEnd::Failed(_) => QueuedPromptEnd::TurnFailed,
                _ => QueuedPromptEnd::TurnCancelled,
            };
            for ticket in tickets.drain(..).flatten() {
                session.settle_queued_prompt(&ticket, reason);
            }
        }
    }
    step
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
    // BRIEF-23: the selection the session stored, for `apply_pending_selection` (the caller's,
    // which holds the options and the configuration).
    session.set_pending_selection(PendingSelection::Reopened(loaded_selection(loaded)));
    // BRIEF-17: the profiles were loaded again; what could not be loaded is shown.
    for notice in session.agent_profile_notices() {
        chat.notice(notice, false);
    }
    let tools = ChatTools::new(session.clone());
    chat.restore(&loaded.items, &loaded.compactions, |call| {
        tools.new_call(call)
    });
    chat.todos = loaded.todos.clone();
    // BRIEF-19: the session's subagents, ended, for the sidebar and the child view (whose
    // transcript is loaded when it opens).
    chat.subagents = saved_subagents(chat, session, &loaded.info.id);
    if let Some((mode, plan_enabled)) = loaded.mode {
        session.restore_mode(mode, plan_enabled);
    }
    // R15b: the listing deltas the session announced count as announced again, so the next
    // request lists only what changed (nothing while the agent types are the same); their
    // reminders came back as restored parts, in front of their round's prompt.
    for delta in loaded.agent_listing.clone() {
        session.record_agent_listing(delta);
    }
    session.extend_reminder_history(chat.reminder_entries());
    // R20 item 8: what the model had read, so that an Edit of an unchanged file needs no Read.
    session.restore_read_file_state(loaded);
    chat_store::format_resume_result(&loaded.info.id, &loaded.info.directory, &loaded.counts)
}

/// The session commands (REQUESTS R15 G; command-center/create.ts and slash-commands.ts): `/new`
/// and its alias `/clear` start a new session, `/resume <id>` and `/continue [<id>]` reopen one
/// (`/continue` alone: the newest). `/resume` alone lists the directory's saved sessions as text:
/// the screen asks [`resume_menu_command`] first and opens the menu instead, so the text is what
/// a caller without the menu gets (and the screen's answer when the list could not be read).
/// `cancel` is the running turn's token: a command that replaces the conversation stops that
/// turn and the session's background tasks first. Answers go into the transcript. Returns false
/// for any other command.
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
            // BRIEF-17: the new session loaded the agent profiles again.
            for notice in session.agent_profile_notices() {
                chat.notice(notice, false);
            }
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

/// The title of the `/resume` menu (cli/src/command-center/selections.ts `buildSessionSelection`).
pub const RESUME_MENU_TITLE: &str = "Resume Session";
/// Its prompt row.
pub const RESUME_MENU_PROMPT: &str = "Choose a session to resume.";
/// Its help, after the filter on the helper line.
pub const RESUME_MENU_HELP: &str = "Type to filter, Up/Down choose, Enter resumes, Esc cancels";
/// Its text in place of the rows when none is left.
pub const RESUME_MENU_EMPTY: &str = "No saved sessions found for this directory.";
/// The command center's answer when `/resume` opens the menu (command-center/create.ts).
pub const RESUME_MENU_ANSWER: &str = "Select a session to resume.";
/// The sessions the menu lists at most (`listZCodeSessions({ directory, limit: 50 })`).
pub const RESUME_MENU_LIMIT: i64 = 50;

/// `buildSessionSelection(sessions)`: one row per session (lane t2's
/// `chat_store::session_selection_items`: `/resume <id>`, the title else the id, `<shortId> |
/// <directory>`, `<time> | root` or `<time> | fork of <shortId>`) with the keywords the filter
/// also matches (the directory, the title, the parent id or an empty text), placed above the
/// input box (`placement: "composer"`).
pub fn resume_selection(sessions: &[SessionInfo]) -> TuiSelection {
    let items = chat_store::session_selection_items(sessions)
        .into_iter()
        .zip(sessions)
        .map(|(item, session)| TuiSelectionItem {
            command: item.command,
            disabled_reason: None,
            id: item.id,
            keywords: vec![
                session.directory.clone(),
                session.title.clone(),
                session.parent_id.clone().unwrap_or_default(),
            ],
            input: None,
            meta: Some(item.meta),
            pending: None,
            primary: item.primary,
            secondary: Some(item.secondary),
        })
        .collect();
    TuiSelection {
        empty_message: RESUME_MENU_EMPTY.to_string(),
        filterable: None,
        help: Some(RESUME_MENU_HELP.to_string()),
        items,
        placement: Some(TuiSelectionPlacement::Composer),
        prompt: RESUME_MENU_PROMPT.to_string(),
        selected_index: None,
        title: RESUME_MENU_TITLE.to_string(),
    }
}

/// The `/resume` menu of `sessions` as `session` opens it: the first row selected, no filter,
/// the session the screen shows marked.
fn resume_menu_of(sessions: &[SessionInfo], session: &ChatSession) -> Option<ResumeMenu> {
    create_selection_state(Some(resume_selection(sessions))).map(|state| ResumeMenu {
        state,
        current: session.session_id.clone(),
    })
}

/// The `/resume` menu of `session`'s directory: its saved root sessions, newest first, at most
/// [`RESUME_MENU_LIMIT`]. `Ok(None)` when the run saves nothing; `Err` is the store's text.
pub fn resume_menu(session: &ChatSession) -> Result<Option<ResumeMenu>, String> {
    let Some(store) = &session.store else {
        return Ok(None);
    };
    let sessions = store.list_sessions(&session.working_directory, RESUME_MENU_LIMIT)?;
    Ok(resume_menu_of(&sessions, session))
}

/// `/resume` without an argument, and `/continue` without one while the directory has two saved
/// sessions or more (DEVIATION 1, see the module text): the answer [`RESUME_MENU_ANSWER`] goes
/// into the transcript and the menu is returned for the screen to open (empty: its text `No saved
/// sessions found for this directory.`). `None` for every other command and argument, when the
/// run saves nothing, and when the list cannot be read: [`session_command`] then answers as
/// before (`/resume <id>`, `/continue` with one session or none, the unsaved run's text, the
/// store's error).
pub fn resume_menu_command(
    name: &str,
    argument: &str,
    chat: &mut Conversation,
    session: &ChatSession,
) -> Option<ResumeMenu> {
    if !argument.is_empty() || !matches!(name, "/resume" | "/continue") {
        return None;
    }
    let store = session.store.as_ref()?;
    let sessions = store
        .list_sessions(&session.working_directory, RESUME_MENU_LIMIT)
        .ok()?;
    if name == "/continue" && sessions.len() < 2 {
        return None;
    }
    let menu = resume_menu_of(&sessions, session)?;
    chat.notice(RESUME_MENU_ANSWER, false);
    Some(menu)
}

/// What a key did to the open `/resume` menu ([`resume_menu_key`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResumeMenuKey {
    /// The status text: `Selection cancelled.`, `Selection filter cleared.`, `No matching item
    /// to select.`, `Selected <name>.`.
    pub status: Option<String>,
    /// Enter chose a session: the command to run as if typed (`/resume <id>`).
    pub command: Option<String>,
}

/// The keys of the open `/resume` menu (`handleSelectionKey`, `zc_tui::app_selection_keyboard`):
/// Up and Down choose (the rows stop at both ends, the window follows past the fifth), a
/// printable key filters, Backspace and Ctrl+U edit and clear the filter, Enter closes the menu
/// and returns the chosen row's command (none while no row is left), Escape closes it and leaves
/// the conversation as it was; every other key does nothing. `None` while no menu is open.
pub fn resume_menu_key(ui: &mut Ui, key: &KeyEvent) -> Option<ResumeMenuKey> {
    let ResumeMenu { state, current } = ui.resume_menu.take()?;
    let mut open = Some(state);
    let (mut status, mut command) = (None, None);
    handle_selection_key(
        &chat_approval::tui_key(key),
        &mut open,
        &mut |text| status = Some(text),
        &mut |line, _| command = Some(line),
        None,
    );
    ui.resume_menu = open.map(|state| ResumeMenu { state, current });
    Some(ResumeMenuKey { status, command })
}

/// The prefix of a subagent's child session id (`sess_subagent_<agentId>`,
/// `ScreenStore::child_session_id`).
const CHILD_SESSION_PREFIX: &str = "sess_subagent_";

/// The subagent type an Agent call without `subagent_type` starts (the tool's default).
const DEFAULT_SUBAGENT_TYPE: &str = "general-purpose";

/// The subagents of the reopened session `parent` (BRIEF-19, the original's directory of a
/// resumed session: `Ended (1)`, its item `Inspect notes` / `general-purpose \u{b7} completed`):
/// every saved child session of the parent (`ScreenStore::child_sessions`, oldest first), named
/// by the restored Agent call whose result carries its agent id (description and type), its
/// state from the child's last outcome (completed, error: failed, interrupted: cancelled, none:
/// lost).
fn saved_subagents(chat: &Conversation, session: &ChatSession, parent: &str) -> Vec<SubagentRow> {
    let Some(store) = &session.store else {
        return Vec::new();
    };
    let Ok(children) = store.child_sessions(parent) else {
        return Vec::new();
    };
    let calls: Vec<&crate::chat_parts::ToolCall> = chat
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Reply(reply) => Some(reply.parts.parts.iter()),
            _ => None,
        })
        .flatten()
        .filter_map(|part| match &part.kind {
            PartKind::Tool(call) if call.view.tool_name == "Agent" => Some(call.as_ref()),
            _ => None,
        })
        .collect();
    children
        .iter()
        .filter_map(|info| {
            let agent_id = info.id.strip_prefix(CHILD_SESSION_PREFIX)?;
            let call = calls.iter().find(|call| {
                call.result
                    .as_ref()
                    .is_some_and(|result| result.content.contains(agent_id))
            });
            let field = |name: &str| {
                call.and_then(|call| call.input[name].as_str())
                    .map(str::to_string)
            };
            Some(SubagentRow {
                agent_id: agent_id.to_string(),
                agent_type: field("subagent_type")
                    .unwrap_or_else(|| DEFAULT_SUBAGENT_TYPE.to_string()),
                description: field("description").unwrap_or_else(|| info.title.clone()),
                status: match info.last_outcome {
                    Some(SessionLastOutcome::Completed) => SubagentRowStatus::Completed,
                    Some(SessionLastOutcome::Error) => SubagentRowStatus::Failed,
                    Some(SessionLastOutcome::Interrupted) => SubagentRowStatus::Cancelled,
                    None => SubagentRowStatus::Lost,
                },
            })
        })
        .collect()
}

/// What a key did while a subagent's view is open ([`child_view_key`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildViewKey {
    /// Escape: the view closed; the main view is as it was.
    Closed,
    /// The view took it: a scroll key, the sidebar switch (F4), or a key it drops (typed text,
    /// Enter, every other key; Ctrl+C and Ctrl+Y, which copy the original's selection: the
    /// screen draws no selection of its own, so nothing is copied and nothing quits).
    Taken,
    /// F2, the screen's mouse switch: the screen does it.
    MouseSwitch,
}

/// The keys of the open child view (BRIEF-19, app-keyboard.ts `readOnlyView`, checked before
/// the approval panel's): Escape returns; up, down, page up, page down, home and end scroll the
/// view; the sidebar switch works; every other key is taken and dropped. `None` while no view is
/// open.
pub fn child_view_key(ui: &mut Ui, key: &KeyEvent) -> Option<ChildViewKey> {
    let view = ui.child_view.as_mut()?;
    Some(match key.code {
        KeyCode::Esc => {
            ui.child_view = None;
            ChildViewKey::Closed
        }
        KeyCode::F(2) => ChildViewKey::MouseSwitch,
        KeyCode::F(4) => {
            ui.sidebar = !ui.sidebar;
            ChildViewKey::Taken
        }
        _ => {
            view.scroll.handle_key(key);
            ChildViewKey::Taken
        }
    })
}

/// Opens the read-only view of the subagent `agent_id` (a click on it in the sidebar, `/agents
/// N`). An ended child the screen has no transcript of (a reopened session's) is loaded from the
/// store: its saved turns restored as a reopened session's, its saved answer included (the
/// original shows none under a model that does not stream: the coordinator's accepted
/// deviation). A failed load shows its error and the Retry row.
pub fn open_child_view(
    chat: &mut Conversation,
    session: &ChatSession,
    ui: &mut Ui,
    agent_id: &str,
) {
    let mut view = ChildView::new(agent_id);
    view.error = load_child_transcript(chat, session, agent_id).err();
    ui.child_view = Some(view);
}

fn load_child_transcript(
    chat: &mut Conversation,
    session: &ChatSession,
    agent_id: &str,
) -> Result<(), String> {
    // A running child's rows come from its relay (its prompt may still be on the way).
    let ended = chat
        .subagents
        .iter()
        .any(|row| row.agent_id == agent_id && row.status != SubagentRowStatus::Running);
    if chat.child_transcripts.contains_key(agent_id) || !ended {
        return Ok(());
    }
    let Some(store) = &session.store else {
        return Ok(());
    };
    let loaded = store.load(&ScreenStore::child_session_id(agent_id))?;
    let tools = ChatTools::new(session.clone());
    let mut child = Conversation::new(chat.model.clone(), None);
    child.restore(&loaded.items, &loaded.compactions, |call| {
        tools.new_call(call)
    });
    crate::chat_state::show_child_results(&mut child);
    chat.child_transcripts.insert(agent_id.to_string(), child);
    Ok(())
}

/// Does what a click on `target` ([`click_target`]) does.
pub fn apply_click_target(
    target: ClickTarget,
    chat: &mut Conversation,
    session: &ChatSession,
    ui: &mut Ui,
) {
    match target {
        ClickTarget::Subagent(agent_id) => open_child_view(chat, session, ui, &agent_id),
        ClickTarget::EndedToggle => ui.subagents_ended_open = !ui.subagents_ended_open,
        // The runtime path's own state (`App::runtime_subagent_click`).
        ClickTarget::RuntimeSection(_) | ClickTarget::RuntimeView(_) => {}
        ClickTarget::Back | ClickTarget::PendingMain => ui.child_view = None,
        ClickTarget::Retry => {
            if let Some(agent_id) = ui.child_view.as_ref().map(|view| view.agent_id.clone()) {
                open_child_view(chat, session, ui, &agent_id);
            }
        }
    }
}

/// The first line of the `/agents` list.
pub const AGENTS_LIST_HEADING: &str = "Subagents of this session (running first):";

/// The last line of the `/agents` list.
pub const AGENTS_LIST_HINT: &str = "/agents N opens one read-only; esc returns.";

/// `/agents` and `/agents N` (BRIEF-19, the coordinator's answer 3: the keyboard route to the
/// child view, which the original opens by a mouse click only): the session's subagents in the
/// sidebar's order (running, then ended) with numbers, or the view of number `N`. `Some(text)`
/// is the answer for the transcript; `None` when a view opened.
pub fn agents_command(
    argument: &str,
    chat: &mut Conversation,
    session: &ChatSession,
    ui: &mut Ui,
) -> Option<String> {
    let order: Vec<SubagentRow> = subagent_order(chat).into_iter().cloned().collect();
    if argument.is_empty() {
        if order.is_empty() {
            return Some(default_tui_copy().sidebar.subagents.empty.to_string());
        }
        let mut text = AGENTS_LIST_HEADING.to_string();
        for (index, row) in order.iter().enumerate() {
            text.push_str(&format!(
                "\n  {}. {} ({}, {})",
                index + 1,
                row.description,
                row.agent_type,
                subagent_status_label(row.status)
            ));
        }
        text.push('\n');
        text.push_str(AGENTS_LIST_HINT);
        return Some(text);
    }
    let chosen = argument
        .parse::<usize>()
        .ok()
        .and_then(|number| number.checked_sub(1))
        .and_then(|index| order.get(index));
    match chosen {
        Some(row) => {
            open_child_view(chat, session, ui, &row.agent_id);
            None
        }
        None => Some(format!("No subagent {argument}: /agents lists them.")),
    }
}

/// `/mcp [list|status|connect <server>|disconnect <server>]` (R26 item 5; cli command-center
/// handlers/mcp.ts): the answer of the session's servers with the original's texts, or `MCP is
/// not available in this client.` for a session without MCP. `connect` waits until the server
/// answered or failed: the screen calls this on a thread of its own.
pub fn mcp_command(session: &ChatSession, args: &str) -> String {
    match &session.mcp {
        Some(mcp) => mcp.command(args),
        None => chat_mcp::MCP_NOT_AVAILABLE.to_string(),
    }
}

/// A key while the question about a workspace-declared MCP server is open (R26 item 4, decision
/// O2): `None` when no question is open (the key is not its); `Some(None)` when the key only
/// moved the selection (or did nothing); `Some(Some(notice))` when it answered the first
/// question (`choice` goes back to "Do not start" for the next one). Start once and always
/// start connect the server on a thread; its tools come with the next turn.
pub fn mcp_question_key(
    session: &ChatSession,
    key: &KeyEvent,
    choice: &mut usize,
) -> Option<Option<String>> {
    let question = session.mcp_questions().into_iter().next()?;
    let Some(answer) = chat_approval::mcp_question_key(key, choice) else {
        return Some(None);
    };
    *choice = chat_approval::MCP_QUESTION_DEFAULT;
    Some(Some(session.answer_mcp(&question.name, answer)))
}

/// The mode keys outside a tool approval: Shift+Tab cycles the permission mode
/// (`isModeSwitchKey`: plan, build, guarded, yolo) and F5 toggles yolo (THE USER'S ORDER:
/// guarded mode); both remember the project's mode. Returns the status to flash, which names the
/// mode with the screen's label (`yolo` for guarded, `Unrestricted` for the original's yolo), or
/// `None` for any other key. The screen gives them this before the MCP server question
/// (BRIEF-16: switching into yolo or Unrestricted while a question waits answers it, see
/// [`ChatSession::start_unasked_mcp`]).
pub fn mode_key(session: &ChatSession, key: &KeyEvent) -> Option<String> {
    match key.code {
        KeyCode::BackTab => {
            let mut set_mode = |mode: CollaborationMode| {
                session.set_mode(mode);
                session.remember_project_mode();
                Ok(TuiSetModeResult {
                    mode,
                    response: Some(format!("Mode switched to {}.", screen_mode_label(mode))),
                })
            };
            let (_, status) = switch_tui_mode(session.tui_mode(), Some(&mut set_mode));
            Some(status)
        }
        KeyCode::F(5) => {
            let status = session.set_yolo(None);
            session.remember_project_mode();
            Some(status)
        }
        _ => None,
    }
}

/// `/rewind` or `/fork` while the run saves nothing (the screen's own text, one line):
/// checkpoints live beside the session database.
pub const CHECKPOINTS_NEED_SAVE: &str = "Checkpoints are kept only for saved sessions: /rewind and /fork are not available with --no-save or POLYBIUS_SAVE=off.";

/// `/rewind` or `/fork` while a turn runs (the screen's own text; the original's terminal
/// interface would queue the line as input for the running turn).
pub const CHECKPOINTS_WAIT_FOR_TURN: &str =
    "/rewind and /fork wait for the running turn: press Esc to stop it, or wait for its end.";

/// `/rewind <scope> <message id>` and `/rewind cascade ...` (the original's conversation
/// rewinds; the screen's own text: not ported, lanes/t3/STATUS.md).
pub const MESSAGE_REWIND_NOT_PORTED: &str = "Rewinding the conversation to a message is not available on this screen; /rewind <checkpoint id> or /rewind latest restores workspace files.";

/// The selection `buildCheckpointSelection` builds for bare `/rewind` and `/fork`
/// (command-center/selections.ts), as a notice (the selection panel is not ported): its title
/// and prompt, then per checkpoint the primary line (the prompt's preview, else `message <short
/// id>`), the short id with the meta (`1 file | <time>`), and the command to type; the
/// selection's empty text when there is none.
pub fn checkpoint_list_text(fork: bool, checkpoints: &[chat_store::CheckpointSummary]) -> String {
    if checkpoints.is_empty() {
        return "No workspace checkpoints are available yet.".to_string();
    }
    let (action, title, verb) = if fork {
        ("fork", "Fork From Checkpoint", "fork from")
    } else {
        ("rewind", "Rewind To Checkpoint", "rewind to")
    };
    let mut text = format!("{title}\nChoose a checkpoint to {verb}.");
    for checkpoint in checkpoints {
        let files = match checkpoint.file_count {
            None => "unknown files".to_string(),
            Some(1) => "1 file".to_string(),
            Some(count) => format!("{count} files"),
        };
        let primary = checkpoint
            .preview
            .clone()
            .unwrap_or_else(|| format!("message {}", chat_store::short_id(&checkpoint.message_id)));
        text.push_str(&format!(
            "\n{primary}\n  {} | {files} | {}\n  /{action} {}",
            chat_store::short_id(&checkpoint.checkpoint_id),
            chat_store::format_time(checkpoint.created_at),
            checkpoint.checkpoint_id
        ));
    }
    text
}

/// What `/rewind <args>` asks for (`parseRewindCommand`, runtime/helpers/commands.ts, on the
/// arguments the terminal interface hands on).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewindRequest {
    /// `status`, `help`, `-h`: `formatRewindStatus`.
    Status,
    /// `fork [<id> | latest]`: the runtime's fork (the session stays).
    Fork(Option<String>),
    /// `<scope> <message id>` or `cascade <scope> <message id>`: a conversation rewind (not
    /// ported).
    Message,
    /// `latest` (`None`) or a checkpoint id: the workspace rewind.
    Apply(Option<String>),
}

/// `parseRewindCommand` for `/rewind <args>` with non-empty `args` (bare `/rewind` lists).
pub fn parse_rewind_args(args: &str) -> RewindRequest {
    let args = args.trim_matches(zc_json::number::is_js_whitespace);
    let fork_target = |rest: &str| {
        let rest = rest.trim_matches(zc_json::number::is_js_whitespace);
        (!rest.is_empty() && rest != "latest").then(|| rest.to_string())
    };
    let is_message_rewind = |rest: &str| {
        let words: Vec<&str> = rest
            .split(zc_json::number::is_js_whitespace)
            .filter(|word| !word.is_empty())
            .collect();
        words.len() == 2
            && matches!(
                words[0],
                "conversation" | "message" | "code" | "workspace" | "both"
            )
    };
    if args.is_empty() || matches!(args, "status" | "help" | "-h") {
        return RewindRequest::Status;
    }
    if args == "fork" {
        return RewindRequest::Fork(None);
    }
    if let Some(rest) = args.strip_prefix("fork ") {
        return RewindRequest::Fork(fork_target(rest));
    }
    if let Some(rest) = args.strip_prefix("cascade ")
        && is_message_rewind(rest.trim_matches(zc_json::number::is_js_whitespace))
    {
        return RewindRequest::Message;
    }
    if is_message_rewind(args) {
        return RewindRequest::Message;
    }
    if args == "latest" {
        return RewindRequest::Apply(None);
    }
    RewindRequest::Apply(Some(args.to_string()))
}

/// The rewind commands (R22; command-center/create.ts, runtime/methods/rewind.ts): bare
/// `/rewind` and `/fork` list the session's checkpoints (newest first, at most 50);
/// `/rewind <args>` runs as the original's control turn (`begin_turn`, the rewind, the turn's
/// end; no model call) and answers with the store's text: the files of the checkpoint go back
/// to their state before the call, a file changed after the checkpoint is refused and named
/// (D9.3), and the rewind notice the store saved joins the conversation so that the next
/// request carries it; `/fork <id | latest>` forks a new session from the checkpoint and
/// switches the screen to it (`forkApp`: the store's answer, then `Switched to forked session
/// <id>.`). Not while a turn runs; not with saving off. Answers go into the transcript.
/// Returns false for any other command.
pub fn checkpoint_command(
    name: &str,
    argument: &str,
    chat: &mut Conversation,
    session: &mut ChatSession,
) -> bool {
    if name != "/rewind" && name != "/fork" {
        return false;
    }
    let Some(store) = session.store.clone() else {
        chat.notice(CHECKPOINTS_NEED_SAVE, true);
        return true;
    };
    if chat.is_streaming() {
        chat.notice(CHECKPOINTS_WAIT_FOR_TURN, true);
        return true;
    }
    let argument = argument.trim_matches(zc_json::number::is_js_whitespace);
    if argument.is_empty() {
        let list = store.list_checkpoints(&session.session_id, 50);
        chat.notice(checkpoint_list_text(name == "/fork", &list), false);
        return true;
    }
    let model = chat.model.clone().unwrap_or_default();
    let facts = session.facts(&model, ChatTools::new(session.clone()).names());
    if name == "/fork" {
        let target = (argument != "latest").then_some(argument);
        match store.fork_from_checkpoint(&facts, target) {
            Ok(answer) => {
                let text = format!(
                    "{}\nSwitched to forked session {}.",
                    answer.text, answer.session_id
                );
                match store.load(&answer.session_id) {
                    Ok(loaded) => {
                        session.stop_background_tasks();
                        reopen_session(chat, session, &loaded);
                        chat.notice(text, false);
                    }
                    Err(error) => chat.notice(format!("{}\n{error}", answer.text), true),
                }
            }
            Err(text) => chat.notice(text, true),
        }
        return true;
    }
    let request = parse_rewind_args(argument);
    if request == RewindRequest::Message {
        chat.notice(MESSAGE_REWIND_NOT_PORTED, true);
        return true;
    }
    // The control turn (`executeRewindCommand`): its own turn in the session, no model call.
    let mut recorder = store.begin_turn(&session.session_id);
    // R24: a rewind hands back the notice it saved (Some only when it rewound).
    let mut notice: Option<String> = None;
    let answer =
        match &request {
            RewindRequest::Status => Ok(store.rewind_status(&session.session_id)),
            RewindRequest::Fork(target) => store
                .fork_from_checkpoint(&facts, target.as_deref())
                .map(|answer| answer.text),
            RewindRequest::Apply(target) => recorder
                .rewind_with_notice(&facts, target.as_deref())
                .map(|answer| {
                    notice = answer.notice;
                    answer.text
                }),
            // Answered above without a turn.
            RewindRequest::Message => Err(MESSAGE_REWIND_NOT_PORTED.to_string()),
        };
    let outcome = match &answer {
        Ok(_) => TurnOutcome::Completed,
        Err(text) => TurnOutcome::Failed(text.clone()),
    };
    let ended = recorder.turn_ended(outcome);
    match answer {
        Ok(text) => {
            if let Some(body) = notice {
                rewind_notice(chat, session, body);
            }
            chat.notice(text, false);
        }
        Err(text) => chat.notice(text, true),
    }
    if let Err(text) = ended {
        chat.notice(text, true);
    }
    true
}

/// The rewind notice the store has just saved, into the conversation (the model reads it with
/// the next request) and the reminder history, as a reopen restores it.
fn rewind_notice(chat: &mut Conversation, session: &ChatSession, body: String) {
    let reminder = ReminderPart {
        source: "rewind".to_string(),
        body,
    };
    let entry = reminder.history_entry();
    if chat.model_notice(reminder) {
        session.extend_reminder_history(vec![entry]);
    }
}

/// The automatic compaction setting at start (R27, R28): `--auto-compact` or
/// `POLYBIUS_AUTO_COMPACT` when given (not stored), else the project's stored setting (the
/// last `/autocompact VALUE` there while saving), else 95.
pub fn apply_start_auto_compact(
    chat: &mut Conversation,
    session: &ChatSession,
    options: &ChatOptions,
) {
    let setting = options
        .auto_compact
        .or_else(|| {
            session
                .store
                .as_ref()
                .and_then(|store| store.project_auto_compact(&session.working_directory))
        })
        .unwrap_or(AUTO_COMPACT_DEFAULT);
    chat.auto_compact = Some(setting);
    session.set_auto_compact(setting);
}

/// `/autocompact [75|80|90|95|off]` (R27, the screen's own command; the user's order replaces
/// the original's threshold formula): bare, the setting, the window, the threshold and the
/// context in use; with a value, the new setting and its threshold in one line. A value that is
/// none of these is an error with lane t2's text. While the screen saves, the setting is stored
/// for the project (R28; a failed write is the store's error, the setting holds for the run);
/// without saving it lasts for this run and the answer says so. New and reopened sessions and
/// subagents keep it.
pub fn auto_compact_command(
    argument: &str,
    chat: &mut Conversation,
    session: &ChatSession,
) -> Result<String, String> {
    session.set_server_context_window(chat.server_context_window());
    let window = session.context_window();
    let full = chat_compact::context_full_limit(window);
    if !argument.trim().is_empty() {
        let setting = chat_compact::parse_auto_compact(argument)?;
        chat.auto_compact = Some(setting);
        session.set_auto_compact(setting);
        let stored = match &session.store {
            Some(store) if store.saving() => {
                store.save_project_auto_compact(&session.working_directory, setting)?;
                ""
            }
            _ => " Kept for this run.",
        };
        let label = chat_compact::auto_compact_label(setting);
        return Ok(match session.compaction().auto_threshold() {
            Some(threshold) => format!(
                "Automatic compaction at {label}: from {} tokens of the {}-token window.{stored}",
                grouped(threshold),
                grouped(window)
            ),
            None => format!(
                "Automatic compaction is off: a context of {} of {} tokens stops the request; /compact still works.{stored}",
                grouped(full),
                grouped(window)
            ),
        });
    }
    let setting = session.auto_compact();
    let label = chat_compact::auto_compact_label(setting);
    let used = chat.context_tokens().map_or_else(
        || "none measured yet".to_string(),
        |tokens| format!("{} tokens", grouped(tokens)),
    );
    Ok(match session.compaction().auto_threshold() {
        Some(threshold) => format!(
            "Automatic compaction: {label} of the {}-token window, at {} tokens. Context in use: {used}. /autocompact 75|80|90|95|off changes it.",
            grouped(window),
            grouped(threshold)
        ),
        None => format!(
            "Automatic compaction: off. Window {} tokens; a context of {} tokens stops the request. Context in use: {used}. /autocompact 75|80|90|95|off changes it.",
            grouped(window),
            grouped(full)
        ),
    })
}

/// `204800` as `204,800`.
fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `/permissions [remove <tool>]` (the screen's own command: the original's terminal program
/// has none for a project's rules): lists the tools "Always allow in this project" granted (the
/// stored ones when the screen saves), or takes one back (`ChatSession::remove_project_grant`).
pub fn permissions_command(argument: &str, session: &ChatSession) -> String {
    let saving = session.store.is_some();
    let words: Vec<&str> = argument.split_whitespace().collect();
    match words.as_slice() {
        [] => {
            let grants = session.project_tool_grants();
            let mut text = if grants.is_empty() {
                "No tool is allowed in this project without asking.".to_string()
            } else {
                format!(
                    "Allowed in this project without asking (dangerous commands still ask): {}. \
                     /permissions remove <tool> takes one back.",
                    grants.join(", ")
                )
            };
            if !saving {
                text.push_str(" Saving is off: grants last for this run only.");
            }
            text
        }
        ["remove", tool] => match session.remove_project_grant(tool) {
            Ok(true) => format!("Removed {tool}: it asks again in this project."),
            Ok(false) => format!("{tool} is not allowed in this project."),
            Err(error) => format!("Could not remove {tool}: {error}"),
        },
        _ => "Usage: /permissions, or /permissions remove <tool>".to_string(),
    }
}

/// The line `/compact` answers when no model is selected (the screen's own: the summary request
/// needs one).
pub const COMPACT_NEEDS_A_MODEL: &str = "/compact needs a model: none is selected.";

/// A `/compact` command turn to run ([`begin_compact_command`] opened its entry).
#[derive(Debug, Clone, PartialEq)]
pub struct CompactCommand {
    /// The line as typed (the session row's title when it is the first input).
    pub line: String,
    /// The trimmed instructions.
    pub instructions: Option<String>,
    /// The messages the next request would carry: the prefix, then the conversation.
    pub messages: Vec<ModelMessage>,
    /// How many of `messages` are the prefix.
    pub prefix_len: usize,
}

/// `/compact [instructions]` and `/compress` while no turn runs (R23b; app-submit.ts
/// `submitIdleTurn` with a compact command): no message row, a running separator row with the
/// command (`compactCommandFromText`), and the command turn to run
/// (`chat_agent::run_compact_command`) over the history the next request would carry
/// (`prefix`, then the conversation). `None` for any other line.
pub fn begin_compact_command(
    line: &str,
    chat: &mut Conversation,
    prefix: &[ModelMessage],
) -> Option<CompactCommand> {
    let instructions = chat_compact::parse_compact_command(line)?;
    let command = compact_command_from_text(line).unwrap_or_else(|| "/compact".to_string());
    chat.begin_compaction(&command);
    let mut messages = prefix.to_vec();
    messages.extend(chat.history_messages());
    Some(CompactCommand {
        line: line.to_string(),
        instructions,
        messages,
        prefix_len: prefix.len(),
    })
}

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
fn home_system(
    options: &ChatOptions,
    home: Option<&Path>,
) -> Result<Option<chat_home::HomeFile>, String> {
    if !options.home_file || options.system.is_some() {
        return Ok(None);
    }
    match home {
        Some(home) => chat_home::load(home),
        None => Ok(None),
    }
}

/// R-CFG-5: what [`ScreenConfig::load`] reads for the screen started with `options` in
/// `working_directory`: the home, the environment, and the options the user typed (`--base-url`
/// and `--model` only when typed; `POLYBIUS_BASE_URL`, `POLYBIUS_MODEL`, `POLYBIUS_API_KEY` are
/// read by the configuration itself from `env`), with the bundled provider release.
///
/// `--yolo` is the screen's own switch on top of the start mode (the original has no such
/// option), so it is not given as a mode: as `--mode guarded` it would replace the files'
/// whole `permission` object (the original's replacement quirk) and turn the mode the switch
/// returns to into guarded.
pub fn screen_config_inputs(
    options: &ChatOptions,
    home: &str,
    working_directory: &str,
    env: Vec<(String, String)>,
) -> ScreenConfigInputs {
    ScreenConfigInputs {
        home: home.to_string(),
        working_directory: working_directory.to_string(),
        env,
        command_line: ScreenCommandLine {
            env_mode: options.typed.env_mode,
            mode: options.typed.mode,
            base_url: options.typed.base_url.clone(),
            model: options.typed.model.clone(),
        },
        builtin_release: None,
    }
}

/// What the screen reads from the machine at its start besides its options: the loaded
/// configuration and the parts that touch the user's home, given from outside so that a test
/// opens the same screen on a scratch home ([`open_screen`]).
pub struct ScreenInputs {
    /// The loaded configuration ([`ScreenConfig::load`] of [`screen_config_inputs`]).
    pub config: ScreenConfig,
    /// The home directory whose `CLAUDE.md` / `AGENTS.md` is the instruction file.
    pub home: Option<PathBuf>,
    /// The session's start directory.
    pub working_directory: String,
    /// Starts the built-in memory when the options and the configuration leave it on (the
    /// screen: `Memory::start`; a test: a scratch store or none).
    pub start_memory: Box<dyn FnOnce() -> Memory>,
    /// The skill port (the screen: the adapters' default skill roots; `None`: off).
    pub skills: Option<Arc<dyn SkillPort>>,
    /// The root of the agent profiles (`None`: the two built-in agents only).
    pub agent_storage_root: Option<PathBuf>,
    /// The environment the MCP servers inherit; their declarations are the configuration's
    /// (`None`: MCP off).
    pub mcp: Option<EnvRecord>,
    /// (lane t18 run 11) The root of the session's own files: the command output under
    /// `<root>/exec`, the temporary files under `<root>/tmp` and the subagent output under
    /// `<root>/agents` (`ChatSession::new_with_exec_options`). `None`: the screen's, derived
    /// from HOME (`<HOME>/.polybius/cli`, [`ChatSession::new`]); a test gives a scratch one.
    pub session_root: Option<PathBuf>,
}

/// The screen's state before its first draw ([`open_screen`]).
pub struct ScreenStart {
    /// The options with what the configuration decided (endpoint, model, start mode).
    pub options: ChatOptions,
    /// The conversation: the start notices, a reopened session.
    pub chat: Conversation,
    /// The session.
    pub session: ChatSession,
    /// The screen's state besides the conversation.
    pub ui: Ui,
    /// Where the instruction file came from.
    pub home_path: Option<PathBuf>,
    /// Ask the endpoint for its models (the screen's own endpoint only).
    pub list_models: bool,
    /// The loaded configuration (`/locale` saves through it).
    pub config: Arc<ScreenConfig>,
    /// The effective UI locale (`/locale` shows and switches it).
    pub locale: String,
}

/// Opens the screen's state from `options`, the machine's `inputs` and the start store (the
/// session database and the session `--resume` / `--continue` reopens): the instruction file,
/// the memory, the session with its skills, agent profiles, store, start mode, windows and
/// automatic compaction, the notices, the reopened conversation, the MCP servers.
pub fn open_screen(
    options: ChatOptions,
    inputs: ScreenInputs,
    start: StartStore,
    tx: &Sender<NetEvent>,
) -> ScreenStart {
    let ScreenInputs {
        config,
        home,
        working_directory,
        start_memory,
        skills,
        agent_storage_root,
        mcp,
        session_root,
    } = inputs;
    let config = Arc::new(config);
    let mut options = options;
    // R-CFG-6: the configuration's notices first, in order, then the screen's decisions on it.
    let mut start_notices: Vec<String> = config.notices().to_vec();
    let configured = configure_options(&mut options, &config);
    // R-CFG-9: the model requests' idle limit, proxy and trust roots.
    let (network, network_notice) = endpoint_network(&config);
    options.endpoint.network = network;
    start_notices.extend(network_notice);
    // R-CFG-10: `ui.theme` when `--theme` was not typed (`auto`: the screen's dark default);
    // the screen is English only, another effective locale is noted.
    if options.typed.theme.is_none() {
        options.light = config.config().ui.theme == UiThemePreference::Light;
    }
    let locale = effective_locale(config.config().ui.locale, options.typed.detected_locale);
    start_notices.extend(locale_notice(locale));
    let mut chat = Conversation::new(options.model.clone(), options.system.clone());
    match &configured {
        ConfiguredModel::Own => {}
        ConfiguredModel::Configured(model) => {
            chat.apply(NetEvent::Models(Ok(vec![model.clone()])));
        }
        ConfiguredModel::Refused { notice } => {
            start_notices.extend(notice.iter().cloned());
            chat.refusal = Some(chat_config::MODEL_CREATION_FAILED_MESSAGE.to_string());
        }
    }
    let mut home_path = None;
    match home_system(&options, home.as_deref()) {
        Ok(Some(file)) => {
            chat.system = Some(file.text);
            chat.system_label = Some(file.label);
            home_path = Some(file.path);
        }
        Ok(None) => {}
        Err(reason) => chat.notice(reason, true),
    }
    // The memory switch (BRIEF-20): off when a configuration file sets `features.memory` or
    // `memory.use` to false (a default never turns it off), with the configuration's notice.
    let memory = if !options.memory {
        Memory::off("turned off at start")
    } else if let Some(notice) = config.memory_off_notice() {
        start_notices.push(notice);
        Memory::off("turned off in the configuration")
    } else {
        start_memory()
    };
    // An older XKS-Memory store (SQLite, before 1.0.0) beside the one in use is left as it is;
    // the user is told once, as a row.
    start_notices.extend(memory.notice());
    // A saved session's first prompt gets a generated title from the screen's endpoint.
    // R-CFG-7: the configuration's permission object feeds the permission service.
    // R-CFG-8: the feature switches; R-CFG-9: WebFetch's timeout, proxy and trust roots;
    // R-CFG-11: the original's instruction files, read once as the original reads them.
    let features = session_features(&config);
    let session = match session_root {
        None => ChatSession::new(&working_directory),
        Some(root) => {
            let leaf = |name: &str| root.join(name).to_string_lossy().into_owned();
            let (output, temp) = (leaf("exec"), leaf("tmp"));
            ChatSession::new_with_exec_options(&working_directory, move || {
                zc_adapters::exec::NodeExecutionAdapterOptions {
                    output_root_dir: Some(output.clone()),
                    bash_output_temp_dir: Some(temp.clone()),
                    cwd_capture_dir: Some(temp.clone()),
                    ..crate::chat_tools_exec::screen_adapter_options()
                }
            })
        }
    };
    let mut session = session
        .with_memory(memory)
        .with_permission_config(permission_config(&config))
        .with_titles(TitleTransport::Turn)
        .with_features(features)
        .with_web_fetch_network(&config.config().network)
        .with_context_source(context_env(&config))
        .with_config(config.clone());
    // The skills of the user's home and the project (ZCodium's default skill roots), unless
    // the configuration turns skills off (no skill port: no Skill tool, no listing).
    if let Some(skills) = skills.filter(|_| features.skill) {
        session = session.with_skills(skills);
    }
    // BRIEF-17: the agent profiles of the user's storage root and the project.
    if let Some(root) = agent_storage_root {
        session = session.with_agent_profiles(root);
    }
    // BRIEF-23: a configured start's selection is the session's and the default for new
    // sessions (none on the screen's own endpoint or when the configuration cannot run).
    session.set_selection(session_selection(&options));
    session.set_default_selection(session.selection());
    if start.loaded.is_none() {
        for notice in &start_notices {
            chat.notice(notice.clone(), false);
        }
        for notice in session.agent_profile_notices() {
            chat.notice(notice, false);
        }
    }
    if let Some(store) = start.store {
        session = session.with_store(store);
    }
    if let Some(notice) = start.notice {
        chat.notice(notice, true);
    }
    apply_start_mode(&session, &options);
    // R23b: `--context-window` wins over the server's window (sidebar, meter, compaction).
    chat.context_window_option = options.context_window;
    session.set_context_window_option(options.context_window);
    apply_start_auto_compact(&mut chat, &session, &options);
    install_notice_wake(&session, tx);
    let tools = ChatTools::new(session.clone()).names();
    // `--resume` / `--continue`: the saved conversation, before the first draw.
    if let Some(loaded) = &start.loaded {
        let text = reopen_session(&mut chat, &mut session, loaded);
        // BRIEF-23: the stored selection, before the first frame.
        apply_pending_selection(&mut options, &mut chat, &session, &config);
        // The reopen replaced the conversation: the start notices follow its own.
        for notice in &start_notices {
            chat.notice(notice.clone(), false);
        }
        chat.notice(text, false);
    }
    // R26 item 1: the MCP servers of the user's file and the project's files (decision O1),
    // after a reopen so that they start once; they connect on their own threads and the
    // first request waits for them. R-T2-CFG-2: the declarations of the loaded configuration,
    // whose invalid ones are among its notices (shown above).
    if let Some(env) = mcp {
        for notice in session.start_mcp_from(config.clone(), env) {
            chat.notice(notice, false);
        }
    }
    // DEVIATION 2 (see the module text): `--resume` without an id opens the menu over the new
    // session's screen; Escape leaves that screen as it is.
    let start_menu = if options.resume_menu {
        resume_menu(&session).unwrap_or_else(|text| {
            chat.notice(text, true);
            None
        })
    } else {
        None
    };
    let ui = Ui {
        show_reasoning: options.thinking_shown,
        tools,
        instruction_files: sent_instruction_files(
            &chat,
            home_path.as_deref(),
            &session,
            config.home(),
        ),
        selection: selection_label(&options),
        resume_menu: start_menu,
        ..Ui::default()
    };
    let list_models = options.endpoint.lists_models();
    ScreenStart {
        options,
        chat,
        session,
        ui,
        home_path,
        list_models,
        config,
        locale: locale.to_string(),
    }
}

/// R-CFG-12: the storage root of the agent profiles, the original's `resolvePath(config.storage.
/// dir)` (`ScreenConfig::try_storage_dir`): `ZCODE_STORAGE_DIR`, a file's `storage.dir`, else
/// `~/.polybius`. `None` when that is a `~/` path and the process has no home (R-CFG-22): the
/// session then knows the built-in agents only.
pub fn agent_storage_root(config: &ScreenConfig) -> Option<PathBuf> {
    config.try_storage_dir().ok().map(PathBuf::from)
}

/// R-CFG-5 and R-CFG-22: the configuration of a start with `home` (`zc_libs::fsx::home_dir`:
/// `HOME`, else the passwd entry). Without any home it loads with
/// `ScreenConfig::load_without_home`: no file under a home is read, and the original's failure
/// text for the user file (`chat_config::NO_HOME_FAILURE`) is among its notices, which the screen
/// shows as dim rows at the start.
pub fn load_screen_config(
    options: &ChatOptions,
    home: Option<&str>,
    working_directory: &str,
    env: Vec<(String, String)>,
) -> ScreenConfig {
    let inputs = screen_config_inputs(options, home.unwrap_or_default(), working_directory, env);
    match home {
        Some(_) => ScreenConfig::load(&inputs),
        None => ScreenConfig::load_without_home(&inputs),
    }
}

/// R-CFG-8: the feature switches of the loaded configuration the session's tools follow
/// (`features.skill` and `skills.enabled` both, as the original's `createZCodeApp`).
pub fn session_features(config: &ScreenConfig) -> SessionFeatures {
    let runtime = config.config();
    SessionFeatures {
        subagent: runtime.features.subagent,
        skill: runtime.features.skill && runtime.skills.enabled,
    }
}

/// R-CFG-11: the environment the session's context source reads: the process's with the
/// configuration's home (none when the configuration was loaded without one), under which the
/// source finds the user's `.polybius/AGENTS.md`.
pub fn context_env(config: &ScreenConfig) -> EnvRecord {
    let mut env: EnvRecord = zc_shared::port_env::process_env();
    env.remove("HOME");
    env.remove("USERPROFILE");
    if !config.home().is_empty() {
        env.insert("HOME".to_string(), config.home().to_string());
    }
    env
}

/// R-CFG-9: the model requests' network settings of the loaded configuration: the stream idle
/// limit only when a file or a variable states `modelStream.idleTimeoutMs` (R-CFG-19:
/// `ScreenConfig::model_stream_idle_timeout_set`, so a stated 600,000 ms is applied while the
/// original's default of 600,000 ms is not: the screen had no idle limit before), the proxy
/// settings, and the extra trust roots of `network.caCertFile` (a file that cannot be read or
/// holds no certificate is a notice and is not used).
pub fn endpoint_network(config: &ScreenConfig) -> (EndpointNetwork, Option<String>) {
    let runtime = config.config();
    let idle = runtime.model_stream.idle_timeout_ms;
    let idle_timeout_ms = config
        .model_stream_idle_timeout_set()
        .then(|| u64::try_from(idle).ok())
        .flatten()
        .filter(|ms| *ms > 0);
    let network = &runtime.network;
    let (ca_certificates, notice) = match &network.ca_cert_file {
        None => (None, None),
        Some(path) => match std::fs::read(path)
            .map_err(|error| error.to_string())
            .and_then(|pem| {
                zc_net::tls::TlsConfig::new(Some(&pem))
                    .map(|_| pem)
                    .map_err(|error| error.to_string())
            }) {
            Ok(pem) => (Some(pem), None),
            Err(error) => (
                None,
                Some(format!(
                    "config: network.caCertFile {path} is not used: {error}"
                )),
            ),
        },
    };
    (
        EndpointNetwork {
            idle_timeout_ms,
            http_proxy: network.http_proxy.clone(),
            no_proxy: network.no_proxy.clone(),
            ca_certificates,
        },
        notice,
    )
}

/// What the loaded configuration decided about the screen's model ([`configure_options`]).
#[derive(Clone, Debug, PartialEq)]
pub enum ConfiguredModel {
    /// The screen's own endpoint (`--base-url`, `--model`, the variables, the build's default):
    /// asked for its models, as before the configuration was read.
    Own,
    /// A configured model: its id and declared window, shown as the endpoint's one listed model
    /// (a configured provider is never asked for a list, answer 6).
    Configured(ModelInfo),
    /// The configuration names models and none can run: every turn fails with
    /// `chat_config::MODEL_CREATION_FAILED_MESSAGE` before any request; `notice` names an API
    /// format the screen does not speak.
    Refused {
        /// `<provider>: <api type> is not spoken by this screen yet`.
        notice: Option<String>,
    },
}

/// R-CFG-5 and R-CFG-7: what the loaded configuration decides of the options. The start mode is
/// the configuration's (`--mode` and `POLYBIUS_MODE` are its last layers, the files below them;
/// the project's stored mode still comes before the files, `apply_start_mode`). The endpoint and
/// model: the screen's own endpoint as before for an override or no configured model; a
/// configured model's base URL, key, headers, reasoning rule and output budget (its window is
/// the listed model's, and `--context-window` / `--max-tokens` still win); a refusal when the
/// configuration cannot run or names a provider of another API format (the screen speaks chat
/// completions only).
pub fn configure_options(options: &mut ChatOptions, config: &ScreenConfig) -> ConfiguredModel {
    options.mode = config.permission_mode();
    match config.model() {
        ScreenModel::Override(endpoint) | ScreenModel::Default(endpoint) => {
            options.endpoint = Endpoint::new(&endpoint.base_url, endpoint.api_key.clone());
            options.model = endpoint.model_id.clone();
            ConfiguredModel::Own
        }
        ScreenModel::Configured { endpoint, .. }
            if endpoint.api_type != ProviderApiType::OpenaiChatCompletions =>
        {
            let api_type = serde_json::to_value(endpoint.api_type)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_default();
            options.endpoint = Endpoint::refused(chat_config::MODEL_CREATION_FAILED_MESSAGE);
            options.model = None;
            ConfiguredModel::Refused {
                notice: Some(format!(
                    "{}: {api_type} is not spoken by this screen yet",
                    endpoint.provider_id
                )),
            }
        }
        ScreenModel::Configured { endpoint, .. } => {
            options.endpoint = Endpoint::configured(endpoint);
            options.model = endpoint.model_id.clone();
            ConfiguredModel::Configured(ModelInfo {
                id: endpoint.model_id.clone().unwrap_or_default(),
                llama_cpp: false,
                context_window: endpoint.context_window,
            })
        }
        ScreenModel::Unusable { .. } => {
            options.endpoint = Endpoint::refused(chat_config::MODEL_CREATION_FAILED_MESSAGE);
            options.model = None;
            ConfiguredModel::Refused { notice: None }
        }
    }
}

/// R-CFG-7: the permission service's configuration from the loaded `permission` object, as the
/// original's `createZCodeApp` builds it.
pub fn permission_config(config: &ScreenConfig) -> PermissionConfig {
    let permission = &config.config().permission;
    PermissionConfig {
        allowed_tools: permission.allowed_tools.iter().cloned().collect(),
        disallowed_tools: permission.disallowed_tools.iter().cloned().collect(),
        auto_approve_high_risk: permission.auto_approve_high_risk,
        allow_medium_risk_in_auto_mode: permission.allow_medium_risk_in_auto,
    }
}

/// The spec of a turn the screen opens: the options' endpoint and sampling, the conversation's
/// live statistics switch, the network transport.
pub fn turn_spec(
    options: &ChatOptions,
    (turn, model, messages, tools): (u64, String, Vec<ModelMessage>, ChatTools),
    live_stats: bool,
    cancel: &CancelToken,
    tx: &Sender<NetEvent>,
) -> TurnSpec {
    TurnSpec {
        turn,
        endpoint: options.endpoint.clone(),
        model,
        sampling: options.sampling.clone(),
        live_stats,
        messages,
        tools,
        fetch: None,
        cancel: cancel.clone(),
        tx: tx.clone(),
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
fn open_start_store(
    options: &ChatOptions,
    config: &ScreenConfig,
    cwd: &str,
) -> Result<StartStore, String> {
    let mut start = StartStore::default();
    if !options.save {
        return Ok(start);
    }
    // R-T2-CFG-2: the database path of the loaded configuration.
    let home_known = zc_libs::fsx::home_dir().is_some();
    let opened = chat_store::configured_session_db_path(config, home_known)
        .and_then(|path| ScreenStore::open(&path));
    match opened {
        Ok(store) => {
            start.loaded = start_session(&store, options, cwd)?;
            start.store = Some(store);
        }
        Err(reason)
            if options.resume.is_some() || options.resume_menu || options.continue_session =>
        {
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
    // R-CFG-5: the one loaded configuration (never writes, no network), read before anything
    // else: the endpoint, the model and the start mode come from it unless an option names them.
    let working_directory = start_directory();
    // R-T2-HOME-1: the original's `os.homedir()` (HOME when not empty, else the passwd entry),
    // so that an unset HOME does not make the configuration look under `/`.
    let home = zc_libs::fsx::home_dir().map(|path| path.to_string_lossy().into_owned());
    let config = load_screen_config(
        &options,
        home.as_deref(),
        &working_directory,
        zc_shared::port_env::process_env(),
    );
    if options.check {
        let mut options = options;
        if let ConfiguredModel::Refused { notice } = configure_options(&mut options, &config) {
            let reasons: Vec<String> = config.notices().iter().cloned().chain(notice).collect();
            return Err(format!(
                "{}: {}",
                chat_config::MODEL_CREATION_FAILED_MESSAGE,
                reasons.join("; ")
            ));
        }
        let models = fetch_models(&options.endpoint)?;
        let system = match home_system(&options, chat_home::home_dir().as_deref()) {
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
    let start = open_start_store(&options, &config, &working_directory)?;
    let terminal = Terminal::open_with(&TerminalOptions {
        mouse: MouseMode::Click,
        focus_events: false,
        ..TerminalOptions::default()
    })
    .map_err(|err| format!("cannot open the terminal: {err}"))?;
    // The machine's parts of the start: the user's memory, skill roots, agent profiles and MCP
    // servers (a test gives scratch ones to `open_screen`). R-CFG-12: the profiles' storage root
    // is the configuration's `storage.dir` (`ZCODE_STORAGE_DIR`, the files, else `~/.polybius`).
    let agent_root = agent_storage_root(&config);
    let inputs = ScreenInputs {
        config,
        home: zc_libs::fsx::home_dir(),
        working_directory,
        start_memory: Box::new(Memory::start),
        skills: Some(Arc::new(zc_adapters::skills::index::NodeSkillAdapter::new(
            zc_adapters::skills::index::NodeSkillAdapterOptions::default(),
        ))),
        agent_storage_root: agent_root,
        mcp: Some(zc_shared::port_env::process_env()),
        session_root: None,
    };
    let (tx, rx) = mailbox();
    let opened = open_screen(options, inputs, start, &tx);
    let list_models = opened.list_models;
    let mut app = App::new(opened, terminal, (tx, rx));
    if list_models {
        spawn_models(app.options.endpoint.clone(), app.tx.clone());
    }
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
    history: InputHistory,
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
    /// The loaded configuration (`/locale` saves through it).
    config: Arc<ScreenConfig>,
    /// The effective UI locale (`/locale`).
    locale: String,
    /// Tool calls waiting for the user's decision; the first one is the panel.
    approvals: Vec<ApprovalPrompt>,
    /// The requester's status text while the queue is not empty.
    approval_status: Option<String>,
    /// A completion notice was queued or a turn ended: look for notices to deliver once no
    /// turn runs (R14).
    notice_due: bool,
    /// (lane t18 run 13) The screen turn of a turn the runtime started by itself, and when it
    /// opened ([`App::runtime_own_turn`]).
    own_turn: Option<(u64, Instant)>,
    /// How the turn that just ended ended (the queue's next step, `queue_after_turn`).
    turn_end: Option<TurnEnd>,
    /// The input box shows the busy placeholder (`Type to queue input`).
    busy_placeholder: bool,
    /// The ledger rows of the queued prompts, in the order of `ui.queued` (R20 item 9).
    queue_tickets: Vec<Option<QueuedTicket>>,
    /// When the sidebar's MCP section was last taken from the servers (R26 item 6).
    mcp_polled: Option<Instant>,
    /// The selected answer of the open MCP server question (R26 item 4).
    mcp_choice: usize,
    /// The ported runtime of the session and the reducer's view of it, built at the first
    /// prompt turn while `--runtime` is on (lane t18); `None` otherwise.
    runtime: Option<(
        crate::chat_runtime::ChatRuntime,
        crate::chat_runtime_events::RuntimeView,
    )>,
    /// (run 17) The permission mode and plan flag the screen and the runtime last agreed on
    /// ([`App::sync_runtime_mode`]).
    runtime_mode: Option<(CollaborationMode, bool)>,
    /// (lane t18 run 15) The subagents of the runtime's session: the port of the original's
    /// `useSubagents`; `None` without a runtime or while saving is off.
    subagents: Option<zc_tui::app_subagents::Subagents>,
    /// (lane t18 run 3) Prompts the runtime's admission queued during a runtime turn. The
    /// original's runtime clears its queue at the turn's end and runs none of them
    /// (lanes/t18/queue_probe.ts); the screen keeps them as path A does and submits them as
    /// the next turns ([`crate::chat_runtime::held_after_turn`]).
    runtime_held: Vec<String>,
    dirty: bool,
}

/// How often the sidebar's MCP section is taken again. A DELIBERATE DIFFERENCE from the
/// original's 5,000 ms (app-mcp-status.ts): the screen asks its own servers in memory, so a
/// server that finished connecting shows within a second.
const MCP_POLL: Duration = Duration::from_millis(1_000);

impl App {
    fn new(
        opened: ScreenStart,
        terminal: Terminal,
        (tx, rx): (Sender<NetEvent>, Mailbox<NetEvent>),
    ) -> App {
        let ScreenStart {
            options,
            chat,
            session,
            ui,
            home_path,
            list_models: _,
            config,
            locale,
        } = opened;
        let theme = if options.light {
            Theme::light()
        } else {
            Theme::dark()
        };
        let composer = TextArea::new()
            .with_styles(TextAreaStyles::from_theme(&theme))
            .with_placeholder("Type a prompt");
        App {
            options,
            terminal,
            theme,
            chat,
            composer,
            scroll: ScrollState::following(),
            ui,
            tx,
            rx,
            cancel: None,
            history: InputHistory::new(session.store.clone(), &session.working_directory),
            started: Instant::now(),
            flash_until: None,
            turn_started: None,
            transcript_rect: None,
            glow_source: (0, false, 0),
            glow_pending: VecDeque::new(),
            suggest_text: String::new(),
            session,
            home_path,
            config,
            locale,
            approvals: Vec::new(),
            approval_status: None,
            notice_due: false,
            own_turn: None,
            turn_end: None,
            busy_placeholder: false,
            queue_tickets: Vec::new(),
            mcp_polled: None,
            mcp_choice: chat_approval::MCP_QUESTION_DEFAULT,
            runtime: None,
            runtime_mode: None,
            subagents: None,
            runtime_held: Vec::new(),
            dirty: true,
        }
    }

    fn run(&mut self) -> Result<String, String> {
        loop {
            while let Some(event) = self.rx.try_recv() {
                match event {
                    NetEvent::Approval { event, .. } => {
                        self.approval_event(event);
                        self.dirty = true;
                    }
                    NetEvent::TaskNotice => self.notice_due = true,
                    // A runtime turn's session event (only sent while `--runtime` is on).
                    NetEvent::Session { turn, event } => {
                        if let Some((_, view)) = &mut self.runtime {
                            self.dirty |= view.apply(&mut self.chat, turn, &event);
                            // The queue panel shows the runtime's pending inputs; after its
                            // turn the prompts the screen holds (`runtime_held`).
                            let mut queued = view.queued_texts();
                            if queued.is_empty() {
                                queued = self.runtime_held.clone();
                            }
                            if queued != self.ui.queued {
                                self.ui.queued = queued;
                                self.dirty = true;
                            }
                        }
                    }
                    NetEvent::RuntimeInput { text, outcome, .. } => {
                        self.runtime_input(text, outcome);
                    }
                    NetEvent::RuntimeOwnTurn { event } => self.runtime_own_turn(*event),
                    NetEvent::RuntimeSessionEvent { event } => {
                        if let Some(subagents) = &mut self.subagents {
                            subagents.on_event(&event);
                            self.dirty |= subagents.selected().is_some();
                        }
                    }
                    NetEvent::SubagentRead(result) => {
                        if let Some(subagents) = &mut self.subagents {
                            subagents.settle(*result);
                            self.dirty = true;
                        }
                    }
                    other => {
                        // Notices queued while the turn ran and not taken by its requests are
                        // delivered after its end; the queue takes its next step.
                        if let NetEvent::Ended { end, .. }
                        | NetEvent::Compaction(CompactionEvent::Ended { end, .. }) = &other
                        {
                            self.notice_due = true;
                            self.turn_end = Some(end.clone());
                        }
                        self.dirty |= self.chat.apply(other);
                        // R27's guard handed the turn's prompt back: into the input box, in
                        // front of what was typed meanwhile.
                        if let Some(prompt) = self.chat.returned_prompt.take() {
                            let typed = self.composer.text();
                            let text = if typed.is_empty() {
                                prompt
                            } else {
                                format!("{prompt}\n{typed}")
                            };
                            self.composer.set_text(&text);
                            self.composer.move_buffer_end(false);
                            self.history.reset();
                        }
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
                if let Some(end) = self.turn_end.take()
                    && self.after_turn(&end)? == Flow::Quit
                {
                    break;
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
            // An opened subagent's transcript is shown as soon as it is read.
            let loading = self.subagents.as_ref().is_some_and(|s| s.loading());
            let animated = self.chat.is_streaming() || self.flash_until.is_some() || loading;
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
        // BRIEF-16: yolo and Unrestricted ask nothing; a waiting workspace server starts as
        // "start once" with a dim notice, before the draw shows its question.
        let unasked = self.session.start_unasked_mcp();
        if !unasked.is_empty() {
            for text in unasked {
                self.chat.notice(text, false);
            }
            self.mcp_choice = chat_approval::MCP_QUESTION_DEFAULT;
            self.mcp_polled = None;
            self.follow_tail();
            self.dirty = true;
        }
        // (run 14 item 3) An MCP server's authorization address, also while a turn runs.
        let addresses = self
            .session
            .mcp
            .as_ref()
            .map(|mcp| mcp.take_notices())
            .unwrap_or_default();
        for text in addresses {
            self.chat.notice_before_turn(text);
            self.follow_tail();
            self.dirty = true;
        }
        // R26 item 6: the MCP section follows the servers' states.
        if self.mcp_polled.is_none_or(|at| at.elapsed() >= MCP_POLL) {
            self.mcp_polled = Some(Instant::now());
            let lines = self
                .session
                .mcp
                .as_ref()
                .map(|mcp| mcp.sidebar_lines())
                .unwrap_or_default();
            if lines != self.ui.mcp {
                self.ui.mcp = lines;
                self.dirty = true;
            }
        }
    }

    fn flash(&mut self, text: impl Into<String>) {
        self.ui.flash = Some(text.into());
        self.flash_until = Some(Instant::now() + Duration::from_secs(3));
    }

    /// (lane t18 run 15) The controller of the subagents of the runtime just built: it reads
    /// through the port of the original's observation, each read on a thread of its own that
    /// posts what it returned into the mailbox.
    fn start_subagents(&mut self) {
        use zc_tui::app_subagents::{SubagentRead, Subagents, SubagentsOptions};
        self.subagents = None;
        let Some((runtime, _)) = &self.runtime else {
            return;
        };
        let Some(observation) = runtime.subagent_observation() else {
            return;
        };
        runtime.forward_session_events(self.tx.clone());
        let session_id = runtime.session_id().to_string();
        let transcripts = observation.clone();
        let tx = self.tx.clone();
        let mut subagents = Subagents::new(
            SubagentsOptions {
                get_main_session_id: Arc::new(move || Some(session_id.clone())),
                read_subagents: Some(Arc::new(move |input| {
                    observation
                        .read_subagents(input.ended_cursor.as_deref(), input.ended_limit)
                        .map_err(|error| error.to_string())
                })),
                read_subagent_transcript: Some(Arc::new(move |child: &str| {
                    let snapshot = transcripts
                        .read_subagent_transcript(child)
                        .map_err(|error| error.to_string())?;
                    // The two packages declare the same shape.
                    serde_json::to_value(snapshot)
                        .and_then(serde_json::from_value)
                        .map_err(|error| error.to_string())
                })),
                workspace_directory: Some(self.session.working_directory.clone()),
            },
            Arc::new(move |read: SubagentRead| {
                let tx = tx.clone();
                drop(zc_rt::registry::spawn(
                    "polybius-subagent-read",
                    move || {
                        let _ = tx.send(NetEvent::SubagentRead(Box::new(read())));
                    },
                ));
            }),
        );
        subagents.sync_main_session();
        self.subagents = Some(subagents);
    }

    /// (lane t18 run 15) What this frame draws of the runtime's subagents: the port's section
    /// and view, the view's body wrapped to the text width.
    fn sync_subagents(&mut self, cols: u16, rows: u16) {
        use crate::chat_view::{
            RuntimeSubagentView, RuntimeSubagents, palette_role, subagent_transcript_lines,
        };
        use zc_term::wrap::{Line, Span, wrap};
        use zc_tui::app_subagent_view::{SubagentViewBody, subagent_view};
        let current = self
            .runtime
            .as_ref()
            .is_some_and(|(runtime, _)| runtime.session_id() == self.session.session_id);
        if !current {
            self.subagents = None;
        }
        let Some(controller) = &self.subagents else {
            if self.ui.runtime_subagents.take().is_some() {
                self.ui.child_view = None;
            }
            return;
        };
        let copy = default_tui_copy();
        let directory = controller.directory();
        let section = (!directory.running.is_empty() || directory.ended.total > 0).then(|| {
            zc_tui::app_sidebar_subagents::subagents_section(
                controller,
                copy,
                true,
                self.ui.subagents_ended_open,
                usize::from(rows),
            )
        });
        let sizes = metrics(cols, self.ui.sidebar);
        let pending_main = self.ui.panel.is_some() || self.ui.resume_menu.is_some();
        let view = subagent_view(controller, copy, sizes.inner, pending_main).map(|view| {
            let mut body_click = None;
            let body = match view.body {
                SubagentViewBody::Rows(rows) => {
                    let mut lines = Vec::new();
                    for row in rows {
                        if let Some(click) = row.click {
                            body_click = Some((lines.len(), click));
                        }
                        let style = self.theme.style(palette_role(row.fg));
                        lines.extend(wrap(&[Span::new(row.text, style)], sizes.text));
                    }
                    lines
                }
                SubagentViewBody::Transcript {
                    messages,
                    empty_text,
                    ..
                } if messages.is_empty() => vec![Line::plain(
                    empty_text.to_string(),
                    self.theme
                        .style(palette_role(zc_tui::theme::PaletteColor::Muted)),
                )],
                SubagentViewBody::Transcript { messages, .. } => subagent_transcript_lines(
                    &crate::chat_runtime_events::subagent_conversation(&messages),
                    sizes.text,
                    &self.theme,
                    self.ui.show_reasoning,
                ),
            };
            RuntimeSubagentView {
                rows: view.rows,
                body,
                body_click,
            }
        });
        // The view's scroll position lives as long as its subagent is selected.
        self.ui.child_view = controller.selected().map(|selected| {
            let id = selected.child_session_id();
            self.ui
                .child_view
                .take()
                .filter(|open| open.agent_id == id)
                .unwrap_or_else(|| ChildView::new(id))
        });
        self.ui.runtime_subagents = Some(RuntimeSubagents { section, view });
    }

    /// (lane t18 run 15) `/agents` and `/agents N` on the runtime path ([`agents_command`]):
    /// the directory in the sidebar's order, running then ended, or the view of number `N`.
    fn runtime_agents_command(&mut self, argument: &str) -> Option<String> {
        use zc_tui::app_subagent_view::subagent_status_label as label;
        use zc_tui::app_subagents::SubagentItem;
        let subagents = self.subagents.as_mut()?;
        let labels = &default_tui_copy().sidebar.subagents;
        let directory = subagents.directory();
        let items: Vec<SubagentItem> = directory
            .running
            .iter()
            .cloned()
            .map(SubagentItem::Running)
            .chain(
                directory
                    .ended
                    .items
                    .iter()
                    .cloned()
                    .map(SubagentItem::Ended),
            )
            .collect();
        if argument.is_empty() {
            if items.is_empty() {
                return Some(labels.empty.to_string());
            }
            let mut text = AGENTS_LIST_HEADING.to_string();
            for (index, item) in items.iter().enumerate() {
                text.push_str(&format!(
                    "\n  {}. {} ({}, {})",
                    index + 1,
                    item.title(),
                    item.subagent_type(),
                    label(item, labels)
                ));
            }
            text.push('\n');
            text.push_str(AGENTS_LIST_HINT);
            return Some(text);
        }
        let chosen = argument
            .parse::<usize>()
            .ok()
            .and_then(|number| number.checked_sub(1))
            .and_then(|index| items.get(index));
        match chosen {
            Some(item) => {
                subagents.open(item.clone());
                None
            }
            None => Some(format!("No subagent {argument}: /agents lists them.")),
        }
    }

    /// (lane t18 run 15) A click on a row of the ported section or view.
    fn runtime_subagent_click(&mut self, target: &ClickTarget) {
        use zc_tui::app_sidebar_subagents::SubagentsSectionClick as Section;
        use zc_tui::app_subagent_view::SubagentViewClick as View;
        let Some(subagents) = &mut self.subagents else {
            return;
        };
        match target {
            ClickTarget::RuntimeSection(Section::Open(item)) => subagents.open(item.clone()),
            ClickTarget::RuntimeSection(Section::ToggleEnded) => {
                self.ui.subagents_ended_open = !self.ui.subagents_ended_open;
            }
            ClickTarget::RuntimeSection(Section::LoadMore) => subagents.load_more(),
            ClickTarget::RuntimeView(View::Back) => subagents.back(),
            ClickTarget::RuntimeView(View::Retry) => {
                if let Some(selected) = subagents.selected() {
                    subagents.open(selected);
                }
            }
            _ => {}
        }
    }

    fn draw(&mut self) -> Result<(), String> {
        let (cols, rows) = self.terminal.size();
        self.sync_runtime_mode();
        // The TUI's mode: `plan` while plan mode is on (EnterPlanMode and ExitPlanMode switch
        // it during a turn).
        self.ui.mode = self.session.tui_mode();
        self.ui.memory = self.session.memory.status_line();
        // BRIEF-22 step 0: `/system` can replace the home file the original's files follow.
        self.ui.instruction_files = sent_instruction_files(
            &self.chat,
            self.home_path.as_deref(),
            &self.session,
            self.config.home(),
        );
        // R-CFG-13: `/model` and `/effort` change the active selection.
        self.ui.selection = selection_label(&self.options);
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
        // R26 item 4: a workspace server's question, while no tool call waits for the user.
        if self.ui.panel.is_none() {
            self.ui.panel = self.session.mcp_questions().first().map(|question| {
                chat_approval::mcp_question_panel(
                    question,
                    self.mcp_choice,
                    panel_content_width(cols, self.ui.sidebar),
                )
            });
        }
        self.sync_subagents(cols, rows);
        // A view whose subagent left the conversation (`/new`, `/resume`) closes.
        if self.ui.runtime_subagents.is_none()
            && self.ui.child_view.as_ref().is_some_and(|view| {
                !self
                    .chat
                    .subagents
                    .iter()
                    .any(|row| row.agent_id == view.agent_id)
            })
        {
            self.ui.child_view = None;
        }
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
        // The open child view's scroll position, the same way.
        if let Some(metrics) = tree.scroll_metrics(CHILD_TRANSCRIPT)
            && let Some(view) = self.ui.child_view.as_mut()
        {
            let before = view.scroll.offset();
            view.scroll.apply_metrics(metrics);
            if view.scroll.offset() != before {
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
                if self.ui.mouse_scroll {
                    // The wheel scrolls the open child view, else the transcript.
                    let wheel = match &mut self.ui.child_view {
                        Some(view) => view.scroll.handle_mouse(&mouse),
                        None => self.scroll.handle_mouse(&mouse),
                    };
                    if !wheel && matches!(mouse.kind, MouseKind::Up(MouseButton::Left)) {
                        self.click(mouse.x, mouse.y);
                    }
                }
                Ok(Flow::Continue)
            }
            // The child view drops typed input, pasted text too (BRIEF-19).
            Event::Paste(_) if self.ui.child_view.is_some() => Ok(Flow::Continue),
            // The input box is hidden while a tool call waits for the user: nothing is pasted.
            // (A plan review takes the paste into its feedback field.)
            Event::Paste(text) if !self.approvals.is_empty() => {
                chat_approval::plan_review_paste(&mut self.approvals, &text);
                Ok(Flow::Continue)
            }
            // The MCP server question hides the input box too.
            Event::Paste(_) if !self.session.mcp_questions().is_empty() => Ok(Flow::Continue),
            Event::Paste(text) => {
                self.composer.handle_paste(&text);
                self.history.reset();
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
        // BRIEF-19: while a subagent's view is open its keys come first, before the approval
        // panel's (app-keyboard.ts checks `readOnlyView` first).
        if let Some(outcome) = child_view_key(&mut self.ui, &key) {
            if outcome == ChildViewKey::MouseSwitch {
                self.switch_mouse()?;
            }
            if outcome == ChildViewKey::Closed
                && let Some(subagents) = &mut self.subagents
            {
                subagents.back();
            }
            return Ok(Flow::Continue);
        }
        if !self.approvals.is_empty() {
            self.approval_key(&key);
            return Ok(Flow::Continue);
        }
        // The `/resume` menu takes every key while it is open (app-keyboard.ts: after the
        // approval panel, before everything else), unless a server's question hides it. Enter's
        // command runs as if typed.
        if self.session.mcp_questions().is_empty()
            && let Some(outcome) = resume_menu_key(&mut self.ui, &key)
        {
            if let Some(status) = outcome.status {
                self.flash(status);
            }
            if let Some(command) = outcome.command {
                if self.queue_command(&command) {
                    return Ok(Flow::Continue);
                }
                if records_slash_command(&command) {
                    let session_id = self.session.session_id.clone();
                    self.history
                        .record(&session_id, &command, InputHistoryKind::SlashCommand);
                }
                return self.command(&command);
            }
            return Ok(Flow::Continue);
        }
        // Shift+Tab cycles the permission mode, F5 toggles yolo (THE USER'S ORDER), also while
        // a workspace server's question is open (BRIEF-16: the next tick answers it when the
        // switch went into yolo or Unrestricted).
        if let Some(status) = mode_key(&self.session, &key) {
            self.flash(status);
            return Ok(Flow::Continue);
        }
        // R26 item 4: while a workspace server's question is open every other key is its (as
        // the approval panel's); the answer is a notice, a started server's tools come with the
        // next turn.
        if let Some(answered) = mcp_question_key(&self.session, &key, &mut self.mcp_choice) {
            if let Some(text) = answered {
                self.chat.notice(text, false);
                self.mcp_polled = None;
                self.follow_tail();
            }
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
                    self.history.reset();
                } else {
                    return Ok(Flow::Quit);
                }
            }
            KeyCode::Char('d') if ctrl && self.composer.is_empty() => return Ok(Flow::Quit),
            // D6.6 (app-keyboard.ts): Ctrl-R sends the newest failed or interrupted compaction's
            // command again; while a turn runs the status says so.
            KeyCode::Char('r') if ctrl && self.chat.retry_compact_command().is_some() => {
                if self.chat.is_streaming() {
                    self.flash("Agent is still responding.");
                } else if let Some(command) = self.chat.retry_compact_command() {
                    self.run_compact(&command);
                }
            }
            KeyCode::Char('l') if ctrl => self.terminal.invalidate(),
            KeyCode::Esc => self.interrupt(),
            KeyCode::F(2) => self.switch_mouse()?,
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
                self.history.reset();
            }
            _ => match self.composer.handle(&key) {
                Outcome::Submit => return self.submit(),
                Outcome::HistoryPrev => self.recall(false),
                Outcome::HistoryNext => self.recall(true),
                Outcome::Changed => self.history.reset(),
                Outcome::Handled | Outcome::Ignored => {}
            },
        }
        Ok(Flow::Continue)
    }

    /// F2: the mouse wheel scrolls (and clicks work), or the terminal's own text selection works.
    fn switch_mouse(&mut self) -> Result<(), String> {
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
        Ok(())
    }

    /// A click on a sidebar subagent opens its view, on `Ended (n)` lists or folds the ended
    /// ones, on the view's back or warning row returns, on its Retry row loads again (BRIEF-19);
    /// in the main view a click on a thought row folds or unfolds that one reply's thinking.
    fn click(&mut self, x: u16, y: u16) {
        let (cols, rows) = self.terminal.size();
        let host = self.options.endpoint.host().to_string();
        let target = click_target(
            &Frame {
                chat: &self.chat,
                composer: &self.composer,
                scroll: &self.scroll,
                theme: &self.theme,
                ui: &self.ui,
                host: &host,
                cols,
                rows,
            },
            x,
            y,
        );
        if let Some(target) = target {
            self.runtime_subagent_click(&target);
            apply_click_target(target, &mut self.chat, &self.session, &mut self.ui);
            return;
        }
        if self.ui.child_view.is_some() {
            return;
        }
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
        // (run 14 item 3) No turn runs and an MCP server waits for its authorization: Escape
        // ends that wait. A running turn is stopped first; it never waits for one.
        if self.cancel.is_none()
            && let Some(mcp) = &self.session.mcp
        {
            mcp.cancel_authorizations();
        }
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
                self.history.reset();
            }
            Some(SuggestAction::Run(name)) => {
                self.composer.set_text("");
                self.history.reset();
                if self.queue_command(name) {
                    return Ok(Some(Flow::Continue));
                }
                return self.command(name).map(Some);
            }
            Some(SuggestAction::Dismiss) => self.ui.command_dismissed = true,
        }
        Ok(Some(Flow::Continue))
    }

    /// Up on the first row and Down on the last row walk through earlier inputs
    /// ([`InputHistory`]: the project's saved ones when the session saves).
    fn recall(&mut self, newer: bool) {
        let text = if newer {
            self.history.newer()
        } else {
            self.history.older(&self.composer.text())
        };
        if let Some(text) = text {
            self.composer.set_text(&text);
            self.composer.move_buffer_end(false);
        }
    }

    fn submit(&mut self) -> Result<Flow, String> {
        let text = self.composer.text();
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return Ok(Flow::Continue);
        }
        if trimmed.starts_with('/') {
            self.composer.set_text("");
            if self.queue_command(&trimmed) {
                return Ok(Flow::Continue);
            }
            if records_slash_command(&trimmed) {
                let session_id = self.session.session_id.clone();
                self.history
                    .record(&session_id, &trimmed, InputHistoryKind::SlashCommand);
            } else {
                self.history.reset();
            }
            return self.command(&trimmed);
        }
        // A runtime turn runs (`--runtime`): the input goes to the runtime's admission as the
        // original's interface sends it (`submitDuringActiveTurn`); its queue panel shows what
        // the runtime's pending-input events report.
        if self.options.runtime && self.chat.is_streaming() && self.runtime.is_some() {
            let session_id = self.session.session_id.clone();
            self.history
                .record(&session_id, &trimmed, InputHistoryKind::SteeredInput);
            self.composer.set_text("");
            self.send_runtime_input(&trimmed);
            return Ok(Flow::Continue);
        }
        // A turn runs: the input is queued (`queue_input`) and the box is emptied; the input
        // history keeps it (`recordAcceptedInputHistory(..., "steered_input")`).
        if self.chat.is_streaming() {
            let session_id = self.session.session_id.clone();
            self.history
                .record(&session_id, &trimmed, InputHistoryKind::SteeredInput);
            self.composer.set_text("");
            let status = queue_prompt(
                &self.session,
                &mut self.ui.queued,
                &mut self.queue_tickets,
                &trimmed,
            );
            self.flash(status);
            return Ok(Flow::Continue);
        }
        if self.turn_model().is_none() {
            self.flash("no model yet: the server has not listed one (/model <id> sets one)");
            if self.options.endpoint.lists_models() {
                spawn_models(self.options.endpoint.clone(), self.tx.clone());
            }
            return Ok(Flow::Continue);
        }
        let session_id = self.session.session_id.clone();
        self.history
            .record(&session_id, &trimmed, InputHistoryKind::Prompt);
        self.composer.set_text("");
        self.start_turn(&trimmed);
        Ok(Flow::Continue)
    }

    /// The model a prompt turn names: the conversation's, or none at all when the
    /// configuration cannot run (the turn then fails with its refusal before any request).
    fn turn_model(&self) -> Option<String> {
        self.chat.model.clone().or_else(|| {
            self.options
                .endpoint
                .refusal
                .as_ref()
                .map(|_| String::new())
        })
    }

    fn start_turn(&mut self, text: &str) {
        // Both paths: the sidebar names the files the first request carries (on the runtime
        // path the runtime's own source reads them for the request).
        self.session.ensure_context();
        if self.options.runtime {
            self.start_runtime_turn(text);
            return;
        }
        let Some(model) = self.turn_model() else {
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
        let opened = (turn, messages, prefix.len());
        self.launch(TurnInput::Prompt, opened, model, tools);
    }

    /// A prompt turn on the ported runtime (`--runtime`, lane t18): the runtime is built at the
    /// first one (a failure is an error row and no turn), the prompt row and an empty reply
    /// open as for the screen's own turns, and the runtime's thread reports through the same
    /// mailbox; Escape cancels the turn's token (`interrupt`).
    fn start_runtime_turn(&mut self, text: &str) {
        let Some(model) = self.turn_model() else {
            return;
        };
        if self.ensure_runtime(&model) && !self.runtime_context_is_full(text) {
            self.sync_runtime_mode();
            self.run_runtime_prompt(text);
        }
    }

    /// (run 17) One permission mode for the screen and the runtime: a switch on the screen goes
    /// to the runtime, a switch by one of the runtime's tools comes back. A switch the runtime
    /// refuses (its text is shown) leaves both in the runtime's mode.
    fn sync_runtime_mode(&mut self) {
        let Some((runtime, _)) = &self.runtime else {
            self.runtime_mode = None;
            return;
        };
        let mode = self.session.mode();
        let screen = (mode.mode, mode.plan_on());
        if self.runtime_mode != Some(screen)
            && let Err(text) = runtime.set_execution_state(screen.0, screen.1)
        {
            self.chat.notice(text, true);
        }
        let now = runtime.execution_state();
        if now != screen {
            self.session.follow_mode(now.0, now.1);
        }
        self.runtime_mode = Some(now);
    }

    /// (run 14 item 1b) The user's compaction setting on the runtime, as path A's check reads it
    /// from the session at every request: before each turn and at `/autocompact`.
    fn sync_runtime_compaction(&self) {
        self.session
            .set_server_context_window(self.chat.server_context_window());
        if let Some((runtime, _)) = &self.runtime {
            runtime.set_compaction_threshold(self.session.compaction().auto_threshold());
        }
    }

    /// (run 14 item 1b) The screen's guard before a prompt goes to the runtime (README "Context
    /// compaction"; the original has none: lanes/t18/full_context_probe.ts case FULL-OFF sends
    /// the prompt). The same decision as path A's (`CompactPolicy::decide_with_setting`): the
    /// newest answer's usage plus the estimate of the new prompt against the window, with
    /// automatic compaction off or stopped by three failures. True: the prompt was not sent, the
    /// screen says so, and the prompt is back in the input box in front of what was typed.
    fn runtime_context_is_full(&mut self, text: &str) -> bool {
        self.sync_runtime_compaction();
        let Some((runtime, _)) = &self.runtime else {
            return false;
        };
        let mut history = self.chat.history_messages();
        history.push(crate::chat_session::user_message(text));
        let state = self.session.compaction().clone();
        let mut policy = state.policy.clone();
        for _ in 0..runtime.auto_compact_failures() {
            policy.record_failure();
        }
        // The newest answer's own counts; after a compaction the count of what it left (an
        // output of 0 lets the count estimate the last answer again).
        let counts = match self.chat.post_compact_tokens {
            Some(tokens) => Some((tokens, 0)),
            None => self.chat.items.iter().rev().find_map(|item| match item {
                Item::Reply(reply) => {
                    Some((reply.prompt_tokens?, reply.completion_tokens.unwrap_or(0)))
                }
                _ => None,
            }),
        };
        let last_answer = counts.and_then(|(input, output)| {
            let index = history
                .iter()
                .rposition(|message| matches!(message, ModelMessage::Assistant { .. }))?;
            Some(
                crate::chat_session::AnswerUsage {
                    input,
                    output,
                    total: None,
                }
                .at(index),
            )
        });
        let decision = policy.decide_with_setting(chat_compact::DecideInput {
            history: &history,
            window: state.window(),
            max_output: self.options.sampling.max_tokens,
            last_answer,
        });
        let chat_compact::ContextDecision::ContextFull { tokens, window } = decision else {
            return false;
        };
        self.chat.notice(
            chat_compact::context_full_text(tokens, window, policy.auto_compact()),
            true,
        );
        let typed = self.composer.text();
        let restored = if typed.is_empty() {
            text.to_string()
        } else {
            format!("{text}\n{typed}")
        };
        self.composer.set_text(&restored);
        self.composer.move_buffer_end(false);
        self.history.reset();
        self.follow_tail();
        self.dirty = true;
        true
    }

    /// The session's runtime for `model` (run 4: split out of `start_runtime_turn` so that
    /// `/compact` builds it too): built at the first use, rebuilt for another session or a model
    /// the provider does not list. False: it could not be built (an error row).
    fn ensure_runtime(&mut self, model: &str) -> bool {
        let model = model.to_string();
        // A new or reopened session since the runtime was built (`/new`, `/resume`,
        // `/continue`): a runtime for that session (lane t18 run 3).
        if self
            .runtime
            .as_ref()
            .is_some_and(|(runtime, _)| runtime.session_id() != self.session.session_id)
            && let Some((runtime, _)) = self.runtime.take()
        {
            runtime.dispose();
        }
        // `/model` since the runtime was built: the session is bound to the new model and keeps
        // its history (run 3, `ChatRuntime::set_model`); a model the provider does not list
        // gets a new runtime, which resumes the session's saved history when there is one
        // (run 3) and otherwise starts empty; the notice says which (run 4, after the build).
        // Run 10 (item 5): a configured provider's model is registered under the provider's own
        // id, so the session binds `PROVIDER/MODEL` (measured: `/model local/m2` handed the
        // bare `m2`, which the screen's own provider does not list, and the runtime was
        // rebuilt). A rebind shows no notice, as path A shows none.
        let qualified = if self.options.endpoint.provider_id != crate::chat_session::PROVIDER_ID
            && !self.options.endpoint.provider_id.is_empty()
        {
            format!("{}/{model}", self.options.endpoint.provider_id)
        } else {
            model.clone()
        };
        let bound = |runtime: &crate::chat_runtime::ChatRuntime| {
            runtime.model() == model || runtime.model() == qualified
        };
        if let Some((runtime, _)) = &mut self.runtime
            && !model.is_empty()
            && !bound(runtime)
        {
            let _ = runtime
                .set_model(&qualified)
                .or_else(|_| runtime.set_model(&model));
        }
        let rebuild = self
            .runtime
            .as_ref()
            .is_some_and(|(runtime, _)| !model.is_empty() && !bound(runtime));
        let mut rebuilt_for = None;
        if rebuild && let Some((runtime, _)) = self.runtime.take() {
            runtime.dispose();
            rebuilt_for = Some(model.clone());
        }
        if self.runtime.is_none() {
            let home = self
                .config
                .home_dir()
                .map(str::to_string)
                .unwrap_or_else(|| std::env::var("HOME").unwrap_or_default());
            let input = crate::chat_runtime::ChatRuntimeInput {
                session_id: self.session.session_id.clone(),
                working_directory: self.session.working_directory.clone(),
                // create-app.ts: `getCliStorageRoot(resolvePath(config.storage.dir))` (before run
                // 14 the home's data root, whatever the storage directory was set to).
                storage_root: zc_bootstrap::app::paths::get_cli_storage_root(
                    &self.config.try_storage_dir().unwrap_or_else(|_| {
                        format!("{home}/{}", zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME)
                    }),
                ),
                home,
                base_url: self.options.endpoint.base_url.clone(),
                api_key: self.options.endpoint.api_key.clone(),
                model: model.clone(),
                env: crate::chat_runtime::process_env(),
                execution_port: self.session.exec.execution.clone(),
                file_system_port: Some(self.session.file_system.clone()),
                http_client_port: Some(self.session.http_client.clone()),
                bash_background_lifecycle: self.session.exec.bash_background.clone(),
            };
            // The runtime saves its turns through the screen's own open database (one
            // connection); without one (saving off) nothing is saved, as on path A.
            let extras = crate::chat_runtime::ChatRuntimeExtras {
                // Run 13: the runtime's checkpoints go where `/rewind` reads them.
                artifact_root: self
                    .session
                    .store
                    .as_ref()
                    .map(|store| store.artifact_root().to_string()),
                session_store: self.session.store.as_ref().map(|store| {
                    let port: Arc<
                        dyn zc_contracts::interfaces::session_store_port::SessionStorePort,
                    > = store.sqlite();
                    port
                }),
                sampling: self.options.sampling.clone(),
                // The endpoint's listed models, so that `/model` keeps the session (run 3).
                models: self
                    .chat
                    .models
                    .iter()
                    .map(|info| info.id.clone())
                    .collect(),
                // Run 16: each listed model's window, as path A would work against it after
                // `/model` (`SessionCompaction::window`).
                model_windows: self
                    .chat
                    .models
                    .iter()
                    .map(|info| {
                        let window = crate::chat_compact::context_window(
                            self.chat.context_window_option,
                            info.context_window,
                        );
                        (info.id.clone(), window)
                    })
                    .collect(),
                // A session with saved messages (reopened) is resumed into the runtime from the
                // store (run 3; create-app.ts `prepareResume`).
                resume: self.session.store.as_ref().is_some_and(|store| {
                    serde_json::from_value(serde_json::json!(self.session.session_id))
                        .ok()
                        .and_then(|id| store.sqlite().messages(&id).ok())
                        .is_some_and(|messages| !messages.is_empty())
                }),
                // Run 4: the session's built-in memory (off with `--no-memory` /
                // `POLYBIUS_MEMORY=off`, as on path A).
                memory: Some(self.session.memory.clone()),
                // Run 4: the session's MCP servers (path A's client and trust rule).
                mcp: self.session.mcp.clone(),
                // Run 4: the session's skill port (path A's skill roots).
                skill_port: self.session.skills.clone(),
                // Run 7: titles as path A's are on (`TitleTransport::Turn` on the screen).
                // Run 7: the configuration's providers under their own ids.
                providers: self
                    .session
                    .config
                    .as_ref()
                    .map(|config| config.registry_providers())
                    .unwrap_or_default(),
                titles: !matches!(
                    self.session.titles.transport(),
                    crate::chat_session::TitleTransport::Off
                ),
                // Run 6: the broker holds the screen's grants (one rule for both paths).
                grants: Some(self.session.clone()),
                // Run 17: the runtime starts in the session's mode.
                mode: Some((self.session.mode().mode, self.session.mode().plan_on())),
                // Run 17: this program's home file; the original's files are the runtime's own.
                home_file: home_file_instructions(&self.chat, self.home_path.as_deref()),
                system_prompt: match (&self.chat.system, &self.chat.system_label) {
                    (Some(text), None) => Some(text.clone()),
                    _ => None,
                },
                // Run 11 (item 1): the profiles path A loaded.
                agent_profiles: Some(self.session.agent_profiles.clone()),
                ..crate::chat_runtime::ChatRuntimeExtras::default()
            };
            // Run 4: the configuration sources of path A and the configured provider's fields.
            let mut extras = extras;
            crate::chat_runtime::configure_extras(
                &mut extras,
                &self.config,
                &self.options.endpoint,
                &model,
                zc_shared::port_env::process_env(),
            );
            // Run 13: `--context-window` (the window path A works against when the server
            // reports none) is the runtime's window too, unless a configured provider gave one.
            // Run 14: without the option the window the server reports (`meta.n_ctx`), else path
            // A's 200,000 (`SessionCompaction::window`); before, the runtime assumed 128,000.
            if extras.context_window.is_none() {
                self.session
                    .set_server_context_window(self.chat.server_context_window());
                extras.context_window = Some(self.session.context_window());
            }
            if let Some(model) = rebuilt_for.take() {
                self.chat.notice(
                    crate::chat_runtime::rebuilt_runtime_notice(&model, extras.resume),
                    false,
                );
            }
            match crate::chat_runtime::build_chat_runtime_with(&input, &extras) {
                Ok(runtime) => {
                    runtime.forward_own_turns(self.tx.clone());
                    let view = crate::chat_runtime_events::RuntimeView::new(
                        &self.session.session_id,
                        &self.session.working_directory,
                    );
                    self.runtime = Some((runtime, view));
                    self.runtime_mode = None;
                    self.start_subagents();
                }
                Err(error) => {
                    self.chat.notice(format!("runtime: {error}"), true);
                    return false;
                }
            }
        }
        true
    }

    /// A prompt turn on the built runtime: the prompt row and an empty reply, then the
    /// runtime's thread.
    fn run_runtime_prompt(&mut self, text: &str) {
        let Some((runtime, view)) = &mut self.runtime else {
            return;
        };
        let (turn, _) = self.chat.begin_turn(text, &[]);
        view.begin_turn();
        let cancel = CancelToken::new();
        runtime.spawn_prompt(turn, text, cancel.clone(), self.tx.clone());
        self.cancel = Some(cancel);
        self.turn_started = Some(Instant::now());
        self.follow_tail();
    }

    /// A prompt sent while a runtime turn runs (`--runtime`): the facade's `sendInput` on its
    /// own thread (`ChatRuntime::send_input`); the answer comes back as
    /// `NetEvent::RuntimeInput` ([`App::runtime_input`]).
    fn send_runtime_input(&mut self, text: &str) {
        self.flash("Queueing input...");
        let Some((runtime, view)) = &self.runtime else {
            return;
        };
        let turn = self.chat.active_reply().map_or(0, |reply| reply.turn);
        // The thread ends with the admission (or with the turn it started); it is not joined.
        drop(runtime.send_input(
            turn,
            text,
            view.state.active_turn_id.clone(),
            self.cancel.clone().unwrap_or_default(),
            self.tx.clone(),
        ));
    }

    /// The admission's answer to a prompt sent during a runtime turn (app-submit.ts): the
    /// status line; a prompt that was not queued goes back into the input box; a prompt that
    /// started a turn of its own opens that turn's rows.
    fn runtime_input(&mut self, text: String, outcome: crate::chat_runtime::RuntimeInputOutcome) {
        use crate::chat_runtime::RuntimeInputOutcome;
        self.flash(outcome.status());
        match outcome {
            // The screen holds the prompt for the next turn (`runtime_held`).
            RuntimeInputOutcome::Queued { .. } => self.runtime_held.push(text),
            RuntimeInputOutcome::NotQueued(_) => {
                let typed = self.composer.text();
                let restored = if typed.is_empty() {
                    text
                } else {
                    format!("{text}\n{typed}")
                };
                self.composer.set_text(&restored);
                self.composer.move_buffer_end(false);
            }
            RuntimeInputOutcome::StartedTurn => {
                if let Some((runtime, view)) = &mut self.runtime {
                    let (turn, _) = self.chat.begin_turn(&text, &[]);
                    view.begin_turn();
                    runtime.set_screen_turn(turn);
                    self.cancel = Some(CancelToken::new());
                    self.turn_started = Some(Instant::now());
                    self.follow_tail();
                }
            }
        }
        self.dirty = true;
    }

    /// (lane t18 run 13) An event of a turn the runtime started by itself (a background
    /// command's completion notice, `ChatRuntime::forward_own_turns`): its `turn_started`
    /// opens a notice turn on the screen (the hidden notice item and a streaming reply, as
    /// path A's `begin_idle_notice_turn` opens it), its events fold into that turn, and its
    /// `turn_complete` or `turn_error` ends it as a screen turn ends.
    fn runtime_own_turn(&mut self, event: zc_contracts::events::session_events::SessionEvent) {
        use zc_contracts::events::session_events::SessionEventType;
        let Some((runtime, view)) = &mut self.runtime else {
            return;
        };
        if event.type_ == SessionEventType::TurnStarted && self.own_turn.is_none() {
            if self.chat.is_streaming() {
                return;
            }
            let (turn, _) = self.chat.begin_notice_turn("", &[]);
            view.begin_turn();
            self.cancel = Some(runtime.open_own_turn(turn, self.tx.clone()));
            self.own_turn = Some((turn, Instant::now()));
            self.turn_started = Some(Instant::now());
            self.follow_tail();
        }
        let Some((turn, started)) = self.own_turn else {
            return;
        };
        let Some((runtime, view)) = &mut self.runtime else {
            return;
        };
        self.dirty |= view.apply(&mut self.chat, turn, &event);
        let end = match event.type_ {
            SessionEventType::TurnComplete => TurnEnd::Complete,
            SessionEventType::TurnError => TurnEnd::Failed(
                event
                    .payload
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("the turn failed")
                    .to_string(),
            ),
            _ => return,
        };
        runtime.close_own_turn();
        self.own_turn = None;
        let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let _ = self.tx.send(NetEvent::Ended { turn, millis, end });
    }

    /// What is queued takes its steps after a turn (`queue_after_turn`), oldest first: queued
    /// commands run until one starts a turn of its own (`/compact`) or a prompt starts the next
    /// turn, and what is queued behind it follows that turn's end; a held queue goes back into
    /// the input box. [`Flow::Quit`] when a queued `/exit` ran.
    fn after_turn(&mut self, end: &TurnEnd) -> Result<Flow, String> {
        loop {
            match self.next_queued(end) {
                QueueStep::Nothing => return Ok(Flow::Continue),
                QueueStep::Start(text) if text.starts_with('/') => {
                    if self.command(&text)? == Flow::Quit {
                        return Ok(Flow::Quit);
                    }
                    self.dirty = true;
                    if self.chat.is_streaming() {
                        return Ok(Flow::Continue);
                    }
                }
                QueueStep::Start(text) => {
                    self.start_turn(&text);
                    return Ok(Flow::Continue);
                }
                QueueStep::Restore(text) => {
                    self.composer.set_text(&text);
                    self.composer.move_buffer_end(false);
                    self.history.reset();
                    self.flash("the turn ended early: the queued input is back in the input box");
                    return Ok(Flow::Continue);
                }
            }
        }
    }

    /// One step of the queue after a turn that ended with `end`.
    fn next_queued(&mut self, end: &TurnEnd) -> QueueStep {
        // A runtime turn ended with inputs the screen holds (lane t18 run 3).
        if self.options.runtime && !self.runtime_held.is_empty() {
            let step = crate::chat_runtime::held_after_turn(
                &mut self.runtime_held,
                end,
                &self.composer.text(),
            );
            self.ui.queued = self.runtime_held.clone();
            return step;
        }
        queue_step(
            &self.session,
            &mut self.ui.queued,
            &mut self.queue_tickets,
            end,
            &self.composer.text(),
        )
    }

    /// (run 19) A slash command entered while a turn runs: every one but those of
    /// [`runs_during_a_turn`] is queued as a prompt is, on both paths, and runs after the turn
    /// ([`App::after_turn`]). Returns whether it was queued. Path A keeps no ledger row for it:
    /// it is a command, not a prompt; on path B the runtime's admission writes its own.
    fn queue_command(&mut self, line: &str) -> bool {
        if !self.chat.is_streaming() || runs_during_a_turn(line) {
            return false;
        }
        if records_slash_command(line) {
            let session_id = self.session.session_id.clone();
            self.history
                .record(&session_id, line, InputHistoryKind::SteeredInput);
        } else {
            self.history.reset();
        }
        if self.options.runtime && self.runtime.is_some() {
            self.send_runtime_input(line);
        } else {
            let status = queue_input(&mut self.ui.queued, line);
            self.queue_tickets.push(None);
            self.flash(status);
        }
        true
    }

    /// Starts a notice turn when no turn runs and notices are queued (R14's idle delivery).
    /// Without a model the notices stay queued and are looked for again on the next frame.
    fn deliver_notices(&mut self) {
        let Some(model) = self.chat.model.clone() else {
            return;
        };
        self.notice_due = false;
        self.session.ensure_context();
        let tools = ChatTools::new(self.session.clone());
        let names = tools.names();
        let home_path = self.home_path.clone();
        let session = &self.session;
        let mut prefix_len = 0;
        // A subagent's response first, one per turn; the notices after it (the next delivery
        // comes at that turn's end).
        if let Some((turn, messages)) =
            begin_idle_subagent_message_turn(&mut self.chat, session, |chat| {
                let prefix =
                    turn_prefix(chat, home_path.as_deref(), session, &model, names.clone());
                prefix_len = prefix.len();
                prefix
            })
        {
            let opened = (turn, messages, prefix_len);
            self.launch(TurnInput::SubagentMessage, opened, model, tools);
            self.dirty = true;
            return;
        }
        let started = begin_idle_notice_turn(&mut self.chat, session, |chat| {
            let prefix = turn_prefix(chat, home_path.as_deref(), session, &model, names);
            prefix_len = prefix.len();
            prefix
        });
        if let Some((turn, messages)) = started {
            let opened = (turn, messages, prefix_len);
            self.launch(TurnInput::TaskNotice, opened, model, tools);
            self.dirty = true;
        }
    }

    /// Spawns the turn `chat` has just opened (`opened`: its number, the messages of its first
    /// request and how many of them are the context prefix), with the screen's permission
    /// requester.
    fn launch(
        &mut self,
        input: TurnInput,
        (turn, messages, prefix_len): (u64, Vec<ModelMessage>, usize),
        model: String,
        mut tools: ChatTools,
    ) {
        tools.set_prompter(Arc::new(ScreenPrompter::new(
            self.tx.clone(),
            turn,
            self.session.clone(),
        )));
        // A subagent whose profile injects the user's instructions gets the turn's.
        tools.set_user_instructions(turn_instructions(
            &self.chat,
            self.home_path.as_deref(),
            &self.session,
        ));
        // R23b: a compaction keeps the prefix; the check works against the window of the
        // turn's model.
        tools.set_prefix_len(prefix_len);
        self.session
            .set_server_context_window(self.chat.server_context_window());
        let cancel = CancelToken::new();
        let spec = turn_spec(
            &self.options,
            (turn, model, messages, tools),
            self.chat.live_stats(),
            &cancel,
            &self.tx,
        );
        match input {
            // The screen launches no coordinator input itself (a child runs on its parent's
            // subagent port); as a prompt it would be a prompt turn.
            TurnInput::Prompt | TurnInput::CoordinatorInput => spawn_turn(spec),
            TurnInput::TaskNotice => spawn_notice_turn(spec),
            TurnInput::SubagentMessage => spawn_subagent_message_turn(spec),
        }
        self.cancel = Some(cancel);
        self.turn_started = Some(Instant::now());
        self.follow_tail();
    }

    /// `/compact` or `/compress` (R23b): starts a compact command turn now ([`begin_compact_command`], then
    /// `chat_agent::spawn_compact_command` on its own thread; Escape stops it, its end comes
    /// back as [`CompactionEvent::Ended`]).
    fn run_compact(&mut self, line: &str) {
        if let Some(text) = &self.options.endpoint.refusal {
            self.chat.notice(text.clone(), true);
            return;
        }
        let Some(model) = self.chat.model.clone() else {
            self.chat.notice(COMPACT_NEEDS_A_MODEL, true);
            return;
        };
        self.session.ensure_context();
        // Run 4: on the runtime path the runtime's own manual compaction runs (`/compact` is a
        // command of its prompt admission, turn.rs `parse_compact_command`).
        if self.options.runtime {
            if !self.ensure_runtime(&model) {
                return;
            }
            let Some((runtime, view)) = &mut self.runtime else {
                return;
            };
            let Some(command) = crate::chat_compact::parse_compact_command(line)
                .map(|_| compact_command_from_text(line).unwrap_or_else(|| "/compact".to_string()))
            else {
                return;
            };
            self.chat.begin_compaction(&command);
            view.begin_turn();
            let cancel = CancelToken::new();
            runtime.spawn_compact(self.chat.turn, line, cancel.clone(), self.tx.clone());
            self.cancel = Some(cancel);
            self.turn_started = Some(Instant::now());
            self.follow_tail();
            return;
        }
        let mut tools = ChatTools::new(self.session.clone());
        let prefix = turn_prefix(
            &self.chat,
            self.home_path.as_deref(),
            &self.session,
            &model,
            tools.names(),
        );
        let Some(command) = begin_compact_command(line, &mut self.chat, &prefix) else {
            return;
        };
        tools.set_prefix_len(command.prefix_len);
        self.session
            .set_server_context_window(self.chat.server_context_window());
        let cancel = CancelToken::new();
        let spec = turn_spec(
            &self.options,
            (self.chat.turn, model, command.messages, tools),
            false,
            &cancel,
            &self.tx,
        );
        spawn_compact_command(spec, command.line, command.instructions);
        self.cancel = Some(cancel);
        self.turn_started = Some(Instant::now());
        self.follow_tail();
    }

    fn command(&mut self, line: &str) -> Result<Flow, String> {
        if chat_compact::parse_compact_command(line).is_some() {
            self.run_compact(line);
            return Ok(Flow::Continue);
        }
        let (name, argument) = match line.split_once(char::is_whitespace) {
            Some((name, rest)) => (name, rest.trim()),
            None => (line, ""),
        };
        match name {
            "/quit" | "/exit" => return Ok(Flow::Quit),
            "/new" | "/clear" | "/resume" | "/continue" => {
                // The user's order: `/resume` alone (and `/continue` alone with two sessions or
                // more) opens the menu; Enter in it comes back here as `/resume <id>`.
                if let Some(menu) =
                    resume_menu_command(name, argument, &mut self.chat, &self.session)
                {
                    self.ui.resume_menu = Some(menu);
                    self.follow_tail();
                    return Ok(Flow::Continue);
                }
                session_command(
                    name,
                    argument,
                    &mut self.chat,
                    &mut self.session,
                    self.cancel.as_ref(),
                );
                // BRIEF-23: a new session's default, a reopened one's stored selection.
                apply_pending_selection(
                    &mut self.options,
                    &mut self.chat,
                    &self.session,
                    &self.config,
                );
                self.follow_tail();
            }
            "/permissions" => {
                let text = permissions_command(argument, &self.session);
                self.chat.notice(text, false);
                self.follow_tail();
            }
            "/autocompact" => {
                match auto_compact_command(argument, &mut self.chat, &self.session) {
                    Ok(text) => self.chat.notice(text, false),
                    Err(text) => self.chat.notice(text, true),
                }
                self.sync_runtime_compaction();
                self.follow_tail();
            }
            "/rewind" | "/fork" => {
                checkpoint_command(name, argument, &mut self.chat, &mut self.session);
                // BRIEF-23: `/fork` reopened the forked session (its stored selection).
                apply_pending_selection(
                    &mut self.options,
                    &mut self.chat,
                    &self.session,
                    &self.config,
                );
                self.follow_tail();
            }
            "/agents" => {
                let text = if self.subagents.is_some() {
                    self.runtime_agents_command(argument)
                } else {
                    agents_command(argument, &mut self.chat, &self.session, &mut self.ui)
                };
                if let Some(text) = text {
                    self.chat.notice(text, false);
                    self.follow_tail();
                }
            }
            "/help" => {
                let mut text = String::from("Commands:");
                // The longest name (`/permissions`) and one space.
                let width = COMMANDS
                    .iter()
                    .map(|(command, _)| command.len() + 1)
                    .max()
                    .unwrap_or(11)
                    .max(11);
                for (command, summary) in COMMANDS {
                    text.push_str(&format!("\n  {command:<width$}{summary}"));
                }
                text.push_str(
                    "\nKeys: enter sends, shift+enter or ctrl+j starts a new line, esc interrupts, \
page up and page down scroll, ctrl+end returns to the newest row, up and down on the first and \
last row recall earlier prompts, f2 hands the mouse back to the terminal for selecting text, \
with the command list open, up and down pick a command, tab fills it in, enter runs it, escape closes the list; f3 folds or unfolds all thinking (a click on a Thought row does one), f4 hides the sidebar, ctrl+r sends a failed /compact again, ctrl+c leaves. \
A click on a subagent in the sidebar (or /agents N) shows its transcript read-only: the arrows, page up and page down scroll it, esc returns.",
                );
                self.chat.notice(text, false);
                self.follow_tail();
            }
            "/mode" => {
                let text = mode_command(&self.session, argument);
                self.chat.notice(text, false);
                self.follow_tail();
            }
            "/locale" | "/language" => {
                let before = self.locale.clone();
                let text = locale_command(
                    &self.config,
                    &mut self.locale,
                    self.options.typed.detected_locale,
                    argument,
                );
                self.chat.notice(text, false);
                if self.locale != before
                    && let Some(note) = locale_notice(&self.locale)
                {
                    self.chat.notice(note, false);
                }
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
            "/mcp" => {
                // R26 item 5: `connect` waits for the server's answer, so the command runs on
                // its own thread and its answer comes back as a notice (as `/memory`).
                let session = self.session.clone();
                let tx = self.tx.clone();
                let args = argument.to_string();
                drop(zc_rt::registry::spawn("polybius-mcp-command", move || {
                    let _ = tx.send(NetEvent::Notice {
                        text: mcp_command(&session, &args),
                        error: false,
                    });
                }));
                self.mcp_polled = None;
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
                self.session.remember_project_mode();
                self.flash(status.clone());
                self.chat.notice(status, false);
                self.follow_tail();
            }
            // R-CFG-13: a configured session's `/model` and `/effort` act on the registry and
            // save the selection; the screen's own endpoint keeps its `/model`.
            "/model" | "/effort" | "/variant"
                if routes_to_registry(name, &self.options, &self.config) =>
            {
                let text = configured_model_command(
                    name,
                    argument,
                    &mut self.options,
                    &mut self.chat,
                    &self.session,
                    &self.config,
                );
                self.chat.notice(text, false);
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
                    if self.options.endpoint.lists_models() {
                        spawn_models(self.options.endpoint.clone(), self.tx.clone());
                    }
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
                // Run 11 (item 4): a built runtime (path B) takes the change too.
                if let Some((runtime, _)) = &self.runtime {
                    runtime.set_system_prompt(match (&self.chat.system, &self.chat.system_label) {
                        (Some(text), None) => Some(text.clone()),
                        _ => None,
                    });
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
        assert!(!resumed.continue_session && !resumed.resume_menu);
        // DEVIATION 2 (the coordinator's order): `--resume` without an id opens the menu at
        // start (lanes/t3/resume_menu_probe.ts: the original refuses with `Option '--resume
        // <value>' argument missing`); an option after it is not taken as the id.
        let menu = parse_args(&args(&["--resume"]), none).unwrap();
        assert!(menu.resume_menu && menu.resume.is_none());
        let menu = parse_args(&args(&["--resume", "--yolo"]), none).unwrap();
        assert!(menu.resume_menu && menu.resume.is_none() && menu.yolo);
        assert_eq!(
            parse_args(&args(&["--resume", "-c"]), none).unwrap_err(),
            chat_store::RESUME_CONTINUE_CONFLICT
        );
        assert_eq!(
            parse_args(&args(&["--resume", "--no-save"]), none).unwrap_err(),
            RESUME_NEEDS_SAVE
        );
        // Saving is on unless switched off (the screen's own switch).
        assert!(parse_args(&[], none).unwrap().save);
        assert!(!parse_args(&args(&["--no-save"]), none).unwrap().save);
        let off = |name: &str| (name == "POLYBIUS_SAVE").then(|| "off".to_string());
        assert!(!parse_args(&[], off).unwrap().save);
        assert_eq!(
            parse_args(&args(&["--resume", "x"]), off).unwrap_err(),
            RESUME_NEEDS_SAVE
        );
        assert!(USAGE.contains("[--resume [ID]] [--continue|-c] [--no-save]"));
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
