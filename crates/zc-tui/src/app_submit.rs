//! Port of `apps/zcode-cli/packages/tui/src/app-submit.ts` (310 lines), in part: the transcript
//! logic of a submit: the agent result appended to the transcript or a resumed transcript
//! restored ([`append_agent_result`]), the redaction of a `/login` key in the user row
//! ([`redact_sensitive_prompt_for_transcript`]), the local user row of an input sent while a turn
//! runs ([`create_local_user_message`], [`insert_local_user_message_at`]).
//!
//! Left out: `submitDuringActiveTurn` and `submitIdleTurn`, the two async drivers that call
//! `TuiOptions.sendInput` / `TuiOptions.submitPrompt` and set React state. `TuiOptions` (the
//! callbacks the bootstrap hands the screen) is not ported in `types.rs`; the chat screen drives
//! its turns through its own runtime client (lane t18, `crates/polybius/src/chat_runtime.rs`),
//! which uses these pure pieces.

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

use crate::app_model::{
    Message, MessageRole, TextTranscriptPart, ThoughtStatus, ThoughtTranscriptPart,
    ToolTranscriptPart, TranscriptPart,
};
use crate::app_tool_diff_display::format_file_diff_display;
use crate::app_tool_transcript::build_tool_transcript_projection;
use crate::app_transcript_stream::{
    finalize_stream_projected_messages, projected_transcript_has_response,
};
use crate::types::{TuiRestoredMessage, TuiRestoredTranscriptPart, TuiSubmitPromptResult};

/// `LOCAL_USER_MESSAGE_ID_PREFIX`.
pub const LOCAL_USER_MESSAGE_ID_PREFIX: &str = "local-user";

/// `localUserMessageSequence` (module state of the original).
static LOCAL_USER_MESSAGE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// `appendAgentResult`: the transcript after a turn's result. Restored messages replace the
/// transcript (a resumed session), `resetSessionProjection` empties it; streamed messages are
/// finalized; the response becomes an agent row unless the stream already showed it or it is
/// blank.
pub fn append_agent_result(
    current: Vec<Message>,
    result: &TuiSubmitPromptResult,
    workspace_directory: Option<&str>,
) -> Vec<Message> {
    let restored = if let Some(messages) = &result.restored_messages {
        messages
            .iter()
            .map(|message| restore_transcript_message(message, workspace_directory))
            .collect()
    } else if result.reset_session_projection == Some(true) {
        Vec::new()
    } else {
        current
    };
    let mut finalized = finalize_stream_projected_messages(restored);
    if result.restored_messages.is_none()
        && projected_transcript_has_response(&finalized, &result.response)
    {
        return finalized;
    }
    if result.response.trim().is_empty() {
        return finalized;
    }
    finalized.push(Message {
        content: result.response.clone(),
        id: None,
        parts: None,
        role: MessageRole::Agent,
        stream_projected: None,
        streaming: None,
        timeline: None,
    });
    finalized
}

/// `restoreTranscriptMessage`.
fn restore_transcript_message(
    message: &TuiRestoredMessage,
    workspace_directory: Option<&str>,
) -> Message {
    let parts: Vec<TranscriptPart> = message
        .parts
        .iter()
        .flatten()
        .filter_map(|part| restore_transcript_part(part, workspace_directory))
        .collect();
    Message {
        content: message.content.clone(),
        id: message.id.clone().filter(|id| !id.is_empty()),
        parts: if parts.is_empty() { None } else { Some(parts) },
        role: message.role,
        stream_projected: None,
        streaming: None,
        timeline: None,
    }
}

