//! Port of `apps/zcode-cli/packages/tui/src/app-events.ts`: a session event folded into the
//! TUI's state (`applySessionEventToState`, in [`reducer`]), and the part the chat screen uses
//! today: a completed TodoWrite result read back into todos (`applyToolResultEvent`'s TodoWrite
//! branch and `parseTodoItem`), see [`todos_from_tool_result`].
//!
//! The original's `SessionEventHandlers` (a bag of React state setters and three maps) is the
//! trait [`SessionEventHandlers`]: one method per setter, same names, same values. A setter
//! whose React type is `Dispatch<SetStateAction<T>>` takes a [`SetStateAction<T>`] (a value, or
//! an updater: a boxed closure over the previous value), as React's does: `setCacheStats`,
//! `setContextUsage`, `setLiveModelText`, `setMessages`, `setModifiedFiles`,
//! `setNetworkRequests`, `setQueuedInputs`, `setTodos`, `setUsage`. `setWorkflowMirror` takes
//! only an updater (`WorkflowMirrorSetter`). The plain setters (`setActiveTurnId`,
//! `setLastError`, `setModel`, `setStatus`, `setThoughtLevel`) take the value. The optional
//! members of the original (`setThoughtLevel?`, `setModifiedFiles?`, `setQueuedInputs?`,
//! `setWorkflowMirror?`, `modifiedFileToolCallIds?`, `workspaceDirectory?`) have default
//! methods that mean "absent"; `has_modified_files` and `has_workflow_mirror` say whether the
//! two setters whose absence skips work are present. `new Date()` of the network rows is
//! [`SessionEventHandlers::now_ms`] (the system clock unless a host overrides it).

use serde_json::Value;
use zc_contracts::tools::todo::{TodoItem, TodoPriority, TodoStatus};

pub use reducer::{SessionEventHandlers, SetStateAction, apply_session_event_to_state};

/// The new todo list in the result `content` of a `tool_name` call: only TodoWrite results
/// count, the content must be JSON with a `todos` array, and every item must be a todo (a list
/// with one malformed item changes nothing). Other content is normal for other tools: `None`.
pub fn todos_from_tool_result(tool_name: &str, content: &str) -> Option<Vec<TodoItem>> {
    if tool_name != "TodoWrite" || content.is_empty() {
        return None;
    }
    let parsed: Value = serde_json::from_str(content).ok()?;
    let items = parsed.get("todos")?.as_array()?;
    let todos: Vec<TodoItem> = items.iter().filter_map(parse_todo_item).collect();
    (todos.len() == items.len()).then_some(todos)
}

/// One todo: a non-empty `content`, a known `status` and `priority`.
fn parse_todo_item(value: &Value) -> Option<TodoItem> {
    let content = value
        .get("content")
        .and_then(Value::as_str)
        .filter(|content| !content.is_empty())?;
    let status = match value.get("status").and_then(Value::as_str)? {
        "pending" => TodoStatus::Pending,
        "in_progress" => TodoStatus::InProgress,
        "completed" => TodoStatus::Completed,
        _ => return None,
    };
    let priority = match value.get("priority").and_then(Value::as_str)? {
        "high" => TodoPriority::High,
        "medium" => TodoPriority::Medium,
        "low" => TodoPriority::Low,
        _ => return None,
    };
    Some(TodoItem {
        content: content.to_string(),
        status,
        priority,
    })
}

/// `applySessionEventToState` and its handlers.
pub mod reducer {
    use std::collections::{HashMap, HashSet};

    use serde_json::{Map, Value};
    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::model::index::ModelUsageSummary;
    use zc_contracts::tools::todo::TodoItem;
    use zc_i18n::types::{TuiCopy, TuiTranscriptCompactRetryingInput};

