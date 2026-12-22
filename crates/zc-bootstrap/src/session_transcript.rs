//! Port of `apps/zcode-cli/packages/bootstrap/src/session-transcript.ts`: the visible transcript
//! of a stored session (user prompts, assistant text, thoughts and tool calls), projected from
//! its messages.
//!
//! Differences: the store is read synchronously; the projection policy of `@zcode/shared` reads
//! the message through its JSON form (`ConversationProjectionMessage`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessagePart, MessageWithParts, SessionStorePort, ToolPart, ToolState,
};
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::tools::tool_result_metadata::{
    ToolResultDisplayPayload, parse_completed_tool_part_metadata, parse_tool_result_display_payload,
};
use zc_shared::conversation_message_projection_policy::{
    ConversationMessageProjectionPolicy, ConversationProjectionMessage,
    get_conversation_message_projection_policy,
};

/// `"pending" | "running" | "completed" | "failed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionTranscriptToolStatus {
    /// Scheduled.
    #[serde(rename = "pending")]
    Pending,
    /// Running.
    #[serde(rename = "running")]
    Running,
    /// Finished.
    #[serde(rename = "completed")]
    Completed,
    /// Failed.
    #[serde(rename = "failed")]
    Failed,
}

/// The tool form of [`SessionTranscriptPart`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTranscriptToolPart {
    /// The error of a failed call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The tool input.
    pub input: Map<String, Value>,
    /// The output of a completed call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// The structured result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_display: Option<ToolResultDisplayPayload>,
    /// The status.
    pub status: SessionTranscriptToolStatus,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The call id.
    pub tool_call_id: String,
    /// The tool.
    pub tool_name: String,
}

/// `SessionTranscriptPart`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SessionTranscriptPart {
    /// Text.
    #[serde(rename = "text")]
    Text {
        /// The text.
        text: String,
    },
    /// Reasoning.
    #[serde(rename = "thought")]
    Thought {
        /// The text.
        text: String,
    },
    /// A tool call.
    #[serde(rename = "tool")]
    Tool(Box<SessionTranscriptToolPart>),
}

/// `"agent" | "user"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionTranscriptRole {
    /// The assistant.
    #[serde(rename = "agent")]
    Agent,
    /// The user.
    #[serde(rename = "user")]
    User,
}

/// `SessionTranscriptMessage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionTranscriptMessage {
    /// The text.
    pub content: String,
    /// The ordered parts, when the message has more than text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<SessionTranscriptPart>>,
    /// Who speaks.
    pub role: SessionTranscriptRole,
}

/// `loadSessionTranscriptFromStore`: the transcript of a stored session; empty without a store.
pub fn load_session_transcript_from_store(
    session_id: &SessionId,
    session_store: Option<&dyn SessionStorePort>,
) -> Result<Vec<SessionTranscriptMessage>, PortError> {
    let Some(session_store) = session_store else {
        return Ok(Vec::new());
    };
    Ok(project_session_transcript(
        &session_store.messages(session_id)?,
    ))
}

