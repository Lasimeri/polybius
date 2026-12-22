//! `chat_runtime_events`: the session events of a runtime turn (`chat_runtime`) on the chat
//! screen. The original's terminal interface folds every event into its React state with
//! `applySessionEventToState` (tui/src/app-events.ts) behind the session gate and the
//! deduplication of `app-session-event-handler.ts`; [`RuntimeView`] keeps that state (the
//! handlers' setters write it) and projects it after each event onto the fields of
//! `chat_state::Conversation` the screen already draws for the same thing.
//!
//! Setters and where they land:
//! - `setMessages`: the agent messages added since the turn began become the parts of the
//!   turn's reply (text, thought, tool rows), in order; the user message the reducer adds is
//!   not drawn again (the screen drew the prompt when the turn began).
//! - `setLiveModelText`: the streaming text, as the reply's last text part until its message
//!   lands.
//! - `setUsage`: the reply's prompt and completion tokens.
//! - `setContextUsage`: no field (the sidebar's meter reads the reply's prompt tokens).
//! - `setTodos`: `Conversation::todos` (the sidebar's list).
//! - `setStatus`, `setLastError`, `setActiveTurnId`, `setModel`, `setCacheStats`,
//!   `setNetworkRequests`, `setQueuedInputs`: kept here, not drawn (lanes/t18/STATUS.md says
//!   what the user does not see).
//!
//! Every event goes through the original's pipeline itself: `SessionEventApplier::apply_event`
//! with [`RuntimeTuiState`] as its `SessionEventApplierInput` (the session gate, the
//! deduplication, `applySessionEventToState`, `setLastEvent`; the copy is the default one,
//! `zc_tui::app_locale::default_tui_copy`).
//!
//! The transcript's tool parts carry no input and no model result (the original draws neither);
//! the screen's tool calls keep both (`chat_parts::ToolCall`), so the view takes them from the
//! events: the input from `tool_call_scheduled`, the result the model reads from
//! `tool_call_result` (`result.content`, an error when `result.success` is false) or
//! `tool_call_error` (its message, as the row shows it).

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::model::index::ModelUsageSummary;
use zc_contracts::tools::todo::TodoItem;
use zc_tui::app_event_data::usage_from_payload;
use zc_tui::app_events::{SessionEventHandlers, SetStateAction};
use zc_tui::app_locale::{TuiCopy, default_tui_copy};
use zc_tui::app_model::{
    CacheStats, ContextUsage, Message, MessageRole, NetworkRequest, QueuedInput, ThoughtStatus,
    ToolPartStatus, TranscriptPart,
};
use zc_tui::app_session_event_handler::{
    SessionEventApplier, SessionEventApplierInput, is_main_session_event,
};
use zc_tui::app_tool_components::shows_full_output;

use crate::chat_parts::{ModelToolResult, PartKind, PartList, ReplyPart, ToolCall};
use crate::chat_state::{Conversation, Item, Phase};

/// The state the original's handlers write (the React state of the terminal interface).
#[derive(Default)]
pub struct RuntimeTuiState {
    /// `messages`.
    pub messages: Vec<Message>,
    /// `liveModelText`.
    pub live_model_text: String,
    /// `status`.
    pub status: String,
    /// `lastError`.
    pub last_error: Option<String>,
    /// `activeTurnId`.
    pub active_turn_id: Option<String>,
    /// `model`.
    pub model: Option<String>,
    /// `usage`.
    pub usage: Option<ModelUsageSummary>,
    /// `contextUsage`.
    pub context_usage: ContextUsage,
    /// `cacheStats`.
    pub cache_stats: Option<CacheStats>,
    /// `networkRequests`.
    pub network_requests: Vec<NetworkRequest>,
    /// `queuedInputs`.
    pub queued_inputs: Vec<QueuedInput>,
    /// `todos`; `None` until a setter wrote them.
    pub todos: Option<Vec<TodoItem>>,
    /// `assistantMessageIdsByToolCallId`.
    pub assistant_message_ids_by_tool_call_id: HashMap<String, String>,
    /// `toolNamesById`.
    pub tool_names_by_id: HashMap<String, String>,
    /// `modifiedFileToolCallIds`.
    pub modified_file_tool_call_ids: HashSet<String>,
    /// `workspaceDirectory`.
    pub workspace_directory: Option<String>,
    /// `lastEvent` (the original's debug line: the event type).
    pub last_event: String,
    /// The main session (`getMainSessionId`).
    pub main_session_id: Option<String>,
}