    use crate::app_compact_timeline::{
        apply_compact_timeline_event, compact_error_message, fail_latest_started_compact_timeline,
    };
    use crate::app_event_data::{
        context_window_from_payload, format_event_error, usage_from_payload,
    };
    use crate::app_locale::default_tui_copy;
    use crate::app_model::{
        CacheStats, ContextUsage, Message, MessageRole, ModifiedFileStat, NetworkRequest,
        QueuedInput,
    };
    use crate::app_model_streaming::apply_model_streaming_event;
    use crate::app_modified_files::{
        apply_modified_file_stats, modified_file_stats_from_tool_result_payload,
    };
    use crate::app_network_events::{apply_model_network_event, apply_network_request_event};
    use crate::app_queued_inputs::{remove_queued_inputs, upsert_queued_input};
    use crate::app_tool_transcript::apply_tool_transcript_event;
    use crate::app_transcript_errors::append_system_error_message;
    use crate::app_turn_complete::{
        apply_turn_complete_event, apply_turn_complete_fallback_response,
    };
    use crate::app_workflow_events::{WorkflowMirrorUpdater, apply_workflow_progress_event};
    use crate::state::{as_record, format_number, number_field, record_field, string_field};

    /// React's `SetStateAction<T>`: the next value, or an updater of the previous one.
    pub enum SetStateAction<T> {
        /// The next value.
        Value(T),
        /// The next value computed from the previous one.
        Update(Box<dyn FnOnce(T) -> T>),
    }

    impl<T> SetStateAction<T> {
        /// The next value given the previous one.
        pub fn apply(self, previous: T) -> T {
            match self {
                SetStateAction::Value(next) => next,
                SetStateAction::Update(update) => update(previous),
            }
        }
    }

