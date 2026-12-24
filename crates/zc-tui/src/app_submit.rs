//! Port of `apps/zcode-cli/packages/tui/src/app-submit.ts`: a submitted text goes into the running
//! turn ([`submit_during_active_turn`]) or starts one ([`submit_idle_turn`]); the agent result
//! appended to the transcript or a resumed transcript restored ([`append_agent_result`]), the
//! redaction of a `/login` key in the user row ([`redact_sensitive_prompt_for_transcript`]), the
//! local user row of an input sent while a turn runs ([`create_local_user_message`],
//! [`insert_local_user_message_at`]).
//!
//! Differences: the two asynchronous drivers are cut at their `await`. The function does what
//! comes before it and gives a job; the host runs the job on a thread of its own, since it blocks,
//! and hands the answer to the job's `finish`. The setters are the trait [`SubmitHost`]; `turnRef`
//! is a [`TurnRef`]. The screen of `polybius chat` does not use the drivers yet: it sends its
//! turns through its own client (`crates/polybius/src/chat_runtime.rs`).

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;
use zc_contracts::interfaces::session_port::{InputDelivery, TurnSteerResult};
use zc_contracts::interfaces::shared::TurnId;
use zc_rt::CancelToken;
use zc_shared::model_selection::ModelSelection;

use crate::app_compact_timeline::{
    compact_command_from_text, create_local_compact_timeline_message,
    fail_latest_started_compact_timeline, upsert_compact_timeline_message,
};
use crate::app_events::SetStateAction;
use crate::app_input::to_prompt_input;
use crate::app_model::{
    DraftAttachment, Message, MessageRole, QueuedInput, SubmitValueOptions, TextTranscriptPart,
    ThoughtStatus, ThoughtTranscriptPart, TimelineStatus, ToolTranscriptPart, TranscriptPart,
};
use crate::app_queued_inputs::upsert_queued_input;
use crate::app_tool_diff_display::format_file_diff_display;
use crate::app_tool_transcript::build_tool_transcript_projection;
use crate::app_transcript_errors::append_system_error_message;
use crate::app_transcript_stream::{
    finalize_stream_projected_messages, projected_transcript_has_response,
};
use crate::types::{
    TuiPromptInput, TuiRequestPermission, TuiRestoredMessage, TuiRestoredTranscriptPart,
    TuiSendInput, TuiSendInputOptions, TuiSendInputResult, TuiSessionEventSink, TuiSubmitPrompt,
    TuiSubmitPromptOptions, TuiSubmitPromptResult,
};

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

/// `turnRef`: what ends the turn that was started last, while it runs.
#[derive(Default)]
pub struct TurnRef {
    current: Option<CancelToken>,
    serial: u64,
}

impl TurnRef {
    /// `turnRef.current`.
    pub fn current(&self) -> Option<&CancelToken> {
        self.current.as_ref()
    }

    /// `turnRef.current = abortController`; the number names this turn.
    pub fn begin(&mut self, turn: CancelToken) -> u64 {
        self.current = Some(turn);
        self.serial += 1;
        self.serial
    }

    /// The turn with this number is over; a later one stays.
    pub fn end(&mut self, serial: u64) {
        if self.serial == serial {
            self.current = None;
        }
    }
}

/// The setters and calls of the two drivers.
pub trait SubmitHost {
    /// `applyResult`.
    fn apply_result(&mut self, result: TuiSubmitPromptResult, preserve_turn_state: bool);
    /// `setBusy`.
    fn set_busy(&mut self, busy: bool);
    /// `setDraftAttachments([])`.
    fn clear_draft_attachments(&mut self);
    /// `setDraftValue`.
    fn set_draft_value(&mut self, value: &str);
    /// `setLastError`.
    fn set_last_error(&mut self, message: Option<&str>);
    /// `setLiveModelText`.
    fn set_live_model_text(&mut self, text: &str);
    /// `setMessages`.
    fn set_messages(&mut self, action: SetStateAction<Vec<Message>>);
    /// `setQueuedInputs`.
    fn set_queued_inputs(&mut self, action: SetStateAction<Vec<QueuedInput>>);
    /// `setSelection(undefined)`.
    fn clear_selection(&mut self);
    /// `setSlashSelection(undefined)`.
    fn clear_slash_selection(&mut self);
    /// `setStatus`.
    fn set_status(&mut self, status: &str);
    /// `setStatusDetails([])`.
    fn clear_status_details(&mut self);
    /// `turnRef`.
    fn turn_ref(&mut self) -> &mut TurnRef;
}

