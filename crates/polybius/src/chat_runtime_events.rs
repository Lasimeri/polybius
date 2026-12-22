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
//! The original's `SessionEventApplierInput` needs the copy type of zc-i18n, which this crate
//! cannot name (no dependency edge; lanes/t18/REQUESTS.md R-T18-2): [`RuntimeView::apply`] runs
//! the same pipeline from its public pieces (`is_main_session_event`, `remember_session_event`,
//! `apply_session_event_to_state` with the default copy), without `setLastEvent`.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::model::index::ModelUsageSummary;
use zc_contracts::tools::todo::TodoItem;
use zc_tui::app_event_data::usage_from_payload;
use zc_tui::app_events::{SessionEventHandlers, SetStateAction, apply_session_event_to_state};
use zc_tui::app_model::{
    CacheStats, ContextUsage, Message, MessageRole, NetworkRequest, QueuedInput, ThoughtStatus,
    TranscriptPart,
};
use zc_tui::app_session_event_handler::{
    AppliedSessionEventIds, is_main_session_event, remember_session_event,
};

use crate::chat_parts::{PartKind, PartList, ReplyPart, ToolCall};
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
    applied: AppliedSessionEventIds,
    /// The handlers' state.
    pub state: RuntimeTuiState,
    /// The number of messages when the current turn began: the reply shows the ones after.
    turn_base: usize,
    /// The usage of the newest model request.
    request_usage: Option<ModelUsageSummary>,
}

impl RuntimeView {
    /// A view of the session `session_id` working in `workspace_directory`.
    pub fn new(session_id: &str, workspace_directory: &str) -> RuntimeView {
        RuntimeView {
            session_id: session_id.to_string(),
            applied: AppliedSessionEventIds::default(),
            state: RuntimeTuiState {
                workspace_directory: Some(workspace_directory.to_string()),
                ..RuntimeTuiState::default()
            },
            turn_base: 0,
            request_usage: None,
        }
    }

    /// A turn begins: the reply shows the messages from here on.
    pub fn begin_turn(&mut self) {
        self.turn_base = self.state.messages.len();
        self.state.live_model_text.clear();
        self.request_usage = None;
    }

    /// Folds one event of turn `turn` into the state and the reply of that turn. Returns true
    /// when something visible changed.
    pub fn apply(&mut self, chat: &mut Conversation, turn: u64, event: &SessionEvent) -> bool {
        if !is_main_session_event(event, Some(&self.session_id)) {
            return false;
        }
        if !remember_session_event(&mut self.applied, event) {
            return false;
        }
        apply_session_event_to_state(event, &mut self.state, None);
        // The reply's token counts are those of its newest model request (`model_complete`),
        // as the screen's own loop counts them; the turn's `usage` sums every request.
        if event.type_ == SessionEventType::ModelComplete
            && let Some(usage) = event.payload.as_object().and_then(usage_from_payload)
        {
            self.request_usage = Some(usage);
        }
        if let Some(todos) = &self.state.todos {
            chat.todos = todos.clone();
        }
        self.project(chat, turn)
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
        let agent = self
            .state
            .messages
            .iter()
            .skip(self.turn_base)
            .filter(|message| message.role == MessageRole::Agent);
        for message in agent {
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
                    TranscriptPart::Tool(view) => PartKind::Tool(Box::new(ToolCall {
                        view: *view,
                        input: Value::Null,
                        result: None,
                    })),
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