/// `restoreTranscriptPart`: blank text and reasoning are dropped; a tool part gets its title and
/// summary rows from its input again and a `file_diff` result display is formatted.
fn restore_transcript_part(
    part: &TuiRestoredTranscriptPart,
    workspace_directory: Option<&str>,
) -> Option<TranscriptPart> {
    match part {
        TuiRestoredTranscriptPart::Text { text } => (!text.trim().is_empty()).then(|| {
            TranscriptPart::Text(TextTranscriptPart {
                format: None,
                stream_projected: None,
                text: text.clone(),
            })
        }),
        TuiRestoredTranscriptPart::Thought { text } => (!text.trim().is_empty()).then(|| {
            TranscriptPart::Thought(ThoughtTranscriptPart {
                content_char_count: text.encode_utf16().count(),
                status: ThoughtStatus::Thought,
                stream_projected: None,
                text: text.clone(),
            })
        }),
        TuiRestoredTranscriptPart::Tool(tool) => {
            let input = Value::Object(tool.input.clone());
            let projection =
                build_tool_transcript_projection(&tool.tool_name, &input, workspace_directory);
            let result_display = tool
                .result_display
                .as_ref()
                .and_then(|display| serde_json::to_value(display).ok())
                .and_then(|display| match display {
                    Value::Object(record)
                        if record.get("kind").and_then(Value::as_str) == Some("file_diff") =>
                    {
                        Some(format_file_diff_display(&record))
                    }
                    _ => None,
                });
            Some(TranscriptPart::Tool(Box::new(ToolTranscriptPart {
                detail_lines: projection.detail_lines,
                error: tool.error.clone().filter(|error| !error.is_empty()),
                output: tool.output.clone().filter(|output| !output.is_empty()),
                result_display,
                status: tool.status,
                title: projection.title.or_else(|| tool.title.clone()),
                tool_call_id: tool.tool_call_id.clone(),
                tool_name: tool.tool_name.clone(),
            })))
        }
    }
}

/// `createLocalUserMessage`: a user row with the next `local-user-<n>` id.
pub fn create_local_user_message(content: &str) -> Message {
    let sequence = LOCAL_USER_MESSAGE_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
    Message {
        content: content.to_string(),
        id: Some(format!("{LOCAL_USER_MESSAGE_ID_PREFIX}-{sequence}")),
        parts: None,
        role: MessageRole::User,
        stream_projected: None,
        streaming: None,
        timeline: None,
    }
}

/// The key names `/login` takes a secret for.
const SENSITIVE_LOGIN_TARGETS: [&str; 2] =
    ["zai-coding-plan-api-key", "bigmodel-coding-plan-api-key"];

/// `redactSensitivePromptForTranscript`: `/login <key target> <secret>` is shown as
/// `/login <key target> <redacted>`; any other text unchanged. (The original's pattern
/// `^\/login\s+(target)(?:\s+([\s\S]+))?$` over the trimmed text, written out by hand.)
pub fn redact_sensitive_prompt_for_transcript(text: &str) -> String {
    let trimmed = text.trim();
    let Some(after_command) = trimmed.strip_prefix("/login") else {
        return text.to_string();
    };
    let rest = after_command.trim_start();
    if rest.len() == after_command.len() {
        return text.to_string();
    }
    for target in SENSITIVE_LOGIN_TARGETS {
        let Some(tail) = rest.strip_prefix(target) else {
            continue;
        };
        let secret = tail.trim_start();
        if secret.len() == tail.len() {
            // No whitespace after the target: either the end (no secret) or a longer word.
            return text.to_string();
        }
        if secret.trim().is_empty() {
            return text.to_string();
        }
        return format!("/login {target} <redacted>");
    }
    text.to_string()
}