impl SessionEventApplierInput for RuntimeTuiState {
    fn copy(&self) -> &'static TuiCopy {
        default_tui_copy()
    }
    fn get_main_session_id(&self) -> Option<String> {
        self.main_session_id.clone()
    }
    fn set_last_event(&mut self, event: String) {
        self.last_event = event;
    }
}

impl SessionEventHandlers for RuntimeTuiState {
    fn set_active_turn_id(&mut self, turn_id: Option<String>) {
        self.active_turn_id = turn_id;
    }
    fn set_cache_stats(&mut self, action: SetStateAction<Option<CacheStats>>) {
        self.cache_stats = action.apply(self.cache_stats.take());
    }
    fn set_context_usage(&mut self, action: SetStateAction<ContextUsage>) {
        self.context_usage = action.apply(std::mem::take(&mut self.context_usage));
    }
    fn set_last_error(&mut self, message: Option<String>) {
        self.last_error = message;
    }
    fn set_live_model_text(&mut self, action: SetStateAction<String>) {
        self.live_model_text = action.apply(std::mem::take(&mut self.live_model_text));
    }
    fn set_messages(&mut self, action: SetStateAction<Vec<Message>>) {
        self.messages = action.apply(std::mem::take(&mut self.messages));
    }
    fn set_model(&mut self, model: String) {
        self.model = Some(model);
    }
    fn set_network_requests(&mut self, action: SetStateAction<Vec<NetworkRequest>>) {
        self.network_requests = action.apply(std::mem::take(&mut self.network_requests));
    }
    fn set_queued_inputs(&mut self, action: SetStateAction<Vec<QueuedInput>>) {
        self.queued_inputs = action.apply(std::mem::take(&mut self.queued_inputs));
    }
    fn set_status(&mut self, status: String) {
        self.status = status;
    }
    fn set_todos(&mut self, action: SetStateAction<Vec<TodoItem>>) {
        let previous = self.todos.take().unwrap_or_default();
        self.todos = Some(action.apply(previous));
    }
    fn set_usage(&mut self, action: SetStateAction<Option<ModelUsageSummary>>) {
        self.usage = action.apply(self.usage.take());
    }
    fn assistant_message_ids_by_tool_call_id(&mut self) -> &mut HashMap<String, String> {
        &mut self.assistant_message_ids_by_tool_call_id
    }
    fn modified_file_tool_call_ids(&mut self) -> Option<&mut HashSet<String>> {
        Some(&mut self.modified_file_tool_call_ids)
    }
    fn tool_names_by_id(&mut self) -> &mut HashMap<String, String> {
        &mut self.tool_names_by_id
    }
    fn workspace_directory(&self) -> Option<String> {
        self.workspace_directory.clone()
    }
}

/// The reducer's state of one screen session and the projection onto its conversation.
pub struct RuntimeView {
    session_id: String,
    applier: SessionEventApplier,
    /// The handlers' state.
    pub state: RuntimeTuiState,
    /// The number of messages when the current turn began: the reply shows the ones after.
    turn_base: usize,
    /// The usage of the newest model request.
    request_usage: Option<ModelUsageSummary>,
    /// The input of each tool call (`tool_call_scheduled`), by call id.
    tool_inputs: HashMap<String, Value>,
    /// What the model reads of each settled tool call, by call id.
    tool_results: HashMap<String, ModelToolResult>,
    /// When the current turn began (the footer's stream times count from here).
    turn_started: Option<std::time::Instant>,
    /// (run 10) The turn's start in epoch milliseconds, the origin of the event times.
    turn_epoch_ms: i64,
}

/// The result the model reads of a settled call, from its `tool_call_result` or
/// `tool_call_error` payload.
fn tool_result_of(event: &SessionEvent) -> Option<(String, ModelToolResult)> {
    let payload = event.payload.as_object()?;
    let id = payload.get("toolCallId")?.as_str()?.to_string();
    let text = |value: Option<&Value>| match value {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Null) | None => None,
        Some(other) => Some(other.to_string()),
    };
    let result = match event.type_ {
        SessionEventType::ToolCallResult => {
            let result = payload.get("result")?;
            let success = result.get("success").and_then(Value::as_bool) != Some(false);
            let content = text(result.get("content"))
                .or_else(|| text(result.get("error").and_then(|e| e.get("message"))))
                .or_else(|| text(result.get("error")))
                .unwrap_or_default();
            ModelToolResult {
                content,
                is_error: !success,
            }
        }
        SessionEventType::ToolCallError => {
            let error = payload.get("error");
            let content = text(error.and_then(|e| e.get("message")))
                .or_else(|| text(payload.get("reason")))
                .unwrap_or_else(|| "Tool failed".to_string());
            ModelToolResult {
                content,
                is_error: true,
            }
        }
        _ => return None,
    };
    Some((id, result))
}