/// What [`submit_during_active_turn`] is given.
#[derive(Clone)]
pub struct SubmitDuringActiveTurnInput {
    /// `activeTurnId`.
    pub active_turn_id: Option<TurnId>,
    /// `applySessionEvent`.
    pub apply_session_event: TuiSessionEventSink,
    /// `draftAttachments`.
    pub draft_attachments: Vec<DraftAttachment>,
    /// `options.sendInput`.
    pub send_input: Option<TuiSendInput>,
    /// `requestPermission`.
    pub request_permission: TuiRequestPermission,
    /// `messageInsertIndex`: where the user's row goes when the text starts a turn after all.
    pub message_insert_index: f64,
    /// `signal`: the running turn's.
    pub signal: Option<CancelToken>,
    /// `text`.
    pub text: String,
    /// `modelSelection`.
    pub model_selection: Option<ModelSelection>,
}

/// A text on its way into the running turn.
pub struct ActiveTurnSubmit {
    send_input: TuiSendInput,
    prompt: TuiPromptInput,
    options: TuiSendInputOptions,
    is_compact_command: bool,
    local_user_message: Message,
    message_insert_index: f64,
    text: String,
}

/// `submitDuringActiveTurn` up to its `await`. `None`: this program cannot take a text now.
pub fn submit_during_active_turn(
    input: SubmitDuringActiveTurnInput,
    host: &mut dyn SubmitHost,
) -> Option<ActiveTurnSubmit> {
    let Some(send_input) = input.send_input else {
        host.set_status("Agent is still responding.");
        return None;
    };
    host.set_draft_value("");
    let is_compact_command = compact_command(&input.text, &input.draft_attachments).is_some();
    let shown_text = redact_sensitive_prompt_for_transcript(&input.text);
    let local_user_message = create_local_user_message(&shown_text);
    host.set_status("Queueing input...");
    Some(ActiveTurnSubmit {
        send_input,
        prompt: to_prompt_input(&input.text, &input.draft_attachments, input.model_selection),
        options: TuiSendInputOptions {
            abort_signal: input.signal,
            delivery: Some(InputDelivery::Auto),
            expected_turn_id: input.active_turn_id,
            on_event: Some(input.apply_session_event),
            request_permission: Some(input.request_permission),
        },
        is_compact_command,
        local_user_message,
        message_insert_index: input.message_insert_index,
        text: input.text,
    })
}

impl ActiveTurnSubmit {
    /// Sends the text (blocks).
    pub fn run(&self) -> Result<TuiSendInputResult, String> {
        (self.send_input)(&self.prompt, &self.options)
    }

    /// `submitDuringActiveTurn` after its `await`.
    pub fn finish(self, answer: Result<TuiSendInputResult, String>, host: &mut dyn SubmitHost) {
        match answer {
            Ok(TuiSendInputResult::StartedTurn(result)) => self.apply(result, false, host),
            Ok(TuiSendInputResult::CommandResult(result)) => self.apply(result, true, host),
            Ok(TuiSendInputResult::Steer(TurnSteerResult::Queued {
                pending_input_id,
                queue_length,
                ..
            })) => {
                // The runtime has not given the queued input to the model yet. In the transcript
                // it would mix with the reply that is still streaming, so it stands in the queue
                // above the input box first.
                let queued = QueuedInput {
                    id: pending_input_id,
                    text: self.local_user_message.content,
                };
                host.set_queued_inputs(SetStateAction::Update(Box::new(move |current| {
                    upsert_queued_input(&current, queued, false)
                })));
                if queue_length > 1 {
                    host.set_status(&format!("Input queued ({queue_length} pending)."));
                } else {
                    host.set_status("Input queued.");
                }
            }
            Ok(TuiSendInputResult::Steer(TurnSteerResult::Rejected { reason, .. })) => {
                host.set_draft_value(&self.text);
                let reason = serde_json::to_value(reason).unwrap_or_default();
                let reason = reason.as_str().unwrap_or_default();
                host.set_status(&format!("Input not queued: {reason}."));
            }
            Err(message) => {
                host.set_last_error(Some(&message));
                host.set_draft_value(&self.text);
                let status = format!("Input not queued: {message}.");
                host.set_messages(SetStateAction::Update(Box::new(move |current| {
                    append_system_error_message(current, &message)
                })));
                host.set_status(&status);
            }
        }
    }

    fn apply(
        self,
        mut result: TuiSubmitPromptResult,
        preserve_turn_state: bool,
        host: &mut dyn SubmitHost,
    ) {
        if self.is_compact_command {
            result.response = String::new();
        } else {
            let (message, index) = (self.local_user_message, self.message_insert_index);
            host.set_messages(SetStateAction::Update(Box::new(move |current| {
                insert_local_user_message_at(&current, message, index)
            })));
        }
        host.apply_result(result, preserve_turn_state);
    }
}

