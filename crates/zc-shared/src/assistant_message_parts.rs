//! Port of `packages/shared/src/assistant-message-parts.ts`: the parts of an assistant message
//! and how streamed chunks join them.

use serde::{Deserialize, Serialize};

/// One part of an assistant message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ZCodeAssistantMessagePart {
    /// `type: "content"`: visible text.
    #[serde(rename = "content")]
    Content {
        /// The text.
        content: String,
    },
    /// `type: "thought"`: reasoning text.
    #[serde(rename = "thought")]
    Thought {
        /// The text.
        content: String,
    },
    /// `type: "tool-call"`: a tool call boundary.
    #[serde(rename = "tool-call")]
    ToolCall {
        /// The tool call id.
        #[serde(rename = "toolId")]
        tool_id: String,
    },
}

/// Appends `next_part`, joining consecutive text chunks of the same type.
pub fn append_assistant_message_part(
    parts: Option<&[ZCodeAssistantMessagePart]>,
    next_part: ZCodeAssistantMessagePart,
) -> Vec<ZCodeAssistantMessagePart> {
    let current_parts = parts.unwrap_or_default();
    let mut result = current_parts.to_vec();

    // The UI's latest part and third-party completion messages both rely on part boundaries.
    // Consecutive text chunks must merge into one content or thought part, or a third party would
    // judge the latest body by token boundaries.
    match (result.last_mut(), &next_part) {
        (
            Some(ZCodeAssistantMessagePart::Content { content }),
            ZCodeAssistantMessagePart::Content { content: next },
        )
        | (
            Some(ZCodeAssistantMessagePart::Thought { content }),
            ZCodeAssistantMessagePart::Thought { content: next },
        ) => {
            content.push_str(next);
        }
        _ => result.push(next_part),
    }
    result
}

/// The last `content` part, or `None`.
pub fn get_latest_assistant_content_part(
    parts: &[ZCodeAssistantMessagePart],
) -> Option<&ZCodeAssistantMessagePart> {
    parts
        .iter()
        .rev()
        .find(|part| matches!(part, ZCodeAssistantMessagePart::Content { .. }))
}

/// The text of the last `content` part, or `""`.
pub fn get_latest_assistant_content_text(parts: &[ZCodeAssistantMessagePart]) -> &str {
    match get_latest_assistant_content_part(parts) {
        Some(ZCodeAssistantMessagePart::Content { content }) => content,
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn content(text: &str) -> ZCodeAssistantMessagePart {
        ZCodeAssistantMessagePart::Content {
            content: text.to_owned(),
        }
    }

    fn thought(text: &str) -> ZCodeAssistantMessagePart {
        ZCodeAssistantMessagePart::Thought {
            content: text.to_owned(),
        }
    }

    fn tool(id: &str) -> ZCodeAssistantMessagePart {
        ZCodeAssistantMessagePart::ToolCall {
            tool_id: id.to_owned(),
        }
    }

    #[test]
    fn merges_consecutive_text_of_the_same_type_only() {
        let parts = append_assistant_message_part(None, content("a"));
        let parts = append_assistant_message_part(Some(&parts), content("b"));
        assert_eq!(parts, vec![content("ab")]);
        let parts = append_assistant_message_part(Some(&parts), thought("t"));
        let parts = append_assistant_message_part(Some(&parts), thought("u"));
        let parts = append_assistant_message_part(Some(&parts), tool("x"));
        let parts = append_assistant_message_part(Some(&parts), tool("x"));
        let parts = append_assistant_message_part(Some(&parts), content("c"));
        assert_eq!(
            parts,
            vec![
                content("ab"),
                thought("tu"),
                tool("x"),
                tool("x"),
                content("c")
            ]
        );
        assert_eq!(get_latest_assistant_content_text(&parts), "c");
        assert_eq!(get_latest_assistant_content_text(&parts[..4]), "ab");
        assert_eq!(get_latest_assistant_content_text(&parts[1..3]), "");
    }

    #[test]
    fn parts_serialize_with_their_type_tag() {
        let value = json!([
            {"type": "content", "content": "a"},
            {"type": "thought", "content": "b"},
            {"type": "tool-call", "toolId": "t"}
        ]);
        let parts: Vec<ZCodeAssistantMessagePart> =
            serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(serde_json::to_value(&parts).expect("serializes"), value);
    }
}