impl RuntimeView {
    /// A view of the session `session_id` working in `workspace_directory`.
    pub fn new(session_id: &str, workspace_directory: &str) -> RuntimeView {
        RuntimeView {
            session_id: session_id.to_string(),
            applier: SessionEventApplier::new(),
            state: RuntimeTuiState {
                workspace_directory: Some(workspace_directory.to_string()),
                main_session_id: Some(session_id.to_string()),
                ..RuntimeTuiState::default()
            },
            turn_base: 0,
            request_usage: None,
            tool_inputs: HashMap::new(),
            tool_results: HashMap::new(),
            turn_started: None,
            turn_epoch_ms: 0,
        }
    }

    /// The texts of the runtime's pending inputs (`queuedInputs`), oldest first: what the
    /// screen's queue panel shows on the runtime path.
    pub fn queued_texts(&self) -> Vec<String> {
        self.state
            .queued_inputs
            .iter()
            .map(|input| input.text.clone())
            .collect()
    }

    /// A turn begins: the reply shows the messages from here on.
    pub fn begin_turn(&mut self) {
        self.turn_base = self.state.messages.len();
        self.state.live_model_text.clear();
        self.request_usage = None;
        self.turn_started = Some(std::time::Instant::now());
        self.turn_epoch_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
            });
    }

    /// Folds one event of turn `turn` into the state and the reply of that turn. Returns true
    /// when something visible changed.
    pub fn apply(&mut self, chat: &mut Conversation, turn: u64, event: &SessionEvent) -> bool {
        if !is_main_session_event(event, Some(&self.session_id)) {
            return false;
        }
        self.applier.apply_event(event, &mut self.state);
        // The reply's token counts are those of its newest model request (`model_complete`),
        // as the screen's own loop counts them; the turn's `usage` sums every request.
        if event.type_ == SessionEventType::ModelComplete
            && let Some(usage) = event.payload.as_object().and_then(usage_from_payload)
        {
            self.request_usage = Some(usage);
            chat.post_compact_tokens = None;
        }
        // Run 14 (item 1b): a completed compaction's own count of the compacted context is the
        // meter (and what the guard counts from) until the next answer, as on path A
        // (`CompactionEntry::tokens`).
        if event.type_ == SessionEventType::CompactBoundary {
            chat.post_compact_tokens = event
                .payload
                .get("truePostCompactTokenCount")
                .and_then(Value::as_u64);
        }
        if event.type_ == SessionEventType::ToolCallScheduled
            && let Some(payload) = event.payload.as_object()
            && let Some(id) = payload.get("toolCallId").and_then(Value::as_str)
        {
            let input = payload.get("input").cloned().unwrap_or(Value::Null);
            self.tool_inputs.insert(id.to_string(), input);
        }
        if let Some((id, result)) = tool_result_of(event) {
            self.tool_results.insert(id, result);
        }
        self.stamp(chat, turn, event);
        // Run 4: the compaction events (`compact_started`, `compact_completed`,
        // `compact_failed`) put a timeline message into the reducer's messages
        // (`applyCompactTimelineEvent`); the screen draws it as its separator row, as path A's
        // `CompactionEvent::Progress` does (a running local row is replaced by it).
        // Run 14 (item 1c): only for a `/compact` command turn, which has no reply. In a prompt
        // turn the row is a part of the streaming reply ([`RuntimeView::project`]), as path A's
        // `PartChange::Compaction` is: an item pushed after the reply took the reply's place as
        // the last item, and every later event of the turn, the answer included, was dropped.
        let in_reply = matches!(
            chat.items.last(),
            Some(Item::Reply(reply)) if reply.turn == turn && reply.phase == Phase::Streaming
        );
        if !in_reply
            && matches!(
                event.type_,
                SessionEventType::CompactStarted
                    | SessionEventType::CompactCompleted
                    | SessionEventType::CompactFailed
            )
            && let Some(timeline) = self
                .state
                .messages
                .iter()
                .rev()
                .find_map(|message| message.timeline.clone())
        {
            chat.apply(crate::chat_client::NetEvent::Compaction(
                crate::chat_client::CompactionEvent::Progress(Box::new(
                    crate::chat_parts::CompactionEntry {
                        timeline,
                        history: None,
                        tokens: None,
                    },
                )),
            ));
        }
        if let Some(todos) = &self.state.todos {
            chat.todos = todos.clone();
        }
        self.project(chat, turn)
    }

    /// The footer's live statistics (run 2 item 6): the session events carry no per-delta
    /// milliseconds, so the reply's stream times are the times the screen applies the events,
    /// counted from the turn's start ([`RuntimeView::begin_turn`]): the response head at the
    /// stream's `start`, the first thinking or answer piece, the first answer piece, and every
    /// text or reasoning delta as one piece (the screen's own loop counts its pieces the same
    /// way). The speeds the footer derives from them are those of the screen's receipt, not of
    /// the server's stream.
    fn stamp(&self, chat: &mut Conversation, turn: u64, event: &SessionEvent) {
        // Run 10 (item 4): the request's end (`model_complete`, which carries its usage) is the
        // time path A's loop stamps at the usage piece (`total_ms`); with the usage's output
        // tokens the footer's speed is tokens over the time since the first piece, as on path
        // A. Without it a reply of one piece had no speed (measured in the whole program:
        // path A `gen 375.0 tok/s`, path B none).
        // The times are those the runtime gave its events (`SessionEvent::timestamp`), counted
        // from the turn's start: the screen applies a burst of events in one frame, so their
        // receipt times were equal and a one-piece reply had no time span.
        let millis_of = |event: &SessionEvent| {
            u64::try_from(event.timestamp.saturating_sub(self.turn_epoch_ms)).unwrap_or(0)
        };
        if event.type_ == SessionEventType::ModelComplete
            && self.turn_started.is_some()
            && let Some(Item::Reply(reply)) = chat.items.last_mut()
            && reply.turn == turn
            && reply.phase == Phase::Streaming
        {
            reply.total_ms = Some(millis_of(event));
            return;
        }
        if event.type_ != SessionEventType::ModelStreaming {
            return;
        }
        if self.turn_started.is_none() {
            return;
        }
        let Some(Item::Reply(reply)) = chat.items.last_mut() else {
            return;
        };
        if reply.turn != turn || reply.phase != Phase::Streaming {
            return;
        }
        let millis = millis_of(event);
        let kind = event
            .payload
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("");
        let has_delta = event
            .payload
            .get("delta")
            .and_then(Value::as_str)
            .is_some_and(|delta| !delta.is_empty());
        reply.first_event_ms.get_or_insert(millis);
        match kind {
            "start" => {
                reply.head_ms.get_or_insert(millis);
            }
            "text_delta" if has_delta => {
                reply.first_ms.get_or_insert(millis);
                reply.answer_ms.get_or_insert(millis);
                reply.pieces += 1;
                reply.last_ms = Some(millis);
            }
            "reasoning_delta" if has_delta => {
                reply.first_ms.get_or_insert(millis);
                reply.pieces += 1;
                reply.last_ms = Some(millis);
            }
            _ => {}
        }
    }

    /// Rebuilds the parts of the streaming reply of `turn` from the turn's messages and the
    /// live text.
    fn project(&self, chat: &mut Conversation, turn: u64) -> bool {
        let Some(Item::Reply(reply)) = chat.items.last_mut() else {
            return false;
        };
        if reply.turn != turn || reply.phase != Phase::Streaming {
            return false;
        }
        let mut parts = PartList::new();
        let mut next_id = chat.part_ids;
        let mut push = |parts: &mut PartList, kind: PartKind, step: u32| {
            next_id += 1;
            parts.parts.push(ReplyPart {
                id: next_id,
                step,
                kind,
            });
        };
        let mut step = 0;
        for message in self.state.messages.iter().skip(self.turn_base) {
            // Run 14 (item 1c): a compaction of the turn, at its place among the turn's messages.
            if let Some(timeline) = &message.timeline {
                push(
                    &mut parts,
                    PartKind::Compaction(Box::new(crate::chat_parts::CompactionEntry {
                        timeline: timeline.clone(),
                        history: None,
                        tokens: None,
                    })),
                    step.max(1),
                );
                continue;
            }
            if message.role != MessageRole::Agent {
                continue;
            }
            step += 1;
            let message_parts = message.parts.clone().unwrap_or_else(|| {
                if message.content.is_empty() {
                    Vec::new()
                } else {
                    vec![TranscriptPart::Text(
                        zc_tui::app_model::TextTranscriptPart {
                            format: None,
                            stream_projected: None,
                            text: message.content.clone(),
                        },
                    )]
                }
            });
            for part in message_parts {
                let kind = match part {
                    TranscriptPart::Text(text) => PartKind::Text(text),
                    TranscriptPart::Thought(mut thought) => {
                        if message.streaming != Some(true) {
                            thought.status = ThoughtStatus::Thought;
                        }
                        PartKind::Thought(thought)
                    }
                    TranscriptPart::Tool(view) => {
                        let id = view.tool_call_id.clone();
                        let mut call = ToolCall {
                            view: *view,
                            input: self.tool_inputs.get(&id).cloned().unwrap_or(Value::Null),
                            result: self.tool_results.get(&id).cloned(),
                        };
                        // The screen's rule (the user's order BRIEF-24, `chat_parts`'s
                        // `show_full_output`): a completed Bash or TaskOutput row shows the
                        // text the call returned; the original's live row shows none.
                        if call.view.status == ToolPartStatus::Completed
                            && shows_full_output(&call.view.tool_name)
                            && let Some(result) = &call.result
                        {
                            call.view.output = Some(result.content.clone());
                        }
                        PartKind::Tool(Box::new(call))
                    }
                };
                push(&mut parts, kind, step.max(1));
            }
        }
        if !self.state.live_model_text.is_empty() {
            push(
                &mut parts,
                PartKind::Text(zc_tui::app_model::TextTranscriptPart {
                    format: None,
                    stream_projected: Some(true),
                    text: self.state.live_model_text.clone(),
                }),
                (step + 1).max(1),
            );
        }
        parts.step = parts.parts.last().map_or(1, |part| part.step);
        if let Some(usage) = &self.request_usage {
            reply.prompt_tokens = u64::try_from(usage.input_tokens).ok();
            reply.completion_tokens = u64::try_from(usage.output_tokens).ok();
        }
        reply.parts = parts;
        chat.part_ids = next_id;
        true
    }
}