    /// The state the reducer writes (`SessionEventHandlers` of the original): its setters and
    /// the maps it keeps between events.
    pub trait SessionEventHandlers {
        /// `setActiveTurnId`.
        fn set_active_turn_id(&mut self, turn_id: Option<String>);
        /// `setCacheStats`.
        fn set_cache_stats(&mut self, action: SetStateAction<Option<CacheStats>>);
        /// `setContextUsage`.
        fn set_context_usage(&mut self, action: SetStateAction<ContextUsage>);
        /// `setLastError`.
        fn set_last_error(&mut self, message: Option<String>);
        /// `setLiveModelText`.
        fn set_live_model_text(&mut self, action: SetStateAction<String>);
        /// `setMessages`.
        fn set_messages(&mut self, action: SetStateAction<Vec<Message>>);
        /// `setModel`.
        fn set_model(&mut self, model: String);
        /// `setThoughtLevel?` (absent by default).
        fn set_thought_level(&mut self, _level: String) {}
        /// Whether `setModifiedFiles` is present.
        fn has_modified_files(&self) -> bool {
            false
        }
        /// `setModifiedFiles?` (absent by default).
        fn set_modified_files(&mut self, _action: SetStateAction<Vec<ModifiedFileStat>>) {}
        /// `setNetworkRequests`.
        fn set_network_requests(&mut self, action: SetStateAction<Vec<NetworkRequest>>);
        /// `setQueuedInputs?` (absent by default).
        fn set_queued_inputs(&mut self, _action: SetStateAction<Vec<QueuedInput>>) {}
        /// `setStatus`.
        fn set_status(&mut self, status: String);
        /// `setTodos`.
        fn set_todos(&mut self, action: SetStateAction<Vec<TodoItem>>);
        /// `setUsage`.
        fn set_usage(&mut self, action: SetStateAction<Option<ModelUsageSummary>>);
        /// Whether `setWorkflowMirror` is present.
        fn has_workflow_mirror(&self) -> bool {
            false
        }
        /// `setWorkflowMirror?` (absent by default).
        fn set_workflow_mirror(&mut self, _updater: WorkflowMirrorUpdater) {}
        /// `assistantMessageIdsByToolCallId`.
        fn assistant_message_ids_by_tool_call_id(&mut self) -> &mut HashMap<String, String>;
        /// `modifiedFileToolCallIds?`.
        fn modified_file_tool_call_ids(&mut self) -> Option<&mut HashSet<String>> {
            None
        }
        /// `toolNamesById`.
        fn tool_names_by_id(&mut self) -> &mut HashMap<String, String>;
        /// `workspaceDirectory?`.
        fn workspace_directory(&self) -> Option<String> {
            None
        }
        /// The time of a network row (`new Date()`), in milliseconds since the epoch.
        fn now_ms(&self) -> i64 {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_millis() as i64)
        }
    }

    /// Folds one session event into the state (`copy` defaults to the English copy when
    /// `None`).
    pub fn apply_session_event_to_state(
        event: &SessionEvent,
        handlers: &mut dyn SessionEventHandlers,
        copy: Option<&TuiCopy>,
    ) {
        let copy = copy.unwrap_or_else(|| default_tui_copy());
        let payload = as_record(&event.payload);

        match event.type_ {
            SessionEventType::SessionCreated => {
                apply_session_created_event(payload, handlers);
            }
            SessionEventType::TurnStarted => {
                handlers.set_active_turn_id(event.turn_id.as_ref().map(ToString::to_string));
                handlers.set_status(copy.status.thinking.to_string());
            }
            SessionEventType::TurnComplete => {
                apply_turn_complete_event(payload, handlers);
                apply_turn_complete_fallback_response(payload, handlers);
                handlers.set_status(copy.status.ready.to_string());
                handlers.set_active_turn_id(None);
                handlers.set_queued_inputs(SetStateAction::Value(Vec::new()));
            }
            SessionEventType::TurnError | SessionEventType::ModelError => {
                if string_field(payload, "turnPhase") == Some("compact") {
                    apply_compact_turn_error(&event.payload, handlers);
                    handlers.set_status(copy.status.compact_failed.to_string());
                    handlers.set_queued_inputs(SetStateAction::Value(Vec::new()));
                    return;
                }
                apply_turn_error_event(payload, handlers);
                handlers.set_status(copy.status.turn_failed.to_string());
                handlers.set_queued_inputs(SetStateAction::Value(Vec::new()));
            }
            SessionEventType::TurnSteerQueued => apply_turn_steer_queued_event(payload, handlers),
            SessionEventType::TurnSteerDrained | SessionEventType::TurnSteerDiscarded => {
                apply_turn_steer_finished_event(payload, handlers);
            }
            SessionEventType::AssistantMessage => apply_assistant_message_event(payload, handlers),
            SessionEventType::ModelRequest => {
                handlers.set_status(copy.status.model_calling.to_string());
            }
            SessionEventType::ModelSelected => apply_model_selected_event(payload, handlers),
            SessionEventType::ModelStreaming => apply_model_streaming_event(payload, handlers),
            SessionEventType::StreamRecoveryStarted => {
                handlers.set_status(copy.status.recovering_stream.to_string());
            }
            SessionEventType::StreamRecoveryTailDiscarded => {
                apply_stream_recovery_tail_discarded_event(handlers, copy);
            }
            SessionEventType::StreamRecoveryRetryStarted => {
                handlers.set_status(copy.status.retrying_stream.to_string());
            }
            SessionEventType::ModelComplete => apply_model_complete_event(payload, handlers, copy),
            SessionEventType::ToolCallScheduled => {
                remember_tool_name(payload, handlers);
                apply_tool_transcript_event(event, handlers);
                let label = tool_label(payload, handlers);
                handlers.set_status((copy.status.tool_pending)(&label));
            }
            SessionEventType::ToolCallStarted | SessionEventType::ToolCallProgress => {
                remember_tool_name(payload, handlers);
                apply_tool_transcript_event(event, handlers);
                let label = tool_label(payload, handlers);
                handlers.set_status((copy.status.tool_running)(&label));
            }
            SessionEventType::ToolCallResult => {
                apply_tool_transcript_event(event, handlers);
                apply_modified_file_display_event(payload, handlers);
                apply_tool_result_event(payload, handlers, copy);
            }
            SessionEventType::ToolCallError => {
                apply_tool_transcript_event(event, handlers);
                let label = tool_label(payload, handlers);
                handlers.set_status((copy.status.tool_failed)(&label));
                handlers.set_last_error(Some(format_event_error(payload)));
            }
            SessionEventType::NetworkRequestStatus => {
                apply_network_request_event(payload, handlers);
            }
            SessionEventType::ModelNetworkStatus => {
                apply_model_network_event(payload, handlers, copy);
            }
            SessionEventType::PermissionRequested => {
                let tool_name = string_field(payload, "toolName").unwrap_or("tool");
                handlers.set_status((copy.status.permission_requested)(tool_name));
            }
            SessionEventType::PermissionResolved => {
                let tool_name = string_field(payload, "toolName").unwrap_or("tool");
                handlers.set_status((copy.status.permission_resolved)(tool_name));
            }
            SessionEventType::SessionResumed => {
                handlers.set_status(copy.status.session_resumed.to_string());
                handlers.set_queued_inputs(SetStateAction::Value(Vec::new()));
            }
            SessionEventType::SessionCompacted => {
                handlers.set_status(copy.status.compacted.to_string());
            }
            SessionEventType::CompactStarted => {
                apply_compact_timeline(payload, handlers);
                let status = if string_field(payload, "status") == Some("retrying") {
                    (copy.transcript.compact.retrying)(&TuiTranscriptCompactRetryingInput {
                        attempt: number_field(payload, "attempt").unwrap_or(0.0) as i64,
                        max_attempts: number_field(payload, "maxAttempts").unwrap_or(0.0) as i64,
                    })
                } else {
                    copy.status.compacting.to_string()
                };
                handlers.set_status(status);
            }
            SessionEventType::CompactCompleted => {
                apply_compact_timeline(payload, handlers);
                let status = if string_field(payload, "status") == Some("skipped") {
                    copy.transcript.compact.skipped
                } else {
                    copy.status.compacted
                };
                handlers.set_status(status.to_string());
            }
            SessionEventType::CompactFailed => {
                apply_compact_timeline(payload, handlers);
                handlers.set_status(copy.status.compact_failed.to_string());
                handlers.set_last_error(string_field(payload, "reason").map(str::to_string));
            }
            SessionEventType::TargetChanged => {
                let action = string_field(payload, "action").unwrap_or("changed");
                handlers.set_status((copy.status.target_changed)(action));
            }
            // dwf live run state: without this case the event falls into default and is
            // silently dropped. The reduction goes through the shared reducer.
            SessionEventType::DynamicWorkflowRunProgress => {
                apply_workflow_progress_event(&event.payload, handlers);
            }
            _ => {}
        }
    }

    /// `applyCompactTimelineEvent(payload, setMessages)`.
    fn apply_compact_timeline(
        payload: &Map<String, Value>,
        handlers: &mut dyn SessionEventHandlers,
    ) {
        let payload = payload.clone();
        handlers.set_messages(SetStateAction::Update(Box::new(move |mut current| {
            apply_compact_timeline_event(&payload, &mut current);
            current
        })));
    }

    /// `applyCompactTurnErrorEvent(payload, setLastError, setMessages)` over the handlers (the
    /// port's [`crate::app_compact_timeline::apply_compact_turn_error_event`] writes into
    /// references; this is the same body with the two setters).
    fn apply_compact_turn_error(payload: &Value, handlers: &mut dyn SessionEventHandlers) {
        let message = compact_error_message(payload);
        handlers.set_last_error(Some(message.clone()));
        handlers.set_messages(SetStateAction::Update(Box::new(move |current| {
            fail_latest_started_compact_timeline(current, &message)
        })));
    }

    fn apply_turn_steer_queued_event(
        payload: &Map<String, Value>,
        handlers: &mut dyn SessionEventHandlers,
    ) {
        let id = string_field(payload, "pendingInputId");
        let text = string_field(payload, "inputPreview").or_else(|| string_field(payload, "input"));
        let (Some(id), Some(text)) = (id, text) else {
            return;
        };
        let input = QueuedInput {
            id: id.to_string(),
            text: text.to_string(),
        };
        handlers.set_queued_inputs(SetStateAction::Update(Box::new(move |current| {
            upsert_queued_input(&current, input, true)
        })));
    }

    fn apply_turn_steer_finished_event(
        payload: &Map<String, Value>,
        handlers: &mut dyn SessionEventHandlers,
    ) {
        let ids = string_array_field(payload, "pendingInputIds");
        handlers.set_queued_inputs(SetStateAction::Update(Box::new(move |current| {
            remove_queued_inputs(&current, &ids)
        })));
    }

    fn string_array_field(payload: &Map<String, Value>, key: &str) -> Vec<String> {
        payload
            .get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn apply_assistant_message_event(
        payload: &Map<String, Value>,
        handlers: &mut dyn SessionEventHandlers,
    ) {
        let Some(content) = string_field(payload, "content") else {
            return;
        };
        let content = content.to_string();
        handlers.set_messages(SetStateAction::Update(Box::new(move |mut current| {
            current.push(Message {
                content,
                id: None,
                parts: None,
                role: MessageRole::Agent,
                stream_projected: None,
                streaming: None,
                timeline: None,
            });
            current
        })));
    }

    fn apply_turn_error_event(
        payload: &Map<String, Value>,
        handlers: &mut dyn SessionEventHandlers,
    ) {
        let message = format_event_error(payload);
        handlers.set_last_error(Some(message.clone()));
        handlers.set_messages(SetStateAction::Update(Box::new(move |current| {
            append_system_error_message(current, &message)
        })));
    }

    fn apply_session_created_event(
        payload: &Map<String, Value>,
        handlers: &mut dyn SessionEventHandlers,
    ) {
        let Some(context_window) = context_window_from_payload(payload) else {
            return;
        };
        handlers.set_context_usage(SetStateAction::Update(Box::new(move |current| {
            ContextUsage {
                context_window: Some(context_window as u64),
                ..current
            }
        })));
    }

    fn apply_model_selected_event(
        payload: &Map<String, Value>,
        handlers: &mut dyn SessionEventHandlers,
    ) {
        let model_selection = record_field(payload, "modelSelection");
        let provider_id = string_field(model_selection, "providerId");
        let Some(model_id) = string_field(model_selection, "modelId")
            .or_else(|| string_field(model_selection, "id"))
            .or_else(|| string_field(model_selection, "model"))
        else {
            return;
        };
        handlers.set_model(match provider_id {
            Some(provider_id) => format!("{provider_id}/{model_id}"),
            None => model_id.to_string(),
        });
        let options = record_field(model_selection, "options");
        handlers.set_thought_level(
            string_field(options, "reasoningLevel")
                .unwrap_or("")
                .to_string(),
        );
    }

    fn apply_model_complete_event(
        payload: &Map<String, Value>,
        handlers: &mut dyn SessionEventHandlers,
        copy: &TuiCopy,
    ) {
        let next_usage = usage_from_payload(payload);
        if let Some(next_usage) = next_usage {
            handlers.set_usage(SetStateAction::Value(Some(next_usage)));
            if next_usage.input_tokens > 0 {
                let input_tokens = next_usage.input_tokens as u64;
                handlers.set_context_usage(SetStateAction::Update(Box::new(move |current| {
                    ContextUsage {
                        context_used: Some(input_tokens),
                        ..current
                    }
                })));
            }
        }
        handlers.set_status(match next_usage {
            Some(usage) => (copy.model.response_received_with_tokens)(&format_number(
                usage.total_tokens as f64,
            )),
            None => copy.model.response_received.to_string(),
        });
    }

    fn apply_stream_recovery_tail_discarded_event(
        handlers: &mut dyn SessionEventHandlers,
        copy: &TuiCopy,
    ) {
        handlers.set_live_model_text(SetStateAction::Value(String::new()));
        handlers.set_status(copy.status.interrupted_stream_discarded.to_string());
    }

    fn remember_tool_name(payload: &Map<String, Value>, handlers: &mut dyn SessionEventHandlers) {
        if let (Some(tool_call_id), Some(tool_name)) = (
            string_field(payload, "toolCallId"),
            string_field(payload, "toolName"),
        ) {
            handlers
                .tool_names_by_id()
                .insert(tool_call_id.to_string(), tool_name.to_string());
        }
    }

    fn tool_label(payload: &Map<String, Value>, handlers: &mut dyn SessionEventHandlers) -> String {
        if let Some(tool_name) = string_field(payload, "toolName") {
            return tool_name.to_string();
        }
        string_field(payload, "toolCallId")
            .and_then(|id| handlers.tool_names_by_id().get(id).cloned())
            .unwrap_or_else(|| "tool".to_string())
    }

    fn apply_tool_result_event(
        payload: &Map<String, Value>,
        handlers: &mut dyn SessionEventHandlers,
        copy: &TuiCopy,
    ) {
        let tool_name = tool_label(payload, handlers);
        handlers.set_status((copy.status.tool_completed)(&tool_name));
        let result = record_field(payload, "result");
        let Some(content) = string_field(result, "content") else {
            return;
        };
        // Non-JSON tool content is normal for most tools.
        if let Some(todos) = super::todos_from_tool_result(&tool_name, content) {
            handlers.set_todos(SetStateAction::Value(todos));
        }
    }

    fn apply_modified_file_display_event(
        payload: &Map<String, Value>,
        handlers: &mut dyn SessionEventHandlers,
    ) {
        if !handlers.has_modified_files() {
            return;
        }
        let Some(tool_call_id) = string_field(payload, "toolCallId") else {
            return;
        };
        if handlers
            .modified_file_tool_call_ids()
            .is_some_and(|ids| ids.contains(tool_call_id))
        {
            return;
        }
        let workspace_directory = handlers.workspace_directory();
        let stats =
            modified_file_stats_from_tool_result_payload(payload, workspace_directory.as_deref());
        if stats.is_empty() {
            return;
        }
        if let Some(ids) = handlers.modified_file_tool_call_ids() {
            ids.insert(tool_call_id.to_string());
        }
        handlers.set_modified_files(SetStateAction::Update(Box::new(move |current| {
            apply_modified_file_stats(&current, &stats)
        })));
    }
}