/// What [`submit_idle_turn`] is given.
#[derive(Clone)]
pub struct SubmitIdleTurnInput {
    /// `applySessionEvent`.
    pub apply_session_event: TuiSessionEventSink,
    /// `draftAttachments`.
    pub draft_attachments: Vec<DraftAttachment>,
    /// `options.submitPrompt`.
    pub submit_prompt: TuiSubmitPrompt,
    /// `requestPermission`.
    pub request_permission: TuiRequestPermission,
    /// `submitOptions`.
    pub submit_options: SubmitValueOptions,
    /// `text`.
    pub text: String,
    /// `modelSelection`.
    pub model_selection: Option<ModelSelection>,
}

/// A turn that was started.
pub struct IdleTurnSubmit {
    submit_prompt: TuiSubmitPrompt,
    prompt: TuiPromptInput,
    options: TuiSubmitPromptOptions,
    is_compact_command: bool,
    abort_status: Option<String>,
    turn_serial: u64,
}

/// `submitIdleTurn` up to its `await`.
pub fn submit_idle_turn(input: SubmitIdleTurnInput, host: &mut dyn SubmitHost) -> IdleTurnSubmit {
    let compact_command = compact_command(&input.text, &input.draft_attachments);
    let is_compact_command = compact_command.is_some();
    let prompt = to_prompt_input(&input.text, &input.draft_attachments, input.model_selection);
    let abort_signal = CancelToken::new();
    let turn_serial = host.turn_ref().begin(abort_signal.clone());
    host.set_draft_value("");
    host.clear_draft_attachments();
    host.set_busy(true);
    host.set_last_error(None);
    host.set_status("Thinking...");
    host.clear_status_details();
    host.set_live_model_text("");
    if input.submit_options.preserve_selection != Some(true) {
        host.clear_selection();
    }
    host.clear_slash_selection();
    let row: Box<dyn FnOnce(Vec<Message>) -> Vec<Message>> = match compact_command {
        // `/compact` is a control command. Drawn as a user row it meant something else here than
        // in the app, which has a row of its own for a compaction: this is the same row.
        Some(command) => Box::new(move |current| {
            let started = create_local_compact_timeline_message(
                Some(&command),
                None,
                TimelineStatus::Started,
            );
            upsert_compact_timeline_message(current, started)
        }),
        None => {
            let content = redact_sensitive_prompt_for_transcript(&input.text);
            Box::new(move |mut current| {
                current.push(Message {
                    content,
                    id: None,
                    parts: None,
                    role: MessageRole::User,
                    stream_projected: None,
                    streaming: None,
                    timeline: None,
                });
                current
            })
        }
    };
    host.set_messages(SetStateAction::Update(row));
    IdleTurnSubmit {
        submit_prompt: input.submit_prompt,
        prompt,
        options: TuiSubmitPromptOptions {
            abort_signal,
            on_event: Some(input.apply_session_event),
            request_permission: Some(input.request_permission),
        },
        is_compact_command,
        abort_status: input.submit_options.abort_status,
        turn_serial,
    }
}

impl IdleTurnSubmit {
    /// Runs the turn (blocks).
    pub fn run(&self) -> Result<TuiSubmitPromptResult, String> {
        (self.submit_prompt)(&self.prompt, &self.options)
    }

    /// `submitIdleTurn` after its `await`.
    pub fn finish(self, answer: Result<TuiSubmitPromptResult, String>, host: &mut dyn SubmitHost) {
        match answer {
            Ok(mut result) => {
                if self.is_compact_command {
                    result.response = String::new();
                }
                host.apply_result(result, false);
            }
            Err(_) if self.options.abort_signal.is_cancelled() => {
                host.set_last_error(None);
                let status = self.abort_status.as_deref();
                host.set_status(status.unwrap_or("Operation cancelled."));
            }
            Err(message) => {
                host.set_last_error(Some(&message));
                host.set_status("Turn failed.");
                let is_compact_command = self.is_compact_command;
                host.set_messages(SetStateAction::Update(Box::new(move |current| {
                    if is_compact_command {
                        fail_latest_started_compact_timeline(current, &message)
                    } else {
                        append_system_error_message(current, &message)
                    }
                })));
            }
        }
        host.set_busy(false);
        host.turn_ref().end(self.turn_serial);
    }
}

/// The compaction a text without attachments asks for.
fn compact_command(text: &str, draft_attachments: &[DraftAttachment]) -> Option<String> {
    if draft_attachments.is_empty() {
        compact_command_from_text(text)
    } else {
        None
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
