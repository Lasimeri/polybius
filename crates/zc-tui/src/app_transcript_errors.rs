//! Port of `apps/zcode-cli/packages/tui/src/app-transcript-errors.ts`: a failure as a system row
//! of the transcript (`Error: <message>`), shown once when the same failure arrives twice.

use crate::app_model::{Message, MessageRole};

const ERROR_MESSAGE_PREFIX: &str = "Error:";
const UNKNOWN_ERROR_MESSAGE: &str = "Unknown error";

/// `messages` with the error row of `message` appended, unless the last row is that same row
/// (runtime error events often arrive before the rejected prompt promise; the catch path's row
/// is deduplicated so the transcript shows one clear failure).
pub fn append_system_error_message(messages: Vec<Message>, message: &str) -> Vec<Message> {
    let content = format_system_error_message(message);
    if let Some(last) = messages.last()
        && last.role == MessageRole::System
        && last.content == content
    {
        return messages;
    }
    let mut messages = messages;
    messages.push(Message {
        content,
        id: None,
        parts: None,
        role: MessageRole::System,
        stream_projected: None,
        streaming: None,
        timeline: None,
    });
    messages
}

fn format_system_error_message(message: &str) -> String {
    let trimmed = message.trim_matches(zc_json::number::is_js_whitespace);
    let trimmed = if trimmed.is_empty() {
        UNKNOWN_ERROR_MESSAGE
    } else {
        trimmed
    };
    if trimmed.starts_with(ERROR_MESSAGE_PREFIX) {
        trimmed.to_string()
    } else {
        format!("{ERROR_MESSAGE_PREFIX} {trimmed}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_row_per_failure() {
        let once = append_system_error_message(Vec::new(), " boom ");
        assert_eq!(once[0].content, "Error: boom");
        let twice = append_system_error_message(once, "Error: boom");
        assert_eq!(twice.len(), 1);
        assert_eq!(
            append_system_error_message(Vec::new(), "")[0].content,
            "Error: Unknown error"
        );
    }
}