#[cfg(test)]
mod reducer_tests {
    use std::collections::{HashMap, HashSet};

    use serde::Serialize;
    use serde_json::{Value, json};
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::model::index::ModelUsageSummary;
    use zc_contracts::tools::todo::TodoItem;

    use super::reducer::{SessionEventHandlers, SetStateAction, apply_session_event_to_state};
    use crate::app_model::{
        CacheStats, ContextUsage, Message, ModifiedFileStat, NetworkRequest, QueuedInput,
    };
    use crate::app_workflow_events::WorkflowMirrorUpdater;

    /// Every setter call as `[name, value]`; an updater is applied to the recorded previous
    /// value (lanes/t16/reducer_probe.ts records the original the same way).
    #[derive(Default)]
    struct Recorder {
        calls: Vec<Value>,
        cache_stats: Option<CacheStats>,
        context_usage: ContextUsage,
        live_model_text: String,
        messages: Vec<Message>,
        modified_files: Vec<ModifiedFileStat>,
        network_requests: Vec<NetworkRequest>,
        queued_inputs: Vec<QueuedInput>,
        todos: Vec<TodoItem>,
        usage: Option<ModelUsageSummary>,
        assistant_message_ids: HashMap<String, String>,
        modified_file_tool_call_ids: HashSet<String>,
        tool_names: HashMap<String, String>,
    }

