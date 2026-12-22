//! Port of `apps/zcode-cli/packages/tui/src/app-transcript-stream.ts`: streamed text and
//! reasoning deltas projected into the agent message of their `assistantMessageId`, the end of a
//! stream, and the check whether the transcript already shows a turn's response.
//!
//! The functions take the message list by value and return the new list (the original returns a
//! new array, or the same one when nothing changes). Reasoning lengths count UTF-16 units.

use crate::app_model::{
    Message, MessageRole, TextTranscriptPart, ThoughtStatus, ThoughtTranscriptPart, TranscriptPart,
};

/// `messages` with `delta` appended to the text of `assistant_message_id` (a new streaming agent
/// message when there is none); an empty delta changes nothing.
pub fn append_streaming_text_delta(
    messages: Vec<Message>,
    assistant_message_id: &str,
    delta: &str,
) -> Vec<Message> {
    append_streaming_delta(messages, assistant_message_id, delta, append_text_part)
}

/// The message of `assistant_message_id` marked complete (its reasoning too).
pub fn mark_streaming_message_complete(
    messages: Vec<Message>,
    assistant_message_id: &str,
) -> Vec<Message> {
    messages
        .into_iter()
        .map(|message| {
            if message.id.as_deref() == Some(assistant_message_id) {
                let mut message = complete_thought_parts(message);
                message.streaming = Some(false);
                message
            } else {
                message
            }
        })
        .collect()
}

/// Every projected message that still streams marked complete.
pub fn finalize_stream_projected_messages(messages: Vec<Message>) -> Vec<Message> {
    messages
        .into_iter()
        .map(|message| {
            if message.stream_projected == Some(true) && message.streaming == Some(true) {
                let mut message = complete_thought_parts(message);
                message.streaming = Some(false);
                message
            } else {
                message
            }
        })
        .collect()
}

/// `messages` with `delta` appended to the reasoning of `assistant_message_id`.
pub fn append_streaming_thought_delta(
    messages: Vec<Message>,
    assistant_message_id: &str,
    delta: &str,
) -> Vec<Message> {
    append_streaming_delta(messages, assistant_message_id, delta, append_thought_part)
}

/// The open reasoning block of `assistant_message_id` marked complete.
pub fn mark_streaming_thought_complete(
    messages: Vec<Message>,
    assistant_message_id: &str,
) -> Vec<Message> {
    messages
        .into_iter()
        .map(|message| {
            if message.id.as_deref() == Some(assistant_message_id) {
                complete_active_thought_part(message)
            } else {
                message
            }
        })
        .collect()
}

/// Whether the last projected message's text is `response` (trimmed); for an empty response,
/// whether any message was projected.
pub fn projected_transcript_has_response(messages: &[Message], response: &str) -> bool {
    let normalized = js_trim(response);
    let mut projected = messages
        .iter()
        .filter(|message| message.stream_projected == Some(true));
    if normalized.is_empty() {
        return projected.next().is_some();
    }
    projected
        .next_back()
        .is_some_and(|last| js_trim(&transcript_text(last)) == normalized)
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

fn append_streaming_delta(
    messages: Vec<Message>,
    assistant_message_id: &str,
    delta: &str,
    append: fn(Message, &str) -> Message,
) -> Vec<Message> {
    if delta.is_empty() {
        return messages;
    }
    let mut found = false;
    let mut updated: Vec<Message> = messages
        .into_iter()
        .map(|message| {
            if message.id.as_deref() != Some(assistant_message_id) {
                return message;
            }
            found = true;
            append(message, delta)
        })
        .collect();
    if found {
        return updated;
    }
    updated.push(append(
        Message {
            content: String::new(),
            id: Some(assistant_message_id.to_string()),
            parts: Some(Vec::new()),
            role: MessageRole::Agent,
            stream_projected: Some(true),
            streaming: Some(true),
            timeline: None,
        },
        delta,
    ));
    updated
}

fn into_streaming_agent(mut message: Message, parts: Vec<TranscriptPart>) -> Message {
    message.content = String::new();
    message.parts = Some(parts);
    message.role = MessageRole::Agent;
    message.stream_projected = Some(true);
    message.streaming = Some(true);
    message
}

fn append_text_part(mut message: Message, delta: &str) -> Message {
    let mut parts = message.parts.take().unwrap_or_default();
    match parts.last_mut() {
        Some(TranscriptPart::Text(last)) if last.stream_projected == Some(true) => {
            last.text.push_str(delta);
        }
        _ => parts.push(TranscriptPart::Text(TextTranscriptPart {
            format: None,
            stream_projected: Some(true),
            text: delta.to_string(),
        })),
    }
    into_streaming_agent(message, parts)
}

fn append_thought_part(mut message: Message, delta: &str) -> Message {
    let mut parts = message.parts.take().unwrap_or_default();
    let delta_length = zc_json::utf16::len(delta);
    match parts.last_mut() {
        Some(TranscriptPart::Thought(last)) if last.status == ThoughtStatus::Thinking => {
            last.content_char_count += delta_length;
            last.text.push_str(delta);
        }
        _ => parts.push(TranscriptPart::Thought(ThoughtTranscriptPart {
            content_char_count: delta_length,
            status: ThoughtStatus::Thinking,
            stream_projected: Some(true),
            text: delta.to_string(),
        })),
    }
    into_streaming_agent(message, parts)
}

fn complete_active_thought_part(mut message: Message) -> Message {
    if let Some(parts) = message.parts.as_mut()
        && let Some(TranscriptPart::Thought(thought)) = parts.iter_mut().rev().find(|part| {
            matches!(part, TranscriptPart::Thought(thought) if thought.status == ThoughtStatus::Thinking)
        })
    {
        thought.status = ThoughtStatus::Thought;
    }
    message
}

fn complete_thought_parts(mut message: Message) -> Message {
    if let Some(parts) = message.parts.as_mut() {
        for part in parts {
            if let TranscriptPart::Thought(thought) = part
                && thought.status == ThoughtStatus::Thinking
            {
                thought.status = ThoughtStatus::Thought;
            }
        }
    }
    message
}

fn transcript_text(message: &Message) -> String {
    let Some(parts) = &message.parts else {
        return message.content.clone();
    };
    parts
        .iter()
        .filter_map(|part| match part {
            TranscriptPart::Text(text) => Some(text.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deltas_join_and_complete_in_place() {
        let messages = append_streaming_thought_delta(Vec::new(), "a1", "hm");
        let messages = append_streaming_text_delta(messages, "a1", "Hel");
        let messages = append_streaming_text_delta(messages, "a1", "lo");
        assert_eq!(messages.len(), 1);
        assert!(projected_transcript_has_response(&messages, " Hello "));
        let messages = mark_streaming_message_complete(messages, "a1");
        assert_eq!(messages[0].streaming, Some(false));
        let Some(TranscriptPart::Thought(thought)) = messages[0].parts.as_ref().map(|p| &p[0])
        else {
            panic!("a thought part first");
        };
        assert_eq!(thought.status, ThoughtStatus::Thought);
        assert_eq!(append_streaming_text_delta(Vec::new(), "a2", "").len(), 0);
    }
}