/// `insertLocalUserMessageAt`: `message` inserted at `index`, clamped to the transcript.
pub fn insert_local_user_message_at(
    messages: &[Message],
    message: Message,
    index: f64,
) -> Vec<Message> {
    let floored = index.floor();
    let insertion_index = if floored.is_nan() || floored < 0.0 {
        0
    } else {
        (floored as usize).min(messages.len())
    };
    let mut next = Vec::with_capacity(messages.len() + 1);
    next.extend_from_slice(&messages[..insertion_index]);
    next.push(message);
    next.extend_from_slice(&messages[insertion_index..]);
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(content: &str) -> Message {
        Message {
            content: content.to_string(),
            id: None,
            parts: None,
            role: MessageRole::Agent,
            stream_projected: None,
            streaming: None,
            timeline: None,
        }
    }

    #[test]
    fn login_secrets_are_redacted_and_other_text_is_kept() {
        assert_eq!(
            redact_sensitive_prompt_for_transcript("  /login zai-coding-plan-api-key sk-123 "),
            "/login zai-coding-plan-api-key <redacted>"
        );
        assert_eq!(
            redact_sensitive_prompt_for_transcript("/login bigmodel-coding-plan-api-key a b"),
            "/login bigmodel-coding-plan-api-key <redacted>"
        );
        for kept in [
            "/login zai-coding-plan-api-key",
            "/login zai-coding-plan-api-keyX secret",
            "/loginzai-coding-plan-api-key secret",
            "/login other secret",
            "hello",
        ] {
            assert_eq!(redact_sensitive_prompt_for_transcript(kept), kept);
        }
    }

    #[test]
    fn the_local_user_row_is_inserted_at_a_clamped_index() {
        let messages = vec![agent("a"), agent("b")];
        let row = |content: &str| Message {
            role: MessageRole::User,
            ..agent(content)
        };
        let at = |index: f64| -> Vec<String> {
            insert_local_user_message_at(&messages, row("u"), index)
                .into_iter()
                .map(|message| message.content)
                .collect()
        };
        assert_eq!(at(1.7), ["a", "u", "b"]);
        assert_eq!(at(-3.0), ["u", "a", "b"]);
        assert_eq!(at(9.0), ["a", "b", "u"]);
        let local = create_local_user_message("hi");
        assert!(
            local
                .id
                .as_deref()
                .is_some_and(|id| id.starts_with("local-user-"))
        );
        assert_eq!(local.role, MessageRole::User);
    }

    #[test]
    fn a_result_appends_its_response_once() {
        let result = TuiSubmitPromptResult {
            response: "Done.".to_string(),
            ..TuiSubmitPromptResult::default()
        };
        let next = append_agent_result(vec![agent("earlier")], &result, None);
        assert_eq!(next.len(), 2);
        assert_eq!(next[1].content, "Done.");
        let blank = TuiSubmitPromptResult {
            response: "  ".to_string(),
            ..TuiSubmitPromptResult::default()
        };
        assert_eq!(append_agent_result(vec![agent("x")], &blank, None).len(), 1);
        let reset = TuiSubmitPromptResult {
            reset_session_projection: Some(true),
            ..TuiSubmitPromptResult::default()
        };
        assert!(append_agent_result(vec![agent("x")], &reset, None).is_empty());
    }

    /// Expected value from lanes/t16/submit_probe.ts (label `restored`).
    #[test]
    fn restored_messages_replace_the_transcript() {
        let restored: Vec<TuiRestoredMessage> = serde_json::from_value(serde_json::json!([
            {
                "id": "m1",
                "content": "",
                "role": "agent",
                "parts": [
                    { "type": "text", "text": "  " },
                    { "type": "thought", "text": "Hmm\u{e9}" },
                    {
                        "type": "tool", "toolCallId": "call-1", "toolName": "TodoWrite",
                        "input": { "todos": [] }, "status": "failed", "error": "",
                        "output": "out", "title": "T"
                    }
                ]
            },
            { "content": "hi", "role": "user" }
        ]))
        .expect("restored messages");
        let result = TuiSubmitPromptResult {
            response: "ignored? no: appended".to_string(),
            restored_messages: Some(restored),
            ..TuiSubmitPromptResult::default()
        };
        let got = serde_json::to_value(append_agent_result(vec![agent("x")], &result, None))
            .expect("messages serialize");
        let want = serde_json::json!([
            {"id":"m1","content":"","parts":[
                {"contentCharCount":4,"status":"thought","text":"Hmm\u{e9}","type":"thought"},
                {"detailLines":["todos: 0"],"output":"out","status":"failed","title":"T",
                 "toolCallId":"call-1","toolName":"TodoWrite","type":"tool"}],"role":"agent"},
            {"content":"hi","role":"user"},
            {"content":"ignored? no: appended","role":"agent"}
        ]);
        assert_eq!(got, want);
    }
}