    fn record<T: Serialize + Default>(
        calls: &mut Vec<Value>,
        name: &str,
        slot: &mut T,
        action: SetStateAction<T>,
    ) {
        *slot = action.apply(std::mem::take(slot));
        calls.push(json!([
            name,
            serde_json::to_value(&*slot).expect("state serializes")
        ]));
    }

    impl SessionEventHandlers for Recorder {
        fn set_active_turn_id(&mut self, turn_id: Option<String>) {
            self.calls.push(json!(["setActiveTurnId", turn_id]));
        }
        fn set_cache_stats(&mut self, action: SetStateAction<Option<CacheStats>>) {
            record(
                &mut self.calls,
                "setCacheStats",
                &mut self.cache_stats,
                action,
            );
        }
        fn set_context_usage(&mut self, action: SetStateAction<ContextUsage>) {
            record(
                &mut self.calls,
                "setContextUsage",
                &mut self.context_usage,
                action,
            );
        }
        fn set_last_error(&mut self, message: Option<String>) {
            self.calls.push(json!(["setLastError", message]));
        }
        fn set_live_model_text(&mut self, action: SetStateAction<String>) {
            record(
                &mut self.calls,
                "setLiveModelText",
                &mut self.live_model_text,
                action,
            );
        }
        fn set_messages(&mut self, action: SetStateAction<Vec<Message>>) {
            record(&mut self.calls, "setMessages", &mut self.messages, action);
        }
        fn set_model(&mut self, model: String) {
            self.calls.push(json!(["setModel", model]));
        }
        fn set_thought_level(&mut self, level: String) {
            self.calls.push(json!(["setThoughtLevel", level]));
        }
        fn has_modified_files(&self) -> bool {
            true
        }
        fn set_modified_files(&mut self, action: SetStateAction<Vec<ModifiedFileStat>>) {
            record(
                &mut self.calls,
                "setModifiedFiles",
                &mut self.modified_files,
                action,
            );
        }
        fn set_network_requests(&mut self, action: SetStateAction<Vec<NetworkRequest>>) {
            record(
                &mut self.calls,
                "setNetworkRequests",
                &mut self.network_requests,
                action,
            );
        }
        fn set_queued_inputs(&mut self, action: SetStateAction<Vec<QueuedInput>>) {
            record(
                &mut self.calls,
                "setQueuedInputs",
                &mut self.queued_inputs,
                action,
            );
        }
        fn set_status(&mut self, status: String) {
            self.calls.push(json!(["setStatus", status]));
        }
        fn set_todos(&mut self, action: SetStateAction<Vec<TodoItem>>) {
            record(&mut self.calls, "setTodos", &mut self.todos, action);
        }
        fn set_usage(&mut self, action: SetStateAction<Option<ModelUsageSummary>>) {
            record(&mut self.calls, "setUsage", &mut self.usage, action);
        }
        fn has_workflow_mirror(&self) -> bool {
            true
        }
        fn set_workflow_mirror(&mut self, _updater: WorkflowMirrorUpdater) {
            self.calls.push(json!(["setWorkflowMirror", null]));
        }
        fn assistant_message_ids_by_tool_call_id(&mut self) -> &mut HashMap<String, String> {
            &mut self.assistant_message_ids
        }
        fn modified_file_tool_call_ids(&mut self) -> Option<&mut HashSet<String>> {
            Some(&mut self.modified_file_tool_call_ids)
        }
        fn tool_names_by_id(&mut self) -> &mut HashMap<String, String> {
            &mut self.tool_names
        }
        fn workspace_directory(&self) -> Option<String> {
            Some("/work/probe".to_string())
        }
        fn now_ms(&self) -> i64 {
            0
        }
    }