/// (run 15) The messages of a subagent's transcript (`zc_tui::app_subagent_view`, the content
/// pane's input) as the conversation the screen draws: a user message as a prompt, the agent
/// messages after it as one reply, a system message as a notice. A message without parts is its
/// text; a tool part shows the output the transcript holds.
pub fn subagent_conversation(messages: &[Message]) -> Conversation {
    let mut chat = Conversation::new(None, None);
    let mut turn = 0;
    for message in messages {
        match message.role {
            MessageRole::User => {
                turn += 1;
                chat.items.push(Item::User(message.content.clone()));
            }
            MessageRole::System => chat.items.push(Item::Notice {
                text: message.content.clone(),
                error: false,
            }),
            // A subagent's transcript has no compaction rows (its reducer adds none).
            MessageRole::Timeline => {}
            MessageRole::Agent => {
                if !matches!(chat.items.last(), Some(Item::Reply(_))) {
                    let mut reply = crate::chat_state::Reply::new(turn);
                    reply.phase = Phase::Done;
                    chat.items.push(Item::Reply(Box::new(reply)));
                }
                let Some(Item::Reply(reply)) = chat.items.last_mut() else {
                    continue;
                };
                let step = reply.parts.parts.last().map_or(0, |part| part.step) + 1;
                let text = || {
                    vec![TranscriptPart::Text(
                        zc_tui::app_model::TextTranscriptPart {
                            format: None,
                            stream_projected: message.streaming,
                            text: message.content.clone(),
                        },
                    )]
                };
                let parts = message
                    .parts
                    .clone()
                    .filter(|parts| !parts.is_empty())
                    .unwrap_or_else(text);
                for part in parts {
                    let kind = match part {
                        TranscriptPart::Text(text) => PartKind::Text(text),
                        TranscriptPart::Thought(thought) => PartKind::Thought(thought),
                        TranscriptPart::Tool(view) => PartKind::Tool(Box::new(ToolCall {
                            view: *view,
                            input: Value::Null,
                            result: None,
                        })),
                    };
                    chat.part_ids += 1;
                    reply.parts.parts.push(ReplyPart {
                        id: chat.part_ids,
                        step,
                        kind,
                    });
                }
                reply.parts.step = step;
            }
        }
    }
    chat
}

