//! `chat_agent`: the agent loop of the chat screen. A turn is a chain of steps, as in ZCodium's
//! `runRegularTurnLoop` (core/src/runtime/methods/turn-loop.ts, turn-model-step.ts,
//! turn-tools.ts, turn-stop.ts): a model request with the tool definitions, the stream, the tool
//! calls, their execution, the results appended, the next request, until the model answers
//! without a tool call.
//!
//! Kept from ZCodium: the abort check at the top of every step (Escape cancels the turn's token:
//! the stream stops and a running tool sees the token); tool calls that come after the abort get
//! the executor's `Tool execution cancelled` result; a cancelled stream keeps its partial text
//! and reasoning in the history, a failed one does not; a response cut at the output token limit
//! without tool calls is continued up to three times with ZCodium's prompt, then the turn fails
//! with its error text; reasoning goes back to the model as the reasoning of its assistant
//! message, normalized as adapters/src/model/reasoning-history-normalization.ts normalizes it
//! (that ledger file belongs to the model lane, so its passes are written here); before each
//! request the plan mode exit notice, the plan mode reminder and the TodoWrite reminder
//! (runtime-reminders.ts) as system reminder user messages, placed as ZCodium's request
//! projection places them without mid-conversation system messages (the first step's in front
//! of the prompt, later ones after the tool results); before every request after the first,
//! the completion notices of background commands that ended since (one user message each, in
//! front of the step's other reminders); a notice turn ([`TurnInput::TaskNotice`]) answers the
//! notices that ended while no turn ran; the agent listing (`appendRuntimeAgentListing`) in
//! front of the first request that offers the Agent tool, and again only when the agent types
//! change. A turn whose tools offer the Agent tool installs the screen's subagent port
//! (`chat_subagent::ScreenSubagentPort`); a subagent's turn is one more run of this loop
//! ([`run_child_turn`]).
//!
//! The model side is zc-aisdk: the OpenAI-compatible provider and `stream_text`. The llama.cpp
//! fields for live statistics are provider options under [`PROVIDER_ID`] (the provider spreads
//! them into the body), and `prompt_progress` / `timings` are read from the raw chunks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde_json::{Map, Value};
use zc_aisdk::compat_provider::{OpenAICompatibleProviderSettings, create_openai_compatible};
use zc_aisdk::error::AiError;
use zc_aisdk::fetch::{NetFetch, SharedFetch};
use zc_aisdk::generate_text::{GenerateTextOptions, generate_text};
use zc_aisdk::prompt::{
    AssistantContentPart, CallSettings, Content, ModelMessage, ToolContentPart, UserContentPart,
};
use zc_aisdk::stream_text::{StreamTextOptions, TextStreamPart, stream_text};
use zc_aisdk::types::{
    CallOptions, GenerateResult, LanguageModel, StreamResult, TextPart, ToolResultOutput,
};
use zc_aisdk::usage::LanguageModelUsage;
use zc_contracts::errors::index::CoreErrorType;
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::model::index::{ModelInputMessage, model_message_content_to_text};
use zc_core::runtime::helpers::agent_listing::collect_runtime_agent_listing;
use zc_core::runtime::helpers::runtime_reminders::{
    ReminderHistoryEntry, build_plan_mode_exit_reminder_body, build_runtime_mode_reminder_body,
    build_todo_reminder_body, should_build_todo_reminder,
};
use zc_core::runtime::methods::turn_output_token_continuation::{
    OUTPUT_TOKEN_CONTINUE_PROMPT, OUTPUT_TOKEN_LIMIT_ERROR_MESSAGE,
    OutputTokenContinuationDecision, classify_output_token_continuation,
};
use zc_core::subagent::listing::AGENT_LISTING_DELTA_SOURCE;
use zc_core::tool::compat::AGENT_TOOL_NAME;
use zc_core::tool::types::{ExecutableToolCall, ToolEventEmitter, ToolModelPort};
use zc_net::client::Client;
use zc_rt::{CancelToken, Sender};
use zc_tui::app_model::ToolPartStatus;
use zc_tui::app_tool_transcript::ToolPartPatch;

use crate::chat_client::{
    CompactionEvent, Delta, Endpoint, NetEvent, Sampling, StallWatch, TurnEnd, parse_chunk,
};
use crate::chat_compact::{
    self, AutoCompact, CompactFailure, CompactJob, CompactReminders, CompactRows, Compacted,
    ContextDecision, DecideInput, EndpointSummaryModel, context_full_text, context_tokens,
    is_context_overflow, rapid_refill_error_text,
};
use crate::chat_config::DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS;
use crate::chat_memory::{Memory, Role};
use crate::chat_parts::{
    CompactionEntry, INCOMING_MESSAGE_SOURCE, ModelToolResult, PartChange, PartKind, PartList,
    ReminderPart, SUBAGENT_MESSAGE_SOURCE, TASK_NOTIFICATION_SOURCE, notice_history_entry,
    project_compacted_history,
};
use crate::chat_session::AnswerUsage;
use crate::chat_session::{ChatSession, PROVIDER_ID, TitleTransport, user_message};
use crate::chat_store::{
    SessionFacts, StepUsage, TitleAnswer, TitleRequest, ToolPermissionStep, TurnOutcome,
    TurnRecorder, UsageEnd,
};
use crate::chat_subagent::{ScreenSubagentPort, SubagentHost, SubagentResponse};
use crate::chat_tools::{ChatTools, failed_execution};
use crate::chat_tools_exec::EMBEDDED_SEARCH_BRANCH_ENABLED;
use zc_contracts::compact::index::{
    CompactPhase, CompactTimelinePayload, CompactTrigger as ContractCompactTrigger,
};
use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
use zc_core::runtime::methods::compact_active::CompactActiveError;
use zc_core::runtime::methods::compact_active_helpers::MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE;
use zc_core::system_reminder::incoming_message::format_incoming_message;
use zc_tui::app_compact_timeline::compact_timeline_message_from_payload;

/// Everything one turn needs.
pub struct TurnSpec {
    /// The turn number (every event carries it).
    pub turn: u64,
    /// Where requests go.
    pub endpoint: Endpoint,
    /// The model.
    pub model: String,
    /// The user's sampling settings.
    pub sampling: Sampling,
    /// Ask a llama.cpp server for prompt progress and per-token timings.
    pub live_stats: bool,
    /// The request so far: prefix (`tools.prefix_len()` messages), earlier history, the user's
    /// message.
    pub messages: Vec<ModelMessage>,
    /// The tools.
    pub tools: ChatTools,
    /// The transport (tests pass a canned one; `None` is the network).
    pub fetch: Option<SharedFetch>,
    /// Escape.
    pub cancel: CancelToken,
    /// Where events go.
    pub tx: Sender<NetEvent>,
}

/// What the last message of a turn's first request is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnInput {
    /// The user's prompt (a real user message).
    Prompt,
    /// The completion notices of background commands that ended while no turn ran, as one
    /// system reminder user message (ZCodium's `runTaskNotificationBatch`: a model-only
    /// `legacy_synthetic` message, no hooks, no input record). It is no real user turn for the
    /// reminder rules, the memory recalls nothing for it and does not store it, and the turn's
    /// first reminders follow it (a presented input stops the request projection's bubbling of
    /// attachments, lanes/t3/notice_probe.ts `idle.notice.reminders.mcs=false`).
    TaskNotice,
    /// A subagent's response that came while no turn ran, as a plain user message
    /// `format_incoming_message(<subagent-message>, SubagentReply)` (ZCodium's `subagent-message`
    /// runtime command: `executeTurnCommand` with input source `subagent_message`, model-only, no
    /// hooks, no input record; lanes/t3/respond_probe.ts `B.parent.3.tail`). For the reminder
    /// rules, the memory and the first reminders it is what a notice is.
    SubagentMessage,
    /// A subagent's prompt from its coordinator (ZCodium's child `executeTurn` with
    /// `inputPresentation: "coordinator_input"`): a user prompt for the reminder rules and the
    /// record, but a presented input, so the first step's reminders follow it (a plan child's
    /// plan reminder comes after the prompt, lanes/t3/profile_probe.ts `C.planner.users`).
    CoordinatorInput,
}

impl TurnInput {
    /// What the reminder rules read of the input.
    fn history_entry(self) -> ReminderHistoryEntry {
        match self {
            TurnInput::Prompt | TurnInput::CoordinatorInput => ReminderHistoryEntry::real_user(),
            TurnInput::TaskNotice | TurnInput::SubagentMessage => notice_history_entry(),
        }
    }
}

/// Runs a turn on its own named thread; the last event is always [`NetEvent::Ended`].
pub fn spawn_turn(spec: TurnSpec) {
    let name = format!("polybius-turn-{}", spec.turn);
    drop(zc_rt::registry::spawn(&name, move || run_turn(spec)));
}

/// Runs a notice turn ([`TurnInput::TaskNotice`]) on its own named thread.
pub fn spawn_notice_turn(spec: TurnSpec) {
    let name = format!("polybius-turn-{}", spec.turn);
    drop(zc_rt::registry::spawn(&name, move || run_notice_turn(spec)));
}

/// Runs a subagent response turn ([`TurnInput::SubagentMessage`]) on its own named thread.
pub fn spawn_subagent_message_turn(spec: TurnSpec) {
    let name = format!("polybius-turn-{}", spec.turn);
    drop(zc_rt::registry::spawn(&name, move || {
        run_subagent_message_turn(spec)
    }));
}

/// The session's model as the tools see it (WebFetch's prompt processing): the turn's model at
/// the turn's endpoint, one non-streamed completion without tools. The output limit is the
/// user's `--max-tokens`, else 4096 (the screen's endpoint has no model catalogue with an
/// option range); no reasoning option is sent (the lowest level of `auxiliaryModelOptions`).
pub struct EndpointModel {
    /// Where requests go.
    pub endpoint: Endpoint,
    /// The model.
    pub model: String,
    /// The user's output limit.
    pub max_tokens: Option<u64>,
    /// The transport (`None` is the network).
    pub fetch: Option<SharedFetch>,
}

impl ToolModelPort for EndpointModel {
    fn max_output_tokens(&self) -> i64 {
        self.max_tokens
            .and_then(|tokens| i64::try_from(tokens).ok())
            .unwrap_or(4096)
    }

    fn generate_text(
        &self,
        messages: &[ModelInputMessage],
        max_output_tokens: i64,
        cancel: &CancelToken,
    ) -> Result<String, String> {
        let fetch: SharedFetch = self.fetch.clone().unwrap_or_else(|| {
            Arc::new(NetFetch::new(Client::new(
                self.endpoint.network.client_options(false),
            )))
        });
        let provider = create_openai_compatible(OpenAICompatibleProviderSettings {
            base_url: self.endpoint.base_url.clone(),
            name: PROVIDER_ID.to_string(),
            api_key: self.endpoint.api_key.clone(),
            headers: self.endpoint.provider_headers(),
            fetch: Some(fetch),
            include_usage: Some(true),
            supports_structured_outputs: Some(false),
            ..OpenAICompatibleProviderSettings::default()
        });
        let model: Arc<dyn LanguageModel> = Arc::new(provider.chat_model(&self.model));
        let messages = messages
            .iter()
            .map(|message| user_message(&model_message_content_to_text(&message.content)))
            .collect();
        let mut options = GenerateTextOptions::new(model, messages);
        options.settings = CallSettings {
            max_output_tokens: Some(max_output_tokens as f64),
            ..CallSettings::default()
        };
        options.max_retries = Some(0.0);
        options.abort = cancel.clone();
        generate_text(options)
            .map(|result| result.text())
            .map_err(|error| error.message())
    }
}