    /// The recorded streams of lanes/t16/record_streams_probe.ts, through the reducer, give the
    /// calls lanes/t16/reducer_probe.ts recorded from the original, call for call.
    #[test]
    fn recorded_streams_give_the_originals_calls() {
        let streams: serde_json::Map<String, Value> = serde_json::from_str(include_str!(
            "../../../lanes/t16/session_event_streams.json"
        ))
        .expect("the stream fixture is JSON");
        let expected: serde_json::Map<String, Value> =
            serde_json::from_str(include_str!("../../../lanes/t16/reducer_calls.json"))
                .expect("the call fixture is JSON");
        assert_eq!(streams.len(), expected.len());
        for (label, events) in &streams {
            let mut recorder = Recorder::default();
            for event in events.as_array().expect("a stream is a list") {
                let event: SessionEvent =
                    serde_json::from_value(event.clone()).expect("a recorded session event");
                apply_session_event_to_state(&event, &mut recorder, None);
            }
            let want = expected[label].as_array().expect("calls are a list");
            for (index, (got, want)) in recorder.calls.iter().zip(want).enumerate() {
                assert_eq!(got, want, "stream {label}, call {index}");
            }
            assert_eq!(
                recorder.calls.len(),
                want.len(),
                "stream {label}: call count"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_todo_write_lists_change_the_sidebar() {
        let content = r#"{"oldTodos":[],"todos":[{"content":"ship","status":"pending","priority":"medium"}],"summary":{"total":1,"pending":1,"inProgress":0,"completed":0}}"#;
        assert_eq!(
            todos_from_tool_result("TodoWrite", content),
            Some(vec![TodoItem {
                content: "ship".to_string(),
                status: TodoStatus::Pending,
                priority: TodoPriority::Medium,
            }])
        );
        assert_eq!(todos_from_tool_result("TodoRead", content), None);
        assert_eq!(todos_from_tool_result("TodoWrite", "not json"), None);
        assert_eq!(
            todos_from_tool_result(
                "TodoWrite",
                r#"{"todos":[{"content":"a","status":"pending","priority":"medium"},{"content":"b","status":"later","priority":"low"}]}"#
            ),
            None
        );
        assert_eq!(
            todos_from_tool_result("TodoWrite", r#"{"todos":[]}"#),
            Some(Vec::new())
        );
    }
}