/// One entry of a runtime turn's trace for the built-in memory.
enum TraceEntry {
    Thinking(String),
    Text(String),
    Tool {
        id: String,
        name: String,
        input: Value,
        result: Option<String>,
    },
}

/// (run 5) What a runtime turn produced, in the order it happened, gathered from the main
/// session's events, so that path B stores the same trace path A's `record_trace` stores: each
/// thought as thinking, each call as `<Tool>\n<input as compact JSON>` followed by the text the
/// model read as its result, each answer text as the assistant's.
pub struct MemoryTrace {
    session_id: String,
    entries: Vec<TraceEntry>,
    thinking: String,
    text: String,
}

impl MemoryTrace {
    /// An empty trace of the session `session_id` (other sessions' events are ignored).
    pub fn new(session_id: &str) -> MemoryTrace {
        MemoryTrace {
            session_id: session_id.to_string(),
            entries: Vec::new(),
            thinking: String::new(),
            text: String::new(),
        }
    }

    fn flush(&mut self) {
        let thinking = std::mem::take(&mut self.thinking);
        if !thinking.trim().is_empty() {
            self.entries.push(TraceEntry::Thinking(thinking));
        }
        let text = std::mem::take(&mut self.text);
        if !text.trim().is_empty() {
            self.entries.push(TraceEntry::Text(text));
        }
    }