/// R20 item 5: the title request of a session's first prompt at the screen's endpoint
/// (`generateText` of title-generation-sidecar.ts): one non-streamed completion with
/// `request.model_id`, the system and user messages with their roles, no tools, at most
/// `min(request.max_output_tokens, --max-tokens)` output tokens, no retry, given up after
/// `request.timeout_ms` (`AbortSignal.timeout`). The answer's text, finish reason, tool call
/// count and token counts; a transport or provider error is its message.
pub fn ask_title(
    endpoint: &Endpoint,
    max_tokens: Option<u64>,
    fetch: Option<SharedFetch>,
    request: &TitleRequest,
) -> Result<TitleAnswer, String> {
    let fetch: SharedFetch = fetch.unwrap_or_else(|| {
        Arc::new(NetFetch::new(Client::new(
            endpoint.network.client_options(false),
        )))
    });
    let provider = create_openai_compatible(OpenAICompatibleProviderSettings {
        base_url: endpoint.base_url.clone(),
        name: PROVIDER_ID.to_string(),
        api_key: endpoint.api_key.clone(),
        headers: endpoint.provider_headers(),
        fetch: Some(fetch),
        include_usage: Some(true),
        supports_structured_outputs: Some(false),
        ..OpenAICompatibleProviderSettings::default()
    });
    let model: Arc<dyn LanguageModel> = Arc::new(provider.chat_model(&request.model_id));
    let messages = request
        .messages
        .iter()
        .map(|(role, content)| match *role {
            "system" => ModelMessage::System {
                content: content.clone(),
                provider_options: None,
            },
            _ => user_message(content),
        })
        .collect();
    let limit = max_tokens
        .and_then(|tokens| i64::try_from(tokens).ok())
        .map_or(request.max_output_tokens, |tokens| {
            tokens.min(request.max_output_tokens)
        });
    let mut options = GenerateTextOptions::new(model, messages);
    options.settings = CallSettings {
        max_output_tokens: Some(limit as f64),
        ..CallSettings::default()
    };
    options.max_retries = Some(0.0);
    let (abort, _deadline) = CancelToken::new().with_deadline(
        &zc_rt::SystemClock::new(),
        std::time::Duration::from_millis(request.timeout_ms),
    );
    options.abort = abort;
    let result = generate_text(options).map_err(|error| error.message())?;
    let step = result.final_step();
    Ok(TitleAnswer {
        text: result.text(),
        finish_reason: Some(step.finish_reason.as_str().to_string()),
        tool_calls: i64::try_from(step.tool_calls().len()).unwrap_or(i64::MAX),
        usage: Some(step_usage(&result.total_usage)),
    })
}

/// Where a turn's title request goes: the turn's endpoint, output limit and transport.
#[derive(Clone)]
struct TitleAsk {
    endpoint: Endpoint,
    max_tokens: Option<u64>,
    fetch: Option<SharedFetch>,
}

/// Runs a turn on this thread (blocking) and returns how it ended.
pub fn run_turn(spec: TurnSpec) -> TurnEnd {
    run_turn_on(spec, TurnInput::Prompt)
}

/// Runs a notice turn on this thread (blocking): `spec.messages` ends with the notice batch's
/// message (`ReminderPart::message` of source `task_notification`).
pub fn run_notice_turn(spec: TurnSpec) -> TurnEnd {
    run_turn_on(spec, TurnInput::TaskNotice)
}

/// Runs a subagent response turn on this thread (blocking): `spec.messages` ends with the
/// response's plain user message (`chat::begin_idle_subagent_message_turn`).
pub fn run_subagent_message_turn(spec: TurnSpec) -> TurnEnd {
    run_turn_on(spec, TurnInput::SubagentMessage)
}

/// Runs a subagent's turn on this thread (blocking; `chat_subagent`): `spec.messages` is the
/// child's whole first request, its events go to `spec.tx` (not the screen's transcript).
/// Returns how it ended and what it produced (the child's answer is the text of its last step).
pub fn run_child_turn(spec: TurnSpec) -> (TurnEnd, PartList) {
    run_turn_recorded(spec, TurnInput::CoordinatorInput)
}

fn run_turn_on(spec: TurnSpec, input: TurnInput) -> TurnEnd {
    let mut spec = spec;
    offer_mcp_tools(&mut spec);
    run_turn_recorded(spec, input).0
}

/// R26 item 2: before the turn's first request the session's MCP servers settle (the
/// original's first request waits in `initializeMcp`; Escape ends the wait, and with it the
/// turn), then the tools of the connected servers are offered after the built-in and memory
/// tools (decision O5), project servers' first. The tools are taken again at every turn, as the
/// original re-lists them at a turn's start only. A subagent's turn does not come here: its
/// tools are the parent's, filtered by its profile (`chat_subagent`).
fn offer_mcp_tools(spec: &mut TurnSpec) {
    let Some(mcp) = spec.tools.session().mcp.clone() else {
        return;
    };
    if mcp.wait_ready(&spec.cancel).is_err() {
        return;
    }
    for entry in mcp.tool_entries() {
        spec.tools.register(entry);
    }
}

fn run_turn_recorded(spec: TurnSpec, input: TurnInput) -> (TurnEnd, PartList) {
    let mut spec = spec;
    // The tools ask the turn's model for their own completions (WebFetch).
    spec.tools.set_model(Arc::new(EndpointModel {
        endpoint: spec.endpoint.clone(),
        model: spec.model.clone(),
        max_tokens: spec.sampling.max_tokens,
        fetch: spec.fetch.clone(),
    }));
    // The Agent tool launches its subagents through the turn's port: the turn's endpoint,
    // model, prompter and instructions (a child's tools offer no Agent tool and get none).
    // While the turn runs, the session's background subagents ask through its prompter (the
    // CLI broker's `activeRequestPermission`); the guard ends that at the turn's end.
    let offers_agent = spec
        .tools
        .names()
        .iter()
        .any(|name| name == AGENT_TOOL_NAME);
    let _turn_prompter = match spec.tools.prompter() {
        Some(prompter) if offers_agent => {
            Some(spec.tools.session().background_agents.enter_turn(prompter))
        }
        _ => None,
    };
    if offers_agent {
        let host = SubagentHost {
            session: spec.tools.session().clone(),
            tool_names: spec.tools.names(),
            instructions: spec.tools.user_instructions(),
            prompter: spec.tools.prompter(),
            endpoint: spec.endpoint.clone(),
            model: spec.model.clone(),
            sampling: spec.sampling.clone(),
            live_stats: spec.live_stats,
            fetch: spec.fetch.clone(),
            turn: spec.turn,
            tx: spec.tx.clone(),
        };
        spec.tools
            .set_subagent_port(Arc::new(ScreenSubagentPort::new(host)));
    }
    let session = spec.tools.session().clone();
    let memory = session.memory.clone();
    let cwd = session.current_directory();
    // The built-in memory, on this worker thread before the first request: earlier turns of
    // other sessions that fit the prompt go in front of it as a meta user message (as the
    // context prefix is attached), and the prompt is stored.
    let mut remembered = None;
    if memory.is_on()
        && input == TurnInput::Prompt
        && let Some(prompt) = last_user_text(&spec.messages)
    {
        if let Some(block) = memory.context(&prompt, &session.session_id, &cwd) {
            let at = spec.messages.len().saturating_sub(1);
            spec.messages
                .insert(at, user_message(&Memory::reminder(&block)));
            post(
                &spec,
                NetEvent::Recalled {
                    turn: spec.turn,
                    block,
                },
            );
        }
        remembered = Some(prompt);
    }
    let mut step_started = Instant::now();
    let mut record = PartList::new();
    // A saved session writes the turn as it happens (prompt or notice first).
    let mut saver = Saver::new(&spec, input);
    if let Some(prompt) = remembered {
        let (memory, cwd) = (memory.clone(), cwd.clone());
        saver.hold(move |saver| {
            memory.record(Role::User, &saver.session.session_id, &cwd, &prompt);
        });
    }
    saver.input(input, &spec.messages);
    let end = turn_loop(&spec, input, &mut step_started, &mut record, &mut saver);
    saver.end(&end);
    if memory.is_on() && !saver.refused {
        record_trace(&memory, &session.session_id, &cwd, &record);
    }
    // What the reminder rules of later turns read: this input and what the turn committed (after
    // a compaction of the turn only what followed it: `ChatSession::compacted` cleared the rest).
    let mut entries = Vec::new();
    if record.after_compaction().0.is_none() {
        entries.push(input.history_entry());
    }
    entries.extend(record.reminder_entries());
    // A refused prompt left the conversation, so the rules never read it.
    if !saver.refused {
        session.extend_reminder_history(entries);
    }
    // A failed write: one error notice (the conversation holds it until the reply ends).
    for text in saver.take_notices() {
        post(&spec, NetEvent::Notice { text, error: true });
    }
    let _ = spec.tx.send(NetEvent::Ended {
        turn: spec.turn,
        millis: millis_since(step_started),
        end: end.clone(),
    });
    (end, record)
}