/// `projectSessionTranscript`.
pub fn project_session_transcript(messages: &[MessageWithParts]) -> Vec<SessionTranscriptMessage> {
    let mut transcript = Vec::new();
    for message in messages {
        if is_summary_message(message) {
            continue;
        }
        if is_model_only_user_message(message) {
            // Internal input of the runtime, a goal continuation for example, stays in the raw
            // history so that the model can resume from it; the transcript is what the user
            // sees, and must not show such an input as something the user said.
            continue;
        }

        let parts = dedupe_message_parts(&message.parts);

        if matches!(message.info, MessageInfo::User(_)) {
            let text = user_replay_text_from_parts(&parts);
            if is_blank(&text) {
                continue;
            }
            transcript.push(SessionTranscriptMessage {
                content: text,
                parts: None,
                role: SessionTranscriptRole::User,
            });
            continue;
        }

        let transcript_parts = assistant_replay_parts_from_parts(&parts);
        let text = transcript_parts
            .iter()
            .filter_map(|part| match part {
                SessionTranscriptPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let has_structured_parts = transcript_parts
            .iter()
            .any(|part| !matches!(part, SessionTranscriptPart::Text { .. }));
        if is_blank(&text) && !has_structured_parts {
            continue;
        }
        transcript.push(SessionTranscriptMessage {
            content: text,
            parts: has_structured_parts.then_some(transcript_parts),
            role: SessionTranscriptRole::Agent,
        });
    }
    transcript
}

/// `text.trim().length === 0`.
fn is_blank(text: &str) -> bool {
    text.chars().all(zc_json::number::is_js_whitespace)
}

fn is_summary_message(message: &MessageWithParts) -> bool {
    match &message.info {
        MessageInfo::User(info) => info.summary.is_some(),
        MessageInfo::Assistant(info) => info.summary == Some(true),
    }
}

fn is_model_only_user_message(message: &MessageWithParts) -> bool {
    if !matches!(message.info, MessageInfo::User(_)) {
        return false;
    }
    let projected = serde_json::to_value(message)
        .and_then(serde_json::from_value::<ConversationProjectionMessage>)
        .unwrap_or_default();
    get_conversation_message_projection_policy(&projected)
        != ConversationMessageProjectionPolicy::RealUserInput
}

/// The parts by id: the last value of an id, at the place of its first.
fn dedupe_message_parts(parts: &[MessagePart]) -> Vec<&MessagePart> {
    let mut by_id: Vec<(&str, &MessagePart)> = Vec::new();
    for part in parts {
        let id = part.ids().0.as_str();
        match by_id.iter_mut().find(|(known, _)| *known == id) {
            Some(entry) => entry.1 = part,
            None => by_id.push((id, part)),
        }
    }
    by_id.into_iter().map(|(_, part)| part).collect()
}

fn user_replay_text_from_parts(parts: &[&MessagePart]) -> String {
    parts
        .iter()
        .filter_map(|part| match part {
            MessagePart::Text(part) if part.ignored != Some(true) => Some(part.text.clone()),
            MessagePart::File(part) => Some(format!(
                "[Attached file: {}]",
                part.filename.as_ref().unwrap_or(&part.url)
            )),
            MessagePart::Agent(part) => Some(format!("[Selected agent: {}]", part.name)),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn assistant_replay_parts_from_parts(parts: &[&MessagePart]) -> Vec<SessionTranscriptPart> {
    parts
        .iter()
        .filter_map(|part| match part {
            MessagePart::Text(part) if part.ignored != Some(true) => {
                Some(SessionTranscriptPart::Text {
                    text: part.text.clone(),
                })
            }
            MessagePart::Reasoning(part) => Some(SessionTranscriptPart::Thought {
                text: part.text.clone(),
            }),
            MessagePart::Tool(part) => Some(SessionTranscriptPart::Tool(Box::new(
                tool_replay_part_from_part(part),
            ))),
            _ => None,
        })
        .collect()
}

fn tool_replay_part_from_part(part: &ToolPart) -> SessionTranscriptToolPart {
    let base = |input: &Map<String, Value>, status: SessionTranscriptToolStatus| {
        SessionTranscriptToolPart {
            error: None,
            input: input.clone(),
            output: None,
            result_display: None,
            status,
            title: None,
            tool_call_id: part.call_id.clone(),
            tool_name: part.tool.clone(),
        }
    };
    match &part.state {
        ToolState::Completed(state) => SessionTranscriptToolPart {
            output: Some(state.output.clone()),
            result_display: replay_tool_result_display(&state.metadata),
            title: Some(state.title.clone()),
            ..base(&state.input, SessionTranscriptToolStatus::Completed)
        },
        ToolState::Error(state) => SessionTranscriptToolPart {
            error: Some(state.error.clone()),
            ..base(&state.input, SessionTranscriptToolStatus::Failed)
        },
        ToolState::Running(state) => SessionTranscriptToolPart {
            title: state.title.clone().filter(|title| !title.is_empty()),
            ..base(&state.input, SessionTranscriptToolStatus::Running)
        },
        ToolState::Pending(state) => base(&state.input, SessionTranscriptToolStatus::Pending),
    }
}

fn replay_tool_result_display(metadata: &Map<String, Value>) -> Option<ToolResultDisplayPayload> {
    parse_completed_tool_part_metadata(&Value::Object(metadata.clone()))
        .and_then(|parsed| parsed.display)
        .or_else(|| {
            metadata
                .get("display")
                .and_then(parse_tool_result_display_payload)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `transcript` line of lanes/t18/subagent_query_probe.out: the messages the original
    /// was given and what its `projectSessionTranscript` returned.
    #[test]
    fn the_projection_is_the_originals() {
        let lines = include_str!("../../../lanes/t18/subagent_query_probe.out");
        let mut seen = 0;
        for line in lines.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case["kind"] != "transcript" {
                continue;
            }
            seen += 1;
            let label = &case["label"];
            let messages: Vec<MessageWithParts> = serde_json::from_value(case["input"].clone())
                .unwrap_or_else(|error| panic!("{label}: {error}"));
            assert_eq!(
                serde_json::to_value(project_session_transcript(&messages)).unwrap(),
                case["output"],
                "{label}"
            );
        }
        assert_eq!(seen, 14, "the probe's cases");
    }

    #[test]
    fn without_a_store_the_transcript_is_empty() {
        assert_eq!(
            load_session_transcript_from_store(&"sess_x".into(), None),
            Ok(Vec::new())
        );
    }
}
