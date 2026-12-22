//! Port of `apps/zcode-cli/packages/tui/src/app-subagent-transcript.ts`: the transcript of one
//! subagent: its saved messages with the retained events replayed over them, then its live
//! events.
//!
//! Difference: the original returns the same object when an event changes nothing;
//! [`apply_subagent_transcript_event`] changes the state in place and tells whether it did.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::model::index::ModelUsageSummary;
use zc_contracts::tools::todo::TodoItem;

use crate::app_events::{SessionEventHandlers, SetStateAction};
use crate::app_model::{
    CacheStats, ContextUsage, Message, MessageRole, NetworkRequest, TranscriptPart,
};
use crate::app_model_streaming::apply_model_streaming_event;
use crate::app_subagent_events::is_subagent_tool_mirror;
use crate::app_submit::append_agent_result;
use crate::app_tool_transcript::apply_tool_transcript_event;
use crate::app_transcript_stream::finalize_stream_projected_messages;
use crate::state::{as_record, string_field};
use crate::types::{TuiSubagentTranscriptSnapshot, TuiSubmitPromptResult};

/// `SubagentTranscript`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SubagentTranscript {
    /// The child session.
    pub session_id: String,
    /// The last event applied.
    pub sequence_number: i64,
    /// The transcript.
    pub messages: Vec<Message>,
    /// Answer text that streams without a message of its own.
    pub live_model_text: String,
    /// The tools by call id.
    pub tool_names_by_id: HashMap<String, String>,
    /// The assistant messages by call id.
    pub assistant_message_ids_by_tool_call_id: HashMap<String, String>,
}

/// `hydrateSubagentTranscript`: the transcript of a snapshot.
pub fn hydrate_subagent_transcript(
    snapshot: &TuiSubagentTranscriptSnapshot,
    workspace_directory: Option<&str>,
) -> SubagentTranscript {
    let mut state = SubagentTranscript {
        session_id: snapshot.session_id.clone(),
        messages: append_agent_result(
            Vec::new(),
            &TuiSubmitPromptResult {
                restored_messages: Some(snapshot.messages.clone()),
                ..TuiSubmitPromptResult::default()
            },
            workspace_directory,
        ),
        ..SubagentTranscript::default()
    };
    let replay_ids: HashSet<&str> = snapshot
        .replay_message_ids
        .iter()
        .map(String::as_str)
        .collect();
    for event in &snapshot.events {
        // Completed replies already exist in the saved history. Replaying historical
        // turn_complete or assistant_message events would append earlier turns a second time.
        if event.type_ != SessionEventType::ModelStreaming && !is_tool_call_event(event) {
            continue;
        }
        // Completed history without retained stream events is already in the messages.
        if event.type_ == SessionEventType::ModelStreaming
            && !event
                .payload
                .get("assistantMessageId")
                .and_then(Value::as_str)
                .is_some_and(|id| replay_ids.contains(id))
        {
            continue;
        }
        apply_subagent_transcript_event(&mut state, event, workspace_directory);
    }
    state.sequence_number = snapshot.sequence_number;
    state
}

/// `event.type.startsWith("tool_call_")`.
fn is_tool_call_event(event: &SessionEvent) -> bool {
    event.type_.as_str().starts_with("tool_call_")
}

/// `applySubagentTranscriptEvent`: one live event. This reducer can change only transcript data;
/// it has no control over the input box or the runtime. Returns whether the event was admitted
/// (it is the child's, no tool mirror, and newer than what was applied).
pub fn apply_subagent_transcript_event(
    state: &mut SubagentTranscript,
    event: &SessionEvent,
    workspace_directory: Option<&str>,
) -> bool {
    if event.session_id.as_str() != state.session_id
        || is_subagent_tool_mirror(event)
        || event.sequence_number <= state.sequence_number
    {
        return false;
    }
    state.sequence_number = event.sequence_number;
    let payload = as_record(&event.payload);
    match event.type_ {
        SessionEventType::ModelStreaming => apply_model_streaming_event(
            payload,
            &mut TranscriptHandlers {
                state,
                workspace_directory,
            },
        ),
        _ if is_tool_call_event(event) => {
            apply_tool_transcript_event(
                event,
                &mut TranscriptHandlers {
                    state,
                    workspace_directory,
                },
            );
            show_tool_output(state, payload);
        }
        SessionEventType::AssistantMessage => append_response(state, payload.get("content")),
        SessionEventType::TurnComplete | SessionEventType::TurnError => {
            state.messages =
                finalize_stream_projected_messages(std::mem::take(&mut state.messages));
            if !state.live_model_text.is_empty() {
                let text = std::mem::take(&mut state.live_model_text);
                state.messages.push(plain_message(MessageRole::Agent, text));
            }
            if event.type_ == SessionEventType::TurnComplete {
                append_response(state, payload.get("response"));
            } else if let Some(message) = payload
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(Value::as_str)
            {
                state
                    .messages
                    .push(plain_message(MessageRole::System, message.to_string()));
            }
        }
        _ => {}
    }
    true
}