    /// Folds one session event into the trace.
    pub fn apply(&mut self, event: &SessionEvent) {
        if !is_main_session_event(event, Some(&self.session_id)) {
            return;
        }
        match event.type_ {
            SessionEventType::ModelStreaming => {
                let delta = event.payload.get("delta").and_then(Value::as_str);
                match (event.payload.get("kind").and_then(Value::as_str), delta) {
                    (Some("reasoning_delta"), Some(delta)) => self.thinking.push_str(delta),
                    (Some("text_delta"), Some(delta)) => self.text.push_str(delta),
                    _ => {}
                }
            }
            SessionEventType::ModelComplete => self.flush(),
            SessionEventType::ToolCallScheduled => {
                self.flush();
                let payload = &event.payload;
                let Some(id) = payload.get("toolCallId").and_then(Value::as_str) else {
                    return;
                };
                if self
                    .entries
                    .iter()
                    .any(|entry| matches!(entry, TraceEntry::Tool { id: seen, .. } if seen == id))
                {
                    return;
                }
                self.entries.push(TraceEntry::Tool {
                    id: id.to_string(),
                    name: payload
                        .get("toolName")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_string(),
                    input: payload.get("input").cloned().unwrap_or(Value::Null),
                    result: None,
                });
            }
            _ => {
                if let Some((id, settled)) = tool_result_of(event) {
                    for entry in &mut self.entries {
                        if let TraceEntry::Tool {
                            id: seen, result, ..
                        } = entry
                            && *seen == id
                            && result.is_none()
                        {
                            *result = Some(settled.content.clone());
                        }
                    }
                }
            }
        }
    }

    /// The trace as `(role, text)` rows in path A's order; `answer` (the turn's response) is
    /// the assistant's row when no answer text was streamed.
    pub fn rows(mut self, answer: Option<&str>) -> Vec<(crate::chat_memory::Role, String)> {
        use crate::chat_memory::Role;
        self.flush();
        let mut rows = Vec::new();
        let mut answered = false;
        for entry in self.entries {
            match entry {
                TraceEntry::Thinking(text) => rows.push((Role::Thinking, text)),
                TraceEntry::Text(text) => {
                    answered = true;
                    rows.push((Role::Assistant, text));
                }
                TraceEntry::Tool {
                    name,
                    input,
                    result,
                    ..
                } => {
                    rows.push((
                        Role::ToolUse,
                        format!("{name}\n{}", zc_json::stringify::to_string(&input)),
                    ));
                    if let Some(result) = result {
                        rows.push((Role::ToolResult, result));
                    }
                }
            }
        }
        if !answered
            && let Some(answer) = answer
            && !answer.trim().is_empty()
        {
            rows.push((Role::Assistant, answer.to_string()));
        }
        rows
    }
}