/// The text of the turn's prompt: the last user message.
fn last_user_text(messages: &[ModelMessage]) -> Option<String> {
    match messages.last()? {
        ModelMessage::User { content, .. } => Some(match content {
            Content::Text(text) => text.clone(),
            Content::Parts(parts) => parts
                .iter()
                .filter_map(|part| match part {
                    UserContentPart::Text(text) => Some(text.text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
        }),
        _ => None,
    }
}

/// Stores what the turn produced, in the order it happened, also for a stopped turn: each
/// thought as thinking, each call as `<Tool>\n<input as compact JSON>` and the text the model
/// read as its result, each text part as the answer.
fn record_trace(memory: &Memory, session_id: &str, cwd: &str, record: &PartList) {
    for part in &record.parts {
        match &part.kind {
            PartKind::Thought(thought) if !thought.text.trim().is_empty() => {
                memory.record(Role::Thinking, session_id, cwd, &thought.text);
            }
            PartKind::Tool(call) => {
                memory.record(
                    Role::ToolUse,
                    session_id,
                    cwd,
                    &format!(
                        "{}\n{}",
                        call.view.tool_name,
                        zc_json::stringify::to_string(&call.input)
                    ),
                );
                if let Some(result) = &call.result {
                    memory.record(Role::ToolResult, session_id, cwd, &result.content);
                }
            }
            PartKind::Text(text) if !text.text.trim().is_empty() => {
                memory.record(Role::Assistant, session_id, cwd, &text.text);
            }
            _ => {}
        }
    }
}

fn post(spec: &TurnSpec, event: NetEvent) {
    let _ = spec.tx.send(event);
}

fn millis_since(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Wall-clock milliseconds since the epoch (the times of saved parts).
fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// A reasoning or text part that is still streaming: what came so far, with the wall times of
/// its first and last piece.
struct OpenPart {
    reasoning: bool,
    text: String,
    start: i64,
    end: i64,
}

/// The turn's writer into the session store (REQUESTS R15 D): the turn's recorder when the
/// session saves (`ChatSession::store`; a test's session and a subagent's save nothing), the
/// facts each row carries, the part that is still streaming, the finish of the step whose
/// tool results are still to come, and the notice of the first failed write.
struct Saver {
    recorder: Option<TurnRecorder>,
    session: ChatSession,
    model: String,
    tool_names: Vec<String>,
    open: Option<OpenPart>,
    finish: Option<(String, StepUsage)>,
    notice: Option<String>,
    title: Option<TitleAsk>,
    /// (run 16) What a prompt's turn stores before its first request (the prompt, its memory
    /// row, the first step's reminders), held until the context check lets the request go; a
    /// prompt the guard refuses stores nothing, as the original stores nothing of a prompt a
    /// hook refuses (lanes/t18/refused_prompt_probe.ts HOOK). `None`: writes go out at once.
    held: Option<Vec<HeldWrite>>,
    /// The guard refused the prompt: nothing of the turn is kept.
    refused: bool,
    /// How many agent listing deltas the session had before the turn.
    listings: usize,
}

/// A write [`Saver::held`] keeps back.
type HeldWrite = Box<dyn FnOnce(&mut Saver)>;

impl Saver {
    fn new(spec: &TurnSpec, input: TurnInput) -> Saver {
        let session = spec.tools.session().clone();
        let holds = matches!(input, TurnInput::Prompt | TurnInput::CoordinatorInput);
        // The usage rows carry the offered tools' facts (R20 item 1); a prompt queued behind
        // this turn takes its id (R20 item 9).
        let recorder = session.store.as_ref().map(|store| {
            let mut recorder = store.begin_turn(&session.session_id);
            recorder.set_tool_metadata(spec.tools.offered_metadata());
            session.set_running_turn(recorder.turn_id());
            spec.tools.name_turn(recorder.turn_id());
            recorder
        });
        let title = match session.titles.transport() {
            TitleTransport::Off => None,
            TitleTransport::Turn => Some(spec.fetch.clone()),
            TitleTransport::Fetch(fetch) => Some(Some(fetch)),
        }
        .map(|fetch| TitleAsk {
            endpoint: spec.endpoint.clone(),
            max_tokens: spec.sampling.max_tokens,
            fetch,
        });
        Saver {
            recorder,
            model: spec.model.clone(),
            tool_names: spec.tools.names(),
            listings: session.agent_listing().len(),
            session,
            open: None,
            finish: None,
            notice: None,
            title,
            held: holds.then(Vec::new),
            refused: false,
        }
    }

    /// Runs `write` now, or once the held writes are released.
    fn hold(&mut self, write: impl FnOnce(&mut Saver) + 'static) {
        match self.held.as_mut() {
            Some(held) => held.push(Box::new(write)),
            None => write(self),
        }
    }

    /// The first request goes out (or the turn ends without the guard): the held writes are
    /// made, in their order.
    fn release(&mut self) {
        for write in self.held.take().unwrap_or_default() {
            write(self);
        }
    }

    /// The guard refused the prompt before its first request: the held writes are dropped,
    /// nothing more of the turn is stored, and a queued prompt's ledger row is settled as taken
    /// back by the user (the prompt goes to the input box).
    fn refuse(&mut self) {
        self.held = None;
        self.refused = true;
        self.recorder = None;
        self.session.truncate_agent_listing(self.listings);
        if let Some(ledger) = self.session.take_next_prompt()
            && let Some(store) = &self.session.store
        {
            store.settle_queued_prompt(
                &self.session.session_id,
                &ledger,
                crate::chat_store::QueuedPromptEnd::UserRemoved,
            );
        }
    }

    /// R20 item 5: right after the session's first prompt is saved, its title request starts
    /// on a thread of its own (the turn does not wait for it; a failure leaves the first-input
    /// title, as the original only logs it). The session keeps the thread.
    fn start_title(&mut self) {
        let (Some(recorder), Some(ask)) = (self.recorder.as_mut(), self.title.clone()) else {
            return;
        };
        let Some(seed) = recorder.take_title_seed() else {
            return;
        };
        let Some(store) = self.session.store.clone() else {
            return;
        };
        let handle = zc_rt::registry::spawn("polybius-session-title", move || {
            let _ = store.generate_session_title(&seed, |request| {
                ask_title(&ask.endpoint, ask.max_tokens, ask.fetch.clone(), request)
            });
        });
        self.session.titles.keep(handle);
    }

    /// One recorder call with the facts of now; the first failure becomes the notice (saving
    /// stops in the store, later calls write nothing).
    fn write(&mut self, op: impl FnOnce(&mut TurnRecorder, &SessionFacts) -> Result<(), String>) {
        let Some(recorder) = self.recorder.as_mut() else {
            return;
        };
        let facts = self.session.facts(&self.model, self.tool_names.clone());
        if let Err(text) = op(recorder, &facts) {
            self.notice.get_or_insert(text);
        }
    }

    /// The turn's input, before the first request: the prompt (`persistUserPrompt`, the text
    /// the screen sends) or the idle notice batch (its body, without the reminder tags).
    fn input(&mut self, input: TurnInput, messages: &[ModelMessage]) {
        let Some(text) = last_user_text(messages) else {
            return;
        };
        self.hold(move |saver| saver.write_input(input, text));
    }

    fn write_input(&mut self, input: TurnInput, text: String) {
        match input {
            // A queued prompt promotes its ledger row with its message (R20 item 9).
            TurnInput::Prompt | TurnInput::CoordinatorInput => {
                match self.session.take_next_prompt() {
                    Some(ledger) => {
                        self.write(|recorder, facts| recorder.queued_prompt(facts, &text, &ledger))
                    }
                    None => self.write(|recorder, facts| recorder.user_prompt(facts, &text)),
                }
                self.start_title();
            }
            TurnInput::TaskNotice => {
                let body = text
                    .strip_prefix("<system-reminder>\n")
                    .and_then(|rest| rest.strip_suffix("\n</system-reminder>"))
                    .unwrap_or(&text)
                    .to_string();
                self.write(|recorder, facts| recorder.task_notice(facts, &body));
            }
            // The response that opened this idle turn (`subagent_reply`, R21): its block with
            // its ids, the turn's input (the next step's parent).
            TurnInput::SubagentMessage => {
                if let Some(response) = self.session.subagent_messages.take_delivered() {
                    self.write(|recorder, facts| {
                        recorder.subagent_message(facts, &response.block, &response.ids, false)
                    });
                }
            }
        }
    }

    /// A piece of reasoning or text: it continues the open part of its kind, else the open
    /// part ends and a new one begins (the part list's own split).
    fn piece(&mut self, reasoning: bool, piece: &str) {
        if self.recorder.is_none() {
            return;
        }
        let now = wall_ms();
        if let Some(open) = self.open.as_mut()
            && open.reasoning == reasoning
        {
            open.text.push_str(piece);
            open.end = now;
            return;
        }
        self.close_part();
        self.open = Some(OpenPart {
            reasoning,
            text: piece.to_string(),
            start: now,
            end: now,
        });
    }

    /// The open part ends (tool calls begin, the step's stream ended, the user stopped it).
    fn close_part(&mut self) {
        let Some(open) = self.open.take() else {
            return;
        };
        if open.reasoning {
            self.write(|recorder, _| recorder.reasoning(&open.text, open.start, open.end));
        } else {
            self.write(|recorder, _| recorder.text(&open.text, open.start, open.end));
        }
    }

    /// The step's model request ended with the stream (R20 item 1: its `model_usage` row, so
    /// that the row's duration leaves out the step's tools).
    fn request_ended(&mut self, finish: &str, usage: &StepUsage) {
        self.write(|recorder, _| {
            recorder.model_request_ended(Some(finish), Some(usage), &UsageEnd::Completed);
            Ok(())
        });
    }

    /// The step's model request failed (a non-core error: type `Error`).
    fn request_failed(&mut self, message: &str) {
        let end = UsageEnd::Failed {
            error_type: "Error".to_string(),
            code: None,
            message: message.to_string(),
            retryable: None,
        };
        self.write(|recorder, _| {
            recorder.model_request_ended(None, None, &end);
            Ok(())
        });
    }

    /// A call's permission steps, between its running row and its result (R20 item 1).
    fn permission(&mut self, call_id: &str, steps: &[ToolPermissionStep]) {
        for step in steps {
            self.write(|recorder, _| {
                recorder.tool_permission(call_id, *step);
                Ok(())
            });
        }
    }

    /// The step's finish, written once its tool results are written (none when the stream
    /// never finished: the turn's end completes that step).
    fn finish_step(&mut self) {
        if let Some((reason, usage)) = self.finish.take() {
            self.write(|recorder, _| recorder.step_finished(&reason, &usage));
        }
    }

    /// The turn ended: a stopped turn keeps what streamed of its open part; a failed one keeps
    /// nothing of it (the original saves no part of a failed step).
    fn end(&mut self, end: &TurnEnd) {
        self.release();
        let outcome = match end {
            TurnEnd::Complete => TurnOutcome::Completed,
            TurnEnd::Stopped => {
                self.close_part();
                TurnOutcome::Interrupted
            }
            TurnEnd::Failed(message) => {
                self.open = None;
                TurnOutcome::Failed(message.clone())
            }
        };
        self.write(|recorder, _| recorder.turn_ended(outcome));
    }

    /// The notices of failed writes during the turn (at most one: saving stops after it).
    fn take_notices(&mut self) -> Vec<String> {
        let mut notices: Vec<String> = self.notice.take().into_iter().collect();
        notices.extend(self.session.take_store_notice());
        notices
    }
}

/// The token usage of a finished step as the store writes it (`toTokenUsageInfo`): absent
/// numbers are 0, the total only when the endpoint sent one.
fn step_usage(usage: &LanguageModelUsage) -> StepUsage {
    StepUsage {
        input: usage.input_tokens.unwrap_or(0),
        output: usage.output_tokens.unwrap_or(0),
        total: usage.total_tokens,
        reasoning: usage
            .reasoning_tokens
            .or(usage.output_token_details.reasoning_tokens)
            .unwrap_or(0),
        cache_read: usage.input_token_details.cache_read_tokens.unwrap_or(0),
        cache_write: usage.input_token_details.cache_write_tokens.unwrap_or(0),
    }
}

/// The loop of steps.
fn turn_loop(
    spec: &TurnSpec,
    input: TurnInput,
    step_started: &mut Instant,
    record: &mut PartList,
    saver: &mut Saver,
) -> TurnEnd {
    // R-CFG-5: a configuration that cannot run fails every turn before any request, with the
    // original's text (`Model creation failed`).
    if let Some(text) = &spec.endpoint.refusal {
        return TurnEnd::Failed(text.clone());
    }
    let mut ids = 0u64;
    let mut continuations = 0u32;
    let fetch: SharedFetch = spec.fetch.clone().unwrap_or_else(|| {
        // A long prompt can keep the server silent for minutes before the first token, so there
        // is no idle limit unless the configuration sets `modelStream.idleTimeoutMs` (R-CFG-9);
        // the user ends a turn with Escape. The configured proxy and trust roots apply.
        Arc::new(NetFetch::new(Client::new(
            spec.endpoint.network.client_options(true),
        )))
    });
    let history = spec.tools.session().reminder_history();
    // R23b: the rapid-refill tracking and the reactive attempt belong to the turn; the failures
    // in a row to the session.
    spec.tools.session().compaction().policy.begin_turn();
    loop {
        if spec.cancel.is_cancelled() {
            return TurnEnd::Stopped;
        }
        // The system reminders of this step (none while a cut answer is being continued, as
        // ZCodium skips them during output-token recovery). The screen gets them after the
        // step's start, so that its copy files them under the same step.
        let mut reminders: Vec<ReminderPart> = Vec::new();
        // The responses read in this step, in their order, for the store (R21).
        let mut responses: std::collections::VecDeque<SubagentResponse> =
            std::collections::VecDeque::new();
        if continuations == 0 {
            // R14, ZCodium's `drainPendingRuntimeCommandsForActiveLoop` (turn-loop.ts, only
            // after the turn's first request): every completion notice queued since is its own
            // user message, after the step's tool results and steered input and before the
            // step's other reminders (lanes/t3/notice_probe.ts `mid.*.mcs=false`). A notice is
            // handed out once; one that comes later waits for the next request or the screen's
            // idle delivery.
            if record.step > 1 {
                // A subagent's turn: the coordinator's messages steered in since the last
                // request (SendMessage; `drainInlineGuideForNextRequest` after the tool batch or
                // the text-only answer), each its own user message after the step's results
                // and before the notices (lanes/t3/send_message_probe.ts `S.child.2.shape`).
                reminders.extend(
                    spec.tools
                        .session()
                        .coordinator_inbox
                        .take()
                        .into_iter()
                        .map(|body| ReminderPart {
                            source: INCOMING_MESSAGE_SOURCE.to_string(),
                            body,
                        }),
                );
                // The session's subagents' responses queued since (RespondToCoordinator; the
                // same drain as the notices, `subagent_reply_steer`), each its own user message
                // after the step's results (lanes/t3/respond_probe.ts `F.parent.2.tail`). The
                // original drains responses and notices in the order they were queued; the
                // screen keeps them in two queues and puts the responses first.
                responses.extend(spec.tools.session().subagent_messages.take_all());
                reminders.extend(responses.iter().map(|response| ReminderPart {
                    source: SUBAGENT_MESSAGE_SOURCE.to_string(),
                    body: format_incoming_message(
                        &response.block,
                        RuntimeInputPresentation::SubagentReplySteer,
                    ),
                }));
                reminders.extend(
                    spec.tools
                        .session()
                        .exec
                        .take_background_task_notices()
                        .into_iter()
                        .map(|body| ReminderPart {
                            source: TASK_NOTIFICATION_SOURCE.to_string(),
                            body,
                        }),
                );
            }
            // After a compaction of this turn the rules read only what followed it.
            let mut entries = Vec::new();
            if record.after_compaction().0.is_none() {
                entries.extend(history.iter().cloned());
                entries.push(input.history_entry());
            }
            entries.extend(record.reminder_entries());
            entries.extend(reminders.iter().map(ReminderPart::history_entry));
            reminders.extend(step_reminders(spec, entries));
        }
        for reminder in &reminders {
            record.apply(PartChange::Reminder(reminder.clone()), &mut ids);
            // Saved: the agent listing with its structured delta (R15b item 1; `step_reminders`
            // has just recorded that delta as the session's last), TodoWrite's reminder and a
            // mid-turn notice (the recorder skips the rest, as the original keeps them in memory
            // only).
            if reminder.source == AGENT_LISTING_DELTA_SOURCE {
                if let Some(delta) = spec.tools.session().agent_listing().last().cloned() {
                    let body = reminder.body.clone();
                    saver.hold(move |saver| {
                        saver.write(|recorder, facts| recorder.agent_listing(facts, &delta, &body));
                    });
                }
                continue;
            }
            // A subagent's response read inside the turn: its block with its ids
            // (`subagent_reply_steer`, R21).
            if reminder.source == SUBAGENT_MESSAGE_SOURCE {
                if let Some(response) = responses.pop_front() {
                    saver.write(|recorder, facts| {
                        recorder.subagent_message(facts, &response.block, &response.ids, true)
                    });
                }
                continue;
            }
            let (source, body) = (reminder.source.clone(), reminder.body.clone());
            saver.hold(move |saver| {
                saver.write(|recorder, facts| recorder.reminder(facts, &source, &body));
            });
        }
        let mut request = turn_request(spec, input, record);
        // R23b item 3: the compaction check before every model request.
        match check_context(spec, input, &request, record, &mut ids, saver) {
            ContextCheck::Go => {}
            ContextCheck::Compacted => request = turn_request(spec, input, record),
            ContextCheck::End(end) => return end,
        }
        if record.step > 1 {
            *step_started = Instant::now();
            post(
                spec,
                NetEvent::StepStarted {
                    turn: spec.turn,
                    sent_chars: request_chars(&request),
                },
            );
        }
        for reminder in reminders {
            post(
                spec,
                NetEvent::Part {
                    turn: spec.turn,
                    change: PartChange::Reminder(reminder),
                },
            );
        }
        saver.write(|recorder, facts| recorder.step_started(facts));
        let mut step = run_step(
            spec,
            request.clone(),
            &fetch,
            *step_started,
            record,
            &mut ids,
            saver,
        );
        // R23b items 4 and 7: a request larger than the endpoint's window compacts once in the
        // step and goes again with the new history; a second overflow ends the turn.
        if let StepEnd::Failed(message) = &step
            && is_context_overflow(message)
        {
            match context_overflow(spec, input, &request, message, record, &mut ids, saver) {
                ContextCheck::End(end) => return end,
                ContextCheck::Go | ContextCheck::Compacted => {}
            }
            request = turn_request(spec, input, record);
            saver.write(|recorder, facts| recorder.step_started(facts));
            step = run_step(
                spec,
                request.clone(),
                &fetch,
                *step_started,
                record,
                &mut ids,
                saver,
            );
            if matches!(&step, StepEnd::Failed(message) if is_context_overflow(message)) {
                return TurnEnd::Failed(MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE.to_string());
            }
        }
        match step {
            StepEnd::Stopped => return TurnEnd::Stopped,
            StepEnd::Failed(message) => return TurnEnd::Failed(message),
            StepEnd::Answered { finish, raw_finish } => {
                saver.finish_step();
                match classify_output_token_continuation(
                    finish.as_deref(),
                    raw_finish.as_deref(),
                    0,
                    continuations,
                ) {
                    OutputTokenContinuationDecision::None => {
                        // A text-only answer ends the turn unless the coordinator's message
                        // waits: then the turn goes on with it as the next request's user
                        // message (turn-stop.ts, lanes/t3/send_message_probe.ts
                        // `T.child.2.shape`). The check closes the inbox when nothing waits, so
                        // a later message is refused and queued on the task instead.
                        if !spec
                            .tools
                            .session()
                            .coordinator_inbox
                            .hold_open_for_pending()
                        {
                            return TurnEnd::Complete;
                        }
                        continuations = 0;
                    }
                    OutputTokenContinuationDecision::Exhausted => {
                        return TurnEnd::Failed(OUTPUT_TOKEN_LIMIT_ERROR_MESSAGE.to_string());
                    }
                    OutputTokenContinuationDecision::Continue => {
                        continuations += 1;
                        let change =
                            PartChange::Continuation(OUTPUT_TOKEN_CONTINUE_PROMPT.to_string());
                        record.apply(change.clone(), &mut ids);
                        post(
                            spec,
                            NetEvent::Part {
                                turn: spec.turn,
                                change,
                            },
                        );
                    }
                }
            }
            StepEnd::Tools(calls) => {
                continuations = 0;
                // A result that stops the turn (a declined plan review) cancels the calls after
                // it (batch-runner.ts: the screen runs every call as its own group); user input
                // a result hands on (plan feedback) follows the step's results as a user message
                // (tool-result-settlement.ts steers it into the turn, the next request carries it).
                let mut stop_turn = false;
                let mut follow_ups: Vec<String> = Vec::new();
                for call in calls {
                    let failed = |message: &str| {
                        (
                            ModelToolResult {
                                content: message.to_string(),
                                is_error: true,
                            },
                            ToolPartPatch {
                                status: Some(ToolPartStatus::Failed),
                                error: Some(message.to_string()),
                                ..ToolPartPatch::default()
                            },
                        )
                    };
                    let outcome = if spec.cancel.is_cancelled() {
                        // Never ran: saved as the executor's cancelled result (R15b item 4: error
                        // `Tool execution cancelled`, state metadata `{}`), so a reopened session
                        // does not count it as interrupted.
                        let execution = failed_execution(
                            &call,
                            CoreErrorType::ToolCancelled,
                            "Tool execution cancelled".to_string(),
                            None,
                        );
                        saver.write(|recorder, _| recorder.tool_settled(&call.id, &execution));
                        failed("Tool execution cancelled")
                    } else if stop_turn {
                        // The batch runner's result for a call after a stopping result.
                        let execution = failed_execution(
                            &call,
                            CoreErrorType::ToolCancelled,
                            TOOL_CANCELLED_AFTER_TURN_STOP.to_string(),
                            None,
                        );
                        saver.write(|recorder, _| recorder.tool_settled(&call.id, &execution));
                        failed(TOOL_CANCELLED_AFTER_TURN_STOP)
                    } else {
                        let running = PartChange::ToolUpdate {
                            tool_call_id: call.id.clone(),
                            patch: Box::new(ToolPartPatch {
                                status: Some(ToolPartStatus::Running),
                                ..ToolPartPatch::default()
                            }),
                            result: None,
                        };
                        // The screen's row stays pending while the user is asked: it turns
                        // running when the handler starts (`progress_sink` on the executor's
                        // `tool_call_started`, BRIEF-19; the original's TUI shows `Tool Bash
                        // pending` under its approval, lanes/t3/child_view_probe.ts A4).
                        record.apply(running, &mut ids);
                        // The store: running before the permission check (also for a call that
                        // is then denied), settled with the executor's result.
                        saver.write(|recorder, _| recorder.tool_running(&call.id));
                        let outcome = spec.tools.execute(
                            &call,
                            &spec.cancel,
                            Some(progress_sink(spec.tx.clone(), spec.turn, &call.id)),
                        );
                        saver.permission(&call.id, &outcome.permission);
                        // R22: a successful Write or Edit of a saved session leaves a workspace
                        // checkpoint right after its result (`emitFileMutationCheckpoint`, in the
                        // session the call ran in: a subagent's in its own child session,
                        // lanes/t3/checkpoint_screen_probe.ts P1). A snapshot that cannot be
                        // written leaves none (the original logs that and goes on).
                        saver.write(|recorder, _| {
                            // R20 item 8 / R23: the result fields beside the result.
                            recorder.tool_settled_with(
                                &call.id,
                                &outcome.execution,
                                &outcome.fields,
                            )?;
                            recorder.workspace_checkpoint(&outcome.execution);
                            Ok(())
                        });
                        if outcome
                            .turn_control
                            .is_some_and(|control| control.stop_turn_after_result)
                        {
                            stop_turn = true;
                        }
                        if let Some(follow_up) = &outcome.follow_up {
                            // `enqueueFollowUpUserInputFromToolResult`: trimmed, never empty.
                            let input = follow_up
                                .input
                                .trim_matches(zc_json::number::is_js_whitespace);
                            if !input.is_empty() {
                                follow_ups.push(input.to_string());
                            }
                        }
                        (outcome.result, outcome.patch)
                    };
                    let done = PartChange::ToolUpdate {
                        tool_call_id: call.id.clone(),
                        patch: Box::new(outcome.1),
                        result: Some(outcome.0),
                    };
                    record.apply(done.clone(), &mut ids);
                    post(
                        spec,
                        NetEvent::Part {
                            turn: spec.turn,
                            change: done,
                        },
                    );
                }
                // The step ends once its results are in (an Escape keeps it when the stream
                // had finished).
                saver.finish_step();
                // R23b: a finished tool batch (`recordCompletedToolBatch`).
                spec.tools.session().compaction().policy.tool_batch_done();
                if stop_turn {
                    // The turn ends after the stopping result (`turnMachine.complete(...,
                    // "success")`). Not ported: input another result of the same step handed on
                    // (the original moves it to the queue of the next turn); it is dropped.
                    return if spec.cancel.is_cancelled() {
                        TurnEnd::Stopped
                    } else {
                        TurnEnd::Complete
                    };
                }
                for input in follow_ups {
                    saver.write(|recorder, facts| recorder.follow_up(facts, &input));
                    let change = PartChange::FollowUp(input);
                    record.apply(change.clone(), &mut ids);
                    post(
                        spec,
                        NetEvent::Part {
                            turn: spec.turn,
                            change,
                        },
                    );
                }
            }
        }
        record.apply(PartChange::StepStarted, &mut ids);
    }
}

/// The messages of the step's request. The first step's reminders go in front of the prompt
/// (the request projection moves attachments before the prompt they follow) but after a notice
/// turn's notice (a presented input stops them); later ones after the tool results. After a
/// compaction of this turn: the context prefix, then the compacted history and what followed
/// it (`model_messages`).
fn turn_request(spec: &TurnSpec, input: TurnInput, record: &PartList) -> Vec<ModelMessage> {
    let request = if record.after_compaction().0.is_some() {
        let prefix_len = spec.tools.prefix_len().min(spec.messages.len());
        let mut request = spec.messages[..prefix_len].to_vec();
        request.extend(record.model_messages());
        request
    } else {
        let mut request = spec.messages.clone();
        let prompt_at = match input {
            TurnInput::Prompt => request.len().saturating_sub(1),
            TurnInput::TaskNotice | TurnInput::SubagentMessage | TurnInput::CoordinatorInput => {
                request.len()
            }
        };
        request.splice(prompt_at..prompt_at, record.lead_messages());
        request.extend(record.model_messages());
        request
    };
    normalize_reasoning_history(request)
}

/// The result of a call that comes after a result that stopped the turn (batch-runner.ts
/// `TOOL_CANCELLED_AFTER_TURN_STOP`, pinned by lanes/t3/plan_review_probe.ts).
pub const TOOL_CANCELLED_AFTER_TURN_STOP: &str =
    "Tool cancelled because a previous tool result requested a turn stop.";

/// What asks for a context compaction (R23b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompactTrigger {
    /// The check before a request (`autoCompactIfNeeded`, under the user's setting R27) found
    /// the context at or above the threshold.
    Auto {
        /// The measured tokens.
        tokens: u64,
        /// The threshold they reached.
        threshold: u64,
    },
    /// The endpoint refused the request as larger than its window (once per model step).
    Reactive,
    /// `/compact [instructions]` or `/compress`.
    Manual {
        /// The trimmed instructions, when there are any.
        instructions: Option<String>,
    },
}

/// What a compaction did.
#[derive(Debug, Clone, PartialEq)]
pub enum CompactOutcome {
    /// It ran (`history` is what the conversation continues with, without the context prefix)
    /// or had nothing to do (`skipped`).
    Compacted(Box<Compacted>),
    /// It failed: the separator row reads failed with `reason`; the conversation goes on with
    /// its history (an automatic one counts a failure).
    Failed {
        /// The error's message.
        reason: String,
        /// The notice of a failed save (saving stopped), to show once.
        notice: Option<String>,
    },
    /// Escape: the row reads interrupted; no failure is counted.
    Cancelled {
        /// The notice of a failed save, to show once.
        notice: Option<String>,
    },
}

/// A compaction request (R23b part B item 1).
pub struct CompactCall<'a> {
    /// The turn it runs in: the endpoint, model, sampling and tools of the summary request, its
    /// transport, its Escape (`cancel`), its session and its prefix (`tools.prefix_len()`).
    pub spec: &'a TurnSpec,
    /// What asked for it.
    pub trigger: CompactTrigger,
    /// The messages as the next request would send them: the context prefix
    /// (`spec.tools.prefix_len()` messages), then the history.
    pub history: &'a [ModelMessage],
    /// `mid_turn` for an automatic check after the turn's first request; `None` = by trigger.
    pub phase: Option<CompactPhase>,
    /// The endpoint's error message of a reactive compaction.
    pub overflow: Option<&'a str>,
    /// The rows (the turn's recorder and the session's facts); `None` when the screen does not
    /// save.
    pub rows: Option<CompactRows<'a>>,
    /// Each status of the entry as the separator row shows it (started, retrying n/3,
    /// completed with the history, skipped, failed, interrupted).
    pub progress: &'a mut dyn FnMut(CompactionEntry),
}

/// THE compaction of the screen: the turn loop's automatic and reactive passes and the
/// `/compact` command all go through here: ONE call of lane t2's `chat_compact::compact` with
/// the summary request at the turn's endpoint (`EndpointSummaryModel`), the reminders after the
/// summary (the whole agent listing again when the tools offer Agent, the files read), the
/// session's threshold and output limit. A completed compaction resets the session's state as
/// compact-active.ts does after `replaceMessages` (`ChatSession::compacted`); every finished one
/// counts as a success of the policy, a failure (not a cancel) as a failure.
pub fn compact(call: CompactCall<'_>) -> CompactOutcome {
    let CompactCall {
        spec,
        trigger,
        history,
        phase,
        overflow,
        rows,
        progress,
    } = call;
    let session = spec.tools.session();
    let names = spec.tools.names();
    // `collectRuntimeAgentListing` after the history was replaced: the whole listing, as a
    // fresh session announces it.
    let listing = names
        .iter()
        .any(|name| name == "Agent")
        .then(|| {
            collect_runtime_agent_listing(
                &session.agent_definitions(),
                &[],
                &names,
                EMBEDDED_SEARCH_BRANCH_ENABLED,
            )
        })
        .flatten();
    let read_state = session
        .read_file_state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let (job_trigger, instructions) = match &trigger {
        CompactTrigger::Auto { .. } => (ContractCompactTrigger::Auto, None),
        CompactTrigger::Reactive => (ContractCompactTrigger::Reactive, None),
        CompactTrigger::Manual { instructions } => {
            (ContractCompactTrigger::Manual, instructions.as_deref())
        }
    };
    let job = CompactJob {
        trigger: job_trigger,
        phase,
        instructions,
        messages: history,
        prefix_len: spec.tools.prefix_len().min(history.len()),
        // R27: the user's threshold (none while automatic compaction is off).
        threshold: session.compaction().auto_threshold(),
        // R-T2-CMP-1: the user's `--max-tokens`, else a configured model's declared maximum
        // (the summary budget is then min(that, 20,000), `capCompactSummaryMaxOutputTokens`).
        max_output: spec.sampling.max_tokens.or(spec.endpoint.max_output_tokens),
        overflow,
        reminders: CompactReminders {
            agent_listing: listing
                .as_ref()
                .map(|listing| (&listing.delta, listing.content.as_str())),
            plan_file: None,
            read_file_state: Some(&read_state),
        },
    };
    let mut model = EndpointSummaryModel {
        endpoint: spec.endpoint.clone(),
        model: spec.model.clone(),
        sampling: spec.sampling.clone(),
        tools: spec.tools.tool_set(),
        fetch: spec.fetch.clone(),
    };
    let mut last: Option<CompactionEntry> = None;
    let outcome = {
        let mut status = |payload: &CompactTimelinePayload| {
            if let Some(entry) = compaction_entry(payload) {
                last = Some(entry.clone());
                progress(entry);
            }
        };
        chat_compact::compact(job, &mut model, rows, &mut status, &spec.cancel)
    };
    match outcome {
        Ok(done) => {
            if !done.skipped {
                session.compacted(listing.map(|listing| listing.delta));
                // The completed entry again, now with the history the turn goes on from.
                if let Some(entry) = last {
                    progress(CompactionEntry {
                        history: Some(project_compacted_history(done.history.clone())),
                        tokens: done.true_post_compact_tokens,
                        ..entry
                    });
                }
            }
            session.compaction().policy.record_success();
            CompactOutcome::Compacted(Box::new(done))
        }
        Err(CompactFailure { error, notice }) => match error {
            CompactActiveError::Cancelled(_) => CompactOutcome::Cancelled { notice },
            CompactActiveError::Failed(failure) => {
                session.compaction().policy.record_failure();
                CompactOutcome::Failed {
                    reason: failure.message().to_string(),
                    notice,
                }
            }
        },
    }
}

/// The separator row's entry of a compaction status (`compactTimelineMessageFromPayload`).
fn compaction_entry(payload: &CompactTimelinePayload) -> Option<CompactionEntry> {
    let value = serde_json::to_value(payload).ok()?;
    let message = compact_timeline_message_from_payload(value.as_object()?)?;
    Some(CompactionEntry {
        timeline: message.timeline?,
        history: None,
        tokens: None,
    })
}

/// What a compaction check or a reactive compaction leaves the turn with.
enum ContextCheck {
    /// Send the request as it is.
    Go,
    /// The history was compacted: build the request again.
    Compacted,
    /// The turn ends.
    End(TurnEnd),
}

/// A compaction inside the running turn (automatic or reactive): its entry joins the turn's
/// parts (drawn as the separator row; completed, it holds the history the turn goes on from),
/// its rows go into the turn's recorder.
fn turn_compaction(
    spec: &TurnSpec,
    (trigger, phase, overflow): (CompactTrigger, Option<CompactPhase>, Option<&str>),
    request: &[ModelMessage],
    record: &mut PartList,
    ids: &mut u64,
    saver: &mut Saver,
) -> ContextCheck {
    let mut progress = |entry: CompactionEntry| {
        let change = PartChange::Compaction(Box::new(entry));
        record.apply(change.clone(), ids);
        post(
            spec,
            NetEvent::Part {
                turn: spec.turn,
                change,
            },
        );
    };
    let facts = saver.session.facts(&saver.model, saver.tool_names.clone());
    let rows = saver.recorder.as_mut().map(|recorder| CompactRows {
        recorder,
        facts: &facts,
    });
    let outcome = compact(CompactCall {
        spec,
        trigger,
        history: request,
        phase,
        overflow,
        rows,
        progress: &mut progress,
    });
    let (check, notice) = match outcome {
        CompactOutcome::Compacted(done) if done.skipped => (ContextCheck::Go, done.notice),
        CompactOutcome::Compacted(done) => (ContextCheck::Compacted, done.notice),
        CompactOutcome::Failed { notice, .. } => (ContextCheck::Go, notice),
        CompactOutcome::Cancelled { notice } => (ContextCheck::End(TurnEnd::Stopped), notice),
    };
    if let Some(notice) = notice {
        saver.notice.get_or_insert(notice);
    }
    check
}

/// A `/compact` command turn (`chat::begin_compact_command` opened its entry): the session row
/// when it is the first input and no message for the command (`recorder.compact_command`), THE
/// compaction over `spec.messages` (the prefix, then the history), its statuses as
/// [`CompactionEvent::Progress`], then [`CompactionEvent::Ended`] with the answer (`Compacted`,
/// the skip text, `Compact failed`) and the turn's end (R23b part B item 4).
pub fn run_compact_command(spec: TurnSpec, line: &str, instructions: Option<String>) -> TurnEnd {
    let session = spec.tools.session().clone();
    let facts = session.facts(&spec.model, spec.tools.names());
    let mut recorder = session
        .store
        .as_ref()
        .map(|store| store.begin_turn(&session.session_id));
    let mut notice: Option<String> = None;
    let keep = |result: Result<(), String>, notice: &mut Option<String>| {
        if let Err(text) = result {
            notice.get_or_insert(text);
        }
    };
    if let Some(recorder) = recorder.as_mut() {
        keep(recorder.compact_command(&facts, line), &mut notice);
    }
    let mut progress = |entry: CompactionEntry| {
        post(
            &spec,
            NetEvent::Compaction(CompactionEvent::Progress(Box::new(entry))),
        );
    };
    let outcome = compact(CompactCall {
        spec: &spec,
        trigger: CompactTrigger::Manual { instructions },
        history: &spec.messages,
        phase: None,
        overflow: None,
        rows: recorder.as_mut().map(|recorder| CompactRows {
            recorder,
            facts: &facts,
        }),
        progress: &mut progress,
    });
    let (answer, end, saved) = match outcome {
        CompactOutcome::Compacted(done) => {
            notice = notice.or(done.notice);
            (
                Some(done.display_text.to_string()),
                TurnEnd::Complete,
                TurnOutcome::Completed,
            )
        }
        CompactOutcome::Failed {
            reason,
            notice: failed,
        } => {
            notice = notice.or(failed);
            if let Some(recorder) = recorder.as_mut() {
                recorder.compact_command_failed();
            }
            (
                Some(COMPACT_FAILED_ANSWER.to_string()),
                TurnEnd::Failed(reason),
                TurnOutcome::Failed(COMPACT_FAILED_ANSWER.to_string()),
            )
        }
        CompactOutcome::Cancelled { notice: cancelled } => {
            notice = notice.or(cancelled);
            (None, TurnEnd::Stopped, TurnOutcome::Interrupted)
        }
    };
    if let Some(recorder) = recorder.as_mut() {
        keep(recorder.turn_ended(saved), &mut notice);
    }
    notice = notice.or_else(|| session.take_store_notice());
    post(
        &spec,
        NetEvent::Compaction(CompactionEvent::Ended {
            answer,
            notice,
            end: end.clone(),
        }),
    );
    end
}

/// Runs a `/compact` command turn ([`run_compact_command`]) on its own named thread.
pub fn spawn_compact_command(spec: TurnSpec, line: String, instructions: Option<String>) {
    let name = format!("polybius-compact-{}", spec.turn);
    drop(zc_rt::registry::spawn(&name, move || {
        run_compact_command(spec, &line, instructions)
    }));
}

/// The answer of a `/compact` command that failed (the original's `Compact failed`).
pub const COMPACT_FAILED_ANSWER: &str = "Compact failed";

/// The index of the newest assistant message of a request: where the session's last answer
/// usage belongs.
fn last_assistant_index(request: &[ModelMessage]) -> Option<usize> {
    request
        .iter()
        .rposition(|message| matches!(message, ModelMessage::Assistant { .. }))
}

/// The check before every model request (turn-loop.ts `autoCompactIfNeeded`, R23b item 3,
/// under the user's setting R27): the count of `request` (the newest answer's usage plus the
/// estimate after it, else the estimate) against the setting's threshold of the session's
/// window. A due compaction goes through [`compact`] inside the turn (`mid_turn` after the
/// turn's first request). The turn ends when the rapid-refill breaker trips, when Escape stops
/// the compaction, and at the guard: a full context that may not compact (setting off, or the
/// breaker open after three failures) is not sent ([`context_full`]).
fn check_context(
    spec: &TurnSpec,
    input: TurnInput,
    request: &[ModelMessage],
    record: &mut PartList,
    ids: &mut u64,
    saver: &mut Saver,
) -> ContextCheck {
    let (decision, setting) = {
        let state = spec.tools.session().compaction();
        let last_answer = state
            .last_answer
            .zip(last_assistant_index(request))
            .map(|(usage, index)| usage.at(index));
        let decision = state.policy.decide_with_setting(DecideInput {
            history: request,
            window: state.window(),
            max_output: spec.sampling.max_tokens,
            last_answer,
        });
        (decision, state.policy.auto_compact())
    };
    let (tokens, threshold) = match decision {
        ContextDecision::Fine => {
            saver.release();
            return ContextCheck::Go;
        }
        ContextDecision::ContextFull { tokens, window } => {
            let text = context_full_text(tokens, window, setting);
            if saver.held.is_some() {
                // The prompt was not sent and goes back into the input box: nothing of it is
                // stored (run 16).
                saver.refuse();
            } else {
                // The saved turn fails with the guard's line on an assistant message of its own
                // (a reopened session shows it), as a request the endpoint refused would.
                saver.write(|recorder, facts| recorder.step_started(facts));
            }
            return context_full(spec, input, record, text);
        }
        ContextDecision::CompactDue { tokens, threshold } => (tokens, threshold),
    };
    saver.release();
    let blocked = spec
        .tools
        .session()
        .compaction()
        .policy
        .evaluate_rapid_refill()
        .should_block;
    if blocked {
        return ContextCheck::End(TurnEnd::Failed(rapid_refill_error_text()));
    }
    let phase = (record.step > 1).then_some(CompactPhase::MidTurn);
    turn_compaction(
        spec,
        (CompactTrigger::Auto { tokens, threshold }, phase, None),
        request,
        record,
        ids,
        saver,
    )
}

/// The guard (R27): the request is not sent and the turn fails with `text`
/// (`chat_compact::context_full_text`). Before the first request of a prompt turn the prompt
/// was not sent at all: [`NetEvent::ContextFull`] tells the screen to take it out of the
/// conversation and put it back into the input box (`first_request`); later in the turn the
/// turn's steps stay as they are and the reply shows the text.
fn context_full(
    spec: &TurnSpec,
    input: TurnInput,
    record: &PartList,
    text: String,
) -> ContextCheck {
    post(
        spec,
        NetEvent::ContextFull {
            turn: spec.turn,
            text: text.clone(),
            first_request: record.step <= 1
                && matches!(input, TurnInput::Prompt | TurnInput::CoordinatorInput),
        },
    );
    ContextCheck::End(TurnEnd::Failed(text))
}

/// The counts of an endpoint's overflow message (llama.cpp: "request (N tokens) exceeds the
/// available context size (M tokens)"): the first two numbers written as `(<digits> tokens)`.
pub fn overflow_counts(message: &str) -> Option<(u64, u64)> {
    let mut counts = message.split('(').skip(1).filter_map(|piece| {
        let end = piece.find(" tokens)")?;
        piece[..end].parse::<u64>().ok()
    });
    Some((counts.next()?, counts.next()?))
}

/// A request the endpoint refused as larger than its window (`isModelContextExceededError`):
/// the step's one reactive compaction through [`compact`]; `Compacted` when the same request
/// may go again with the new history, else the turn ends (Escape: stopped; otherwise with the
/// original's text, turn-errors.ts `ModelContextExceeded`).
fn context_overflow(
    spec: &TurnSpec,
    input: TurnInput,
    request: &[ModelMessage],
    message: &str,
    record: &mut PartList,
    ids: &mut u64,
    saver: &mut Saver,
) -> ContextCheck {
    let exceeded = || {
        ContextCheck::End(TurnEnd::Failed(
            MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE.to_string(),
        ))
    };
    // R27: with automatic compaction off nothing compacts; the turn ends with the guard's text,
    // counted from the endpoint's message (else from the request and the session's window).
    let off_counts = {
        let state = spec.tools.session().compaction();
        (!state.policy.reactive_allowed()).then(|| {
            overflow_counts(message).unwrap_or_else(|| {
                let last_answer = state
                    .last_answer
                    .zip(last_assistant_index(request))
                    .map(|(usage, index)| usage.at(index));
                (context_tokens(request, last_answer).tokens, state.window())
            })
        })
    };
    if let Some((tokens, window)) = off_counts {
        let text = context_full_text(tokens, window, AutoCompact::Off);
        return context_full(spec, input, record, text);
    }
    if !spec
        .tools
        .session()
        .compaction()
        .policy
        .take_reactive_attempt()
    {
        return exceeded();
    }
    match turn_compaction(
        spec,
        (CompactTrigger::Reactive, None, Some(message)),
        request,
        record,
        ids,
        saver,
    ) {
        ContextCheck::Go => exceeded(),
        other => other,
    }
}

/// The reminders the turn loop attaches before a request (turn-loop.ts), in its order: the plan
/// mode exit notice when plan mode went off since the last request, the plan mode reminder
/// (`buildRuntimeModeReminderBody`), the TodoWrite reminder when TodoWrite is offered and has not
/// been used for a while (`shouldBuildTodoReminder`, with the session's list). `entries` is the
/// history so far; each reminder joins it before the next is decided.
fn step_reminders(spec: &TurnSpec, mut entries: Vec<ReminderHistoryEntry>) -> Vec<ReminderPart> {
    let session = spec.tools.session();
    let mut reminders = Vec::new();
    let mut attach = |source: &str, body: String, entries: &mut Vec<ReminderHistoryEntry>| {
        entries.push(ReminderHistoryEntry::attachment(source));
        reminders.push(ReminderPart {
            source: source.to_string(),
            body,
        });
    };
    // The agent listing (`appendRuntimeAgentListing`, before the plan mode exit notice): every
    // agent type on the first request that offers the Agent tool, later only what changed.
    // The session's agent types (the built-ins and the loaded profiles, BRIEF-17).
    let definitions = session.agent_definitions();
    if let Some(listing) = collect_runtime_agent_listing(
        &definitions,
        &session.agent_listing(),
        &spec.tools.names(),
        EMBEDDED_SEARCH_BRANCH_ENABLED,
    ) {
        session.record_agent_listing(listing.delta);
        attach(AGENT_LISTING_DELTA_SOURCE, listing.content, &mut entries);
    }
    if session.take_plan_exit_reminder() {
        attach(
            "plan_mode_exit",
            build_plan_mode_exit_reminder_body(),
            &mut entries,
        );
    }
    let mode = session.mode();
    if let Some(body) =
        build_runtime_mode_reminder_body(&entries, mode.mode, Some(mode.plan_on()), None)
    {
        attach("runtime_mode", body, &mut entries);
    }
    if spec.tools.names().iter().any(|name| name == "TodoWrite")
        && should_build_todo_reminder(&entries)
    {
        let todos = session
            .todos
            .read_todos(&session.session_id)
            .unwrap_or_default();
        attach(
            "todo_reminder",
            build_todo_reminder_body(&todos),
            &mut entries,
        );
    }
    reminders
}

/// How one step ended.
enum StepEnd {
    /// Escape.
    Stopped,
    /// The request or the stream failed.
    Failed(String),
    /// The model answered without tool calls.
    Answered {
        finish: Option<String>,
        raw_finish: Option<String>,
    },
    /// The model called tools.
    Tools(Vec<ExecutableToolCall>),
}

/// The provider options of a request: the llama.cpp statistics fields and the user's output
/// limit (sent as `max_completion_tokens`, as the screen always sent it).
pub fn provider_options(sampling: &Sampling, live_stats: bool) -> Option<Map<String, Value>> {
    let mut fields = Map::new();
    if live_stats {
        fields.insert("timings_per_token".to_string(), Value::Bool(true));
        fields.insert("return_progress".to_string(), Value::Bool(true));
    }
    if let Some(max_tokens) = sampling.max_tokens {
        fields.insert("max_completion_tokens".to_string(), Value::from(max_tokens));
    }
    if fields.is_empty() {
        return None;
    }
    let mut options = Map::new();
    options.insert(PROVIDER_ID.to_string(), Value::Object(fields));
    Some(options)
}

/// The output budget of one step of a configured model (`turn-model-step.ts`): the normal
/// request's budget (`resolveNormalRequestMaxOutputTokens`; the user's `--max-tokens` wins over
/// the declared maximum, answer 1; else 32,000) capped by what the window leaves after the
/// request's count and 1,000 tokens (`resolveModelStepMaxOutputTokens`; the baseline when
/// nothing positive is left). The count is the compaction check's (`estimateCurrentModelInputTokens`).
fn step_max_output_tokens(spec: &TurnSpec, request: &[ModelMessage]) -> u64 {
    let baseline = spec
        .sampling
        .max_tokens
        .or(spec.endpoint.max_output_tokens)
        .filter(|tokens| *tokens > 0)
        .unwrap_or(DEFAULT_NORMAL_REQUEST_MAX_OUTPUT_TOKENS);
    let (window, last_answer) = {
        let state = spec.tools.session().compaction();
        let last_answer = state
            .last_answer
            .zip(last_assistant_index(request))
            .map(|(usage, index)| usage.at(index));
        (state.window(), last_answer)
    };
    let used = context_tokens(request, last_answer).tokens;
    match window
        .checked_sub(used)
        .and_then(|left| left.checked_sub(1_000))
    {
        Some(left) if left > 0 => baseline.min(left),
        _ => baseline,
    }
}

/// `normalizeOpenAiCompatibleSystemMessages` (adapters/src/model/system-message-compat.ts) over
/// the screen's messages: more than one leading system message becomes one, the texts joined
/// with nothing between them. Only a request goes through it; the history keeps them apart, so
/// the token estimate rounds each one up by itself.
pub fn merge_leading_system_messages(messages: Vec<ModelMessage>) -> Vec<ModelMessage> {
    let mut leading = 0;
    let mut merged = String::new();
    for message in &messages {
        let ModelMessage::System { content, .. } = message else {
            break;
        };
        merged.push_str(content);
        leading += 1;
    }
    if leading <= 1 {
        return messages;
    }
    let mut out = vec![ModelMessage::System {
        content: merged,
        provider_options: None,
    }];
    out.extend(messages.into_iter().skip(leading));
    out
}

/// The stream options of one request.
pub fn stream_options(
    spec: &TurnSpec,
    model: Arc<dyn LanguageModel>,
    request: Vec<ModelMessage>,
) -> StreamTextOptions {
    let mut options = StreamTextOptions::new(model, merge_leading_system_messages(request));
    options.allow_system_in_messages = Some(true);
    let tools = spec.tools.tool_set();
    if !tools.is_empty() {
        options.tools = Some(tools);
    }
    options.settings = CallSettings {
        temperature: spec.sampling.temperature,
        top_p: spec.sampling.top_p,
        ..CallSettings::default()
    };
    options.max_retries = Some(0.0);
    options.abort = spec.cancel.clone();
    options.provider_options = provider_options(&spec.sampling, spec.live_stats);
    options.include_raw_chunks = true;
    options
}

fn run_step(
    spec: &TurnSpec,
    request: Vec<ModelMessage>,
    fetch: &SharedFetch,
    step_started: Instant,
    record: &mut PartList,
    ids: &mut u64,
    saver: &mut Saver,
) -> StepEnd {
    spec.tools.begin_request();
    // R-CFG-9: a configured idle limit ends a stalled stream with the original's text.
    let stalled = Arc::new(AtomicBool::new(false));
    let watched: SharedFetch = match spec.endpoint.network.idle_timeout_ms {
        Some(_) => Arc::new(StallWatch {
            inner: fetch.clone(),
            stalled: stalled.clone(),
        }),
        None => fetch.clone(),
    };
    let stall_text = |message: String| -> String {
        if stalled.load(Ordering::SeqCst) {
            spec.endpoint.network.stalled_text().unwrap_or(message)
        } else {
            message
        }
    };
    // R-CFG-5: a configured model's option maps patch the body with this step's budget.
    let fetch = match spec
        .endpoint
        .option_map_fetch(watched, step_max_output_tokens(spec, &request))
    {
        Ok(fetch) => fetch,
        Err(message) => {
            saver.request_failed(&message);
            return StepEnd::Failed(message);
        }
    };
    let provider = create_openai_compatible(OpenAICompatibleProviderSettings {
        base_url: spec.endpoint.base_url.clone(),
        name: PROVIDER_ID.to_string(),
        api_key: spec.endpoint.api_key.clone(),
        headers: spec.endpoint.provider_headers(),
        fetch: Some(fetch),
        include_usage: Some(true),
        supports_structured_outputs: Some(false),
        ..OpenAICompatibleProviderSettings::default()
    });
    let model: Arc<dyn LanguageModel> = Arc::new(TimedModel {
        inner: Arc::new(provider.chat_model(&spec.model)),
        tx: spec.tx.clone(),
        turn: spec.turn,
        started: step_started,
    });
    // R23b: the session's newest answer usage is this step's once it finishes with one; a step
    // that ends without (failed, stopped) leaves none, and the next check estimates.
    spec.tools.session().compaction().last_answer = None;
    let mut result = match stream_text(stream_options(spec, model, request)) {
        Ok(result) => result,
        Err(error) => {
            let message = stall_text(error.message());
            saver.request_failed(&message);
            return StepEnd::Failed(message);
        }
    };
    let delta = |delta: Delta| {
        post(
            spec,
            NetEvent::Delta {
                turn: spec.turn,
                millis: millis_since(step_started),
                delta,
            },
        );
    };
    let mut calls: Vec<ExecutableToolCall> = Vec::new();
    let mut finish: Option<String> = None;
    let mut raw_finish: Option<String> = None;
    let mut failure: Option<String> = None;
    let mut aborted = false;
    loop {
        let part = match result.next(&spec.cancel) {
            Ok(Some(part)) => part,
            Ok(None) => break,
            Err(error) => {
                if spec.cancel.is_cancelled() || matches!(error, AiError::Cancelled(_)) {
                    aborted = true;
                } else {
                    failure = Some(error.message());
                }
                break;
            }
        };
        match part {
            TextStreamPart::ReasoningDelta { text, .. } => {
                saver.piece(true, &text);
                record.apply(PartChange::Reasoning(text.clone()), ids);
                delta(Delta::Reasoning(text));
            }
            TextStreamPart::TextDelta { text, .. } => {
                saver.piece(false, &text);
                record.apply(PartChange::Text(text.clone()), ids);
                delta(Delta::Text(text));
            }
            TextStreamPart::ToolCall(call) => {
                let call = ExecutableToolCall {
                    model_call_wrapper: None,
                    id: call.tool_call_id.clone(),
                    name: call.tool_name.clone(),
                    input: call.input.clone(),
                };
                // Pending as the model sent it, in the model's order, before any check.
                saver.close_part();
                saver.write(|recorder, _| recorder.tool_pending(&call.id, &call.name, &call.input));
                let change = PartChange::ToolCall(Box::new(spec.tools.new_call(&call)));
                record.apply(change.clone(), ids);
                post(
                    spec,
                    NetEvent::Part {
                        turn: spec.turn,
                        change,
                    },
                );
                calls.push(call);
            }
            TextStreamPart::Raw {
                raw_value: Some(raw),
            } => {
                if let Ok(deltas) = parse_chunk(&raw.to_string()) {
                    for piece in deltas {
                        if matches!(piece, Delta::Progress(_) | Delta::Timings(_)) {
                            delta(piece);
                        }
                    }
                }
            }
            TextStreamPart::FinishStep {
                finish_reason,
                raw_finish_reason,
                usage,
                ..
            } => {
                if let (Some(input), Some(output)) = (usage.input_tokens, usage.output_tokens) {
                    delta(Delta::Usage {
                        prompt_tokens: u64::try_from(input).unwrap_or(0),
                        completion_tokens: u64::try_from(output).unwrap_or(0),
                    });
                }
                let unified = finish_reason.as_str().to_string();
                let usage = step_usage(&usage);
                let count = |tokens: i64| u64::try_from(tokens).unwrap_or(0);
                spec.tools.session().compaction().last_answer = Some(AnswerUsage {
                    input: count(usage.input),
                    output: count(usage.output),
                    total: usage.total.map(count),
                });
                saver.request_ended(&unified, &usage);
                saver.finish = Some((unified.clone(), usage));
                let shown = raw_finish_reason.clone().unwrap_or_else(|| unified.clone());
                delta(Delta::Finish(shown));
                finish = Some(unified);
                raw_finish = raw_finish_reason;
            }
            TextStreamPart::Error { error } => failure = Some(error.message()),
            TextStreamPart::Abort { .. } => aborted = true,
            _ => {}
        }
    }
    record.apply(PartChange::StepFinished, ids);
    post(
        spec,
        NetEvent::Part {
            turn: spec.turn,
            change: PartChange::StepFinished,
        },
    );
    // The open part ends with the stream; a failed stream's is not saved (nor replayed).
    if failure.is_none() || aborted || spec.cancel.is_cancelled() {
        saver.close_part();
    }
    if aborted || spec.cancel.is_cancelled() {
        if calls.is_empty() {
            return StepEnd::Stopped;
        }
        // The calls are in the history already: each still gets its (cancelled) result before
        // the loop sees the abort.
        return StepEnd::Tools(calls);
    }
    if let Some(message) = failure {
        let message = stall_text(message);
        saver.request_failed(&message);
        return StepEnd::Failed(message);
    }
    if calls.is_empty() {
        StepEnd::Answered { finish, raw_finish }
    } else {
        StepEnd::Tools(calls)
    }
}

/// The event sink of a running tool: the executor's `tool_call_started` of this call turns its
/// row running (after the permission), a `tool_call_progress` event becomes the output of its
/// row (the payload's `outputPreview`, else its stdout and stderr tails). Other events are not
/// drawn.
pub fn progress_sink(tx: Sender<NetEvent>, turn: u64, tool_call_id: &str) -> ToolEventEmitter {
    let tool_call_id = tool_call_id.to_string();
    Arc::new(move |event: SessionEvent| {
        let payload = &event.payload;
        if payload.get("toolCallId").and_then(Value::as_str) != Some(tool_call_id.as_str()) {
            return;
        }
        // The call may run (its permission is settled): its row turns running.
        if event.type_ == SessionEventType::ToolCallStarted {
            let _ = tx.send(NetEvent::Part {
                turn,
                change: PartChange::ToolUpdate {
                    tool_call_id: tool_call_id.clone(),
                    patch: Box::new(ToolPartPatch {
                        status: Some(ToolPartStatus::Running),
                        ..ToolPartPatch::default()
                    }),
                    result: None,
                },
            });
            return;
        }
        if event.type_ != SessionEventType::ToolCallProgress {
            return;
        }
        // `outputPreview` is an `ExecutionOutputPreview` object (`text`, `fullText`,
        // `totalLines`, `totalBytes`, `linesEstimated`) read from the last 4 KiB of the
        // command's output file: `text` holds its last five lines, `fullText` its last hundred
        // (bash-output-preview.ts). The row shows `fullText`, the most the screen receives while
        // a command runs (BRIEF-24, the user's order; the original's main transcript shows none
        // of it, lanes/t3/bash_output_probe.ts A1 and A2). A read without text (TaskOutput's
        // waiting progress) leaves the row as it is.
        let preview = payload.get("outputPreview").and_then(|preview| {
            preview
                .get("fullText")
                .or_else(|| preview.get("text"))
                .and_then(Value::as_str)
        });
        let output = match preview {
            Some(preview) => preview.to_string(),
            None => ["stdoutTail", "stderrTail"]
                .iter()
                .filter_map(|key| payload.get(*key).and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n"),
        };
        if output.is_empty() {
            return;
        }
        let _ = tx.send(NetEvent::Part {
            turn,
            change: PartChange::ToolUpdate {
                tool_call_id: tool_call_id.clone(),
                patch: Box::new(ToolPartPatch {
                    output: Some(output),
                    ..ToolPartPatch::default()
                }),
                result: None,
            },
        });
    })
}

/// A model wrapper that reports when the response head of a request arrived.
struct TimedModel {
    inner: Arc<dyn LanguageModel>,
    tx: Sender<NetEvent>,
    turn: u64,
    started: Instant,
}

impl LanguageModel for TimedModel {
    fn provider(&self) -> &str {
        self.inner.provider()
    }

    fn model_id(&self) -> &str {
        self.inner.model_id()
    }

    fn do_generate(
        &self,
        options: CallOptions,
        cancel: &CancelToken,
    ) -> Result<GenerateResult, AiError> {
        self.inner.do_generate(options, cancel)
    }

    fn do_stream(
        &self,
        options: CallOptions,
        cancel: &CancelToken,
    ) -> Result<StreamResult, AiError> {
        let result = self.inner.do_stream(options, cancel);
        if result.is_ok() {
            let _ = self.tx.send(NetEvent::Head {
                turn: self.turn,
                millis: millis_since(self.started),
            });
        }
        result
    }
}

/// Characters of all message contents of a request (the size estimate of the prompt speed).
pub fn request_chars(messages: &[ModelMessage]) -> u64 {
    let count = |text: &str| text.chars().count() as u64;
    messages
        .iter()
        .map(|message| match message {
            ModelMessage::System { content, .. } => count(content),
            ModelMessage::User { content, .. } => match content {
                Content::Text(text) => count(text),
                Content::Parts(parts) => parts
                    .iter()
                    .map(|part| match part {
                        UserContentPart::Text(text) => count(&text.text),
                        _ => 0,
                    })
                    .sum(),
            },
            ModelMessage::Assistant { content, .. } => match content {
                Content::Text(text) => count(text),
                Content::Parts(parts) => parts
                    .iter()
                    .map(|part| match part {
                        AssistantContentPart::Text(text) => count(&text.text),
                        AssistantContentPart::Reasoning(reasoning) => count(&reasoning.text),
                        AssistantContentPart::ToolCall(call) => {
                            count(&zc_json::stringify::to_string(&call.input))
                        }
                        _ => 0,
                    })
                    .sum(),
            },
            ModelMessage::Tool { content, .. } => content
                .iter()
                .map(|part| match part {
                    ToolContentPart::ToolResult(result) => match &result.output {
                        ToolResultOutput::Text { value, .. }
                        | ToolResultOutput::ErrorText { value, .. } => count(value),
                        _ => 0,
                    },
                    _ => 0,
                })
                .sum(),
        })
        .sum()
}

const EMPTY_ASSISTANT_CONTENT_FALLBACK: &str = "(no content)";

fn assistant_parts(message: &ModelMessage) -> Option<&Vec<AssistantContentPart>> {
    match message {
        ModelMessage::Assistant {
            content: Content::Parts(parts),
            ..
        } => Some(parts),
        _ => None,
    }
}

fn has_tool_calls(parts: &[AssistantContentPart]) -> bool {
    parts
        .iter()
        .any(|part| matches!(part, AssistantContentPart::ToolCall(_)))
}

/// The structural passes of `normalizeReasoningHistory` for unsigned reasoning of one model:
/// assistant messages that hold only reasoning go, the trailing reasoning of a last assistant
/// message goes, whitespace-only assistant messages go (adjacent user messages are then merged),
/// and an empty assistant message before the end gets `(no content)`. Cross-model removal only
/// touches signed or redacted Anthropic reasoning, which an OpenAI-compatible stream never has.
pub fn normalize_reasoning_history(messages: Vec<ModelMessage>) -> Vec<ModelMessage> {
    let mut messages: Vec<ModelMessage> = messages
        .into_iter()
        .filter(|message| match assistant_parts(message) {
            Some(parts) if !has_tool_calls(parts) && !parts.is_empty() => !parts
                .iter()
                .all(|part| matches!(part, AssistantContentPart::Reasoning(_))),
            _ => true,
        })
        .collect();
    if let Some(ModelMessage::Assistant {
        content: Content::Parts(parts),
        ..
    }) = messages.last_mut()
    {
        while matches!(parts.last(), Some(AssistantContentPart::Reasoning(_))) {
            parts.pop();
        }
    }
    let before = messages.len();
    messages.retain(|message| match assistant_parts(message) {
        Some(parts) if !has_tool_calls(parts) && !parts.is_empty() => !parts.iter().all(|part| {
            matches!(part, AssistantContentPart::Text(text)
                if text.text.trim().is_empty() || text.text.trim() == EMPTY_ASSISTANT_CONTENT_FALLBACK)
        }),
        _ => true,
    });
    if messages.len() != before {
        messages = merge_adjacent_user_messages(messages);
    }
    let last = messages.len().saturating_sub(1);
    for (index, message) in messages.iter_mut().enumerate() {
        if index == last {
            break;
        }
        if let ModelMessage::Assistant {
            content: Content::Parts(parts),
            ..
        } = message
            && parts.is_empty()
        {
            parts.push(AssistantContentPart::Text(TextPart {
                text: EMPTY_ASSISTANT_CONTENT_FALLBACK.to_string(),
                provider_options: None,
            }));
        }
    }
    messages
}

fn merge_adjacent_user_messages(messages: Vec<ModelMessage>) -> Vec<ModelMessage> {
    let mut out: Vec<ModelMessage> = Vec::new();
    for message in messages {
        if let (
            Some(ModelMessage::User {
                content: previous, ..
            }),
            ModelMessage::User { content: next, .. },
        ) = (out.last_mut(), &message)
        {
            let mut blocks = user_blocks(previous);
            let next_blocks = user_blocks(next);
            if let (Some(UserContentPart::Text(last)), Some(UserContentPart::Text(_))) =
                (blocks.last_mut(), next_blocks.first())
            {
                last.text.push('\n');
            }
            blocks.extend(next_blocks);
            *previous = Content::Parts(blocks);
            continue;
        }
        out.push(message);
    }
    out
}

fn user_blocks(content: &Content<UserContentPart>) -> Vec<UserContentPart> {
    match content {
        Content::Text(text) => vec![UserContentPart::Text(TextPart {
            text: text.clone(),
            provider_options: None,
        })],
        Content::Parts(parts) => parts.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_aisdk::types::ReasoningPart;

    fn assistant(parts: Vec<AssistantContentPart>) -> ModelMessage {
        ModelMessage::Assistant {
            content: Content::Parts(parts),
            provider_options: None,
        }
    }

    fn reasoning(text: &str) -> AssistantContentPart {
        AssistantContentPart::Reasoning(ReasoningPart {
            text: text.to_string(),
            provider_options: None,
        })
    }

    fn text(text: &str) -> AssistantContentPart {
        AssistantContentPart::Text(TextPart {
            text: text.to_string(),
            provider_options: None,
        })
    }

    #[test]
    fn reasoning_only_and_blank_assistants_go_and_users_merge() {
        let user = |text: &str| ModelMessage::User {
            content: Content::Text(text.to_string()),
            provider_options: None,
        };
        let normalized = normalize_reasoning_history(vec![
            user("a"),
            assistant(vec![reasoning("only thinking")]),
            user("b"),
            assistant(vec![text("  ")]),
            user("c"),
            assistant(vec![
                reasoning("why"),
                text("answer"),
                reasoning("trailing"),
            ]),
        ]);
        assert_eq!(
            serde_json::to_value(&normalized).unwrap(),
            serde_json::json!([
                {"role": "user", "content": [{"type": "text", "text": "a\n"}, {"type": "text", "text": "b\n"}, {"type": "text", "text": "c"}]},
                {"role": "assistant", "content": [{"type": "reasoning", "text": "why"}, {"type": "text", "text": "answer"}]}
            ])
        );
    }

    /// The payload of bash.ts `emitProgressEvent`: `outputPreview` is an object whose
    /// `fullText` (the last hundred lines of the tail read) is shown (BRIEF-24), else its
    /// `text`; without it the stdout and stderr tails are; a read without any text (TaskOutput's
    /// waiting progress, lanes/t3/bash_output_probe.ts `PROGRESS.c_task`) sends nothing.
    #[test]
    fn progress_shows_the_preview_text_else_the_tails() {
        let (tx, rx) = zc_rt::mailbox();
        let sink = progress_sink(tx, 7, "call_1");
        let event = |payload: Value| SessionEvent {
            id: "e".to_string(),
            session_id: "s".to_string(),
            turn_id: None,
            type_: SessionEventType::ToolCallProgress,
            timestamp: 0,
            trace_id: "t".to_string(),
            sequence_number: 0,
            payload,
        };
        sink(event(serde_json::json!({
            "toolCallId": "call_1",
            "toolName": "Bash",
            "elapsedMs": 1000,
            "pid": 42,
            "stdoutBytes": 6,
            "stderrBytes": 4,
            "outputBytes": 10,
            "outputPreview": {"text": "a\nb", "fullText": "a\nb\n", "totalLines": 2, "totalBytes": 4, "linesEstimated": false},
            "stdoutTail": "out",
            "stderrTail": "err"
        })));
        sink(event(serde_json::json!({
            "toolCallId": "call_1",
            "outputPreview": {"text": "c"}
        })));
        sink(event(serde_json::json!({
            "toolCallId": "call_1",
            "stdoutTail": "out",
            "stderrTail": "err"
        })));
        sink(event(
            serde_json::json!({"toolCallId": "call_1", "toolName": "TaskOutput", "elapsedMs": 5}),
        ));
        sink(event(
            serde_json::json!({"toolCallId": "other", "stdoutTail": "x"}),
        ));
        let mut outputs = Vec::new();
        while let Some(NetEvent::Part {
            turn: 7,
            change: PartChange::ToolUpdate { patch, .. },
        }) = rx.try_recv()
        {
            outputs.push(patch.output.unwrap_or_default());
        }
        assert_eq!(outputs, ["a\nb\n", "c", "out\nerr"]);
    }

    #[test]
    fn the_statistics_fields_ride_on_provider_options() {
        assert_eq!(provider_options(&Sampling::default(), false), None);
        let options = provider_options(
            &Sampling {
                temperature: Some(0.5),
                top_p: None,
                max_tokens: Some(64),
            },
            true,
        )
        .unwrap();
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(options)),
            r#"{"polybius":{"timings_per_token":true,"return_progress":true,"max_completion_tokens":64}}"#
        );
    }
}