/// The output of a tool event on its part: the result's content, else the tails of the
/// streams of a running command.
fn show_tool_output(state: &mut SubagentTranscript, payload: &Map<String, Value>) {
    let content = payload
        .get("result")
        .and_then(|result| result.get("content"))
        .and_then(Value::as_str);
    let output = match content {
        Some(content) => content.to_string(),
        None => ["stdoutTail", "stderrTail"]
            .iter()
            .filter_map(|key| payload.get(*key).and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let Some(tool_call_id) = string_field(payload, "toolCallId").filter(|_| !output.is_empty())
    else {
        return;
    };
    for part in state
        .messages
        .iter_mut()
        .flat_map(|message| message.parts.iter_mut().flatten())
    {
        if let TranscriptPart::Tool(part) = part
            && part.tool_call_id == tool_call_id
        {
            part.output = Some(output.clone());
        }
    }
}

fn plain_message(role: MessageRole, content: String) -> Message {
    Message {
        content,
        id: None,
        parts: None,
        role,
        stream_projected: None,
        streaming: None,
        timeline: None,
    }
}

/// Appends a turn's answer unless the last agent message already says it.
fn append_response(state: &mut SubagentTranscript, response: Option<&Value>) {
    let trim = |text: &str| -> String {
        text.trim_matches(zc_json::number::is_js_whitespace)
            .to_string()
    };
    let Some(response) = response.and_then(Value::as_str) else {
        return;
    };
    if trim(response).is_empty() {
        return;
    }
    let shown = state
        .messages
        .iter()
        .rfind(|message| message.role == MessageRole::Agent)
        .map(|last| match last.parts.as_ref().filter(|p| !p.is_empty()) {
            Some(parts) => parts
                .iter()
                .filter_map(|part| match part {
                    TranscriptPart::Text(part) => Some(part.text.as_str()),
                    _ => None,
                })
                .collect::<String>(),
            None => last.content.clone(),
        });
    if shown.map(|text| trim(&text)) != Some(trim(response)) {
        state
            .messages
            .push(plain_message(MessageRole::Agent, response.to_string()));
    }
}

/// The part of the main reducer's handlers a child's transcript has: its messages, its live text
/// and the two maps. Everything else is dropped, as the original passes only these.
struct TranscriptHandlers<'a> {
    state: &'a mut SubagentTranscript,
    workspace_directory: Option<&'a str>,
}

impl SessionEventHandlers for TranscriptHandlers<'_> {
    fn set_active_turn_id(&mut self, _turn_id: Option<String>) {}
    fn set_cache_stats(&mut self, _action: SetStateAction<Option<CacheStats>>) {}
    fn set_context_usage(&mut self, _action: SetStateAction<ContextUsage>) {}
    fn set_last_error(&mut self, _message: Option<String>) {}
    fn set_live_model_text(&mut self, action: SetStateAction<String>) {
        self.state.live_model_text = action.apply(std::mem::take(&mut self.state.live_model_text));
    }
    fn set_messages(&mut self, action: SetStateAction<Vec<Message>>) {
        self.state.messages = action.apply(std::mem::take(&mut self.state.messages));
    }
    fn set_model(&mut self, _model: String) {}
    fn set_network_requests(&mut self, _action: SetStateAction<Vec<NetworkRequest>>) {}
    fn set_status(&mut self, _status: String) {}
    fn set_todos(&mut self, _action: SetStateAction<Vec<TodoItem>>) {}
    fn set_usage(&mut self, _action: SetStateAction<Option<ModelUsageSummary>>) {}
    fn assistant_message_ids_by_tool_call_id(&mut self) -> &mut HashMap<String, String> {
        &mut self.state.assistant_message_ids_by_tool_call_id
    }
    fn tool_names_by_id(&mut self) -> &mut HashMap<String, String> {
        &mut self.state.tool_names_by_id
    }
    fn workspace_directory(&self) -> Option<String> {
        self.workspace_directory.map(str::to_string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The `transcript` lines of lanes/t18/subagent_view_probe.out: a snapshot, the live events
    /// after it, and the original's state after the snapshot and after each event.
    #[test]
    fn the_transcript_is_the_originals() {
        let shown = |state: &SubagentTranscript| {
            json!({"sequenceNumber": state.sequence_number, "messages": state.messages,
                   "liveModelText": state.live_model_text})
        };
        let mut seen = 0;
        for line in include_str!("../../../lanes/t18/subagent_view_probe.out").lines() {
            let Some(line) = line.strip_prefix("transcript\t") else {
                continue;
            };
            seen += 1;
            let case: Value = serde_json::from_str(line).unwrap();
            let label = &case["label"];
            let snapshot: TuiSubagentTranscriptSnapshot =
                serde_json::from_value(case["snapshot"].clone())
                    .unwrap_or_else(|error| panic!("{label}: {error}"));
            let live: Vec<SessionEvent> = serde_json::from_value(case["live"].clone()).unwrap();
            let mut state = hydrate_subagent_transcript(&snapshot, Some("/w"));
            assert_eq!(shown(&state), case["states"][0], "{label}: the snapshot");
            for (index, event) in live.iter().enumerate() {
                let changed = apply_subagent_transcript_event(&mut state, event, Some("/w"));
                assert_eq!(
                    json!({"changed": changed, "state": shown(&state)}),
                    case["states"][index + 1],
                    "{label}: live event {index}"
                );
            }
        }
        assert_eq!(seen, 5, "the probe's cases");
    }
}
