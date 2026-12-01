//! Port of `apps/zcode-cli/packages/tui/src/app-compact-timeline.ts`: the transcript's context
//! compaction rows (messages of role `timeline`), the `/compact` and `/compress` command text,
//! and the Ctrl-R retry command.
//!
//! The React state setters of `applyCompactTimelineEvent` and `applyCompactTurnErrorEvent`
//! become a `&mut Vec<Message>` (and a `&mut Option<String>` for the last error).
//!
//! Deviation (type, not behaviour on real payloads): `attempt` and `maxAttempts` are whole
//! counts in [`TimelineMessage`]; a payload number that is not a whole number from 0 to
//! `u32::MAX` is read as absent (the original keeps any finite number).
//!
//! Pinned by lanes/t3/compact_timeline_probe.ts (`./x js`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value};
use zc_regex::JsRegex;

use crate::app_model::{Message, MessageRole, TimelineMessage, TimelineStatus};

/// The operation id prefix of a local entry (module-private in the original; public here
/// because the screen keeps its entries outside a `Message` list, polybius `chat_parts`).
pub const LOCAL_COMPACT_OPERATION_PREFIX: &str = "local-compact";

/// The `type` of every compaction timeline entry.
pub const CONTEXT_COMPACTION: &str = "context_compaction";

/// The text of a compaction error without a message (`compactErrorMessage`).
pub const COMPACT_ERROR_FALLBACK: &str = "Context compression failed.";

static LOCAL_COMPACT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// `compactCommandFromText`: `/compact` or `/compress` (any case, then whitespace and the
/// instructions) as `/compact` or `/compact <trimmed instructions>`; `None` for any other text.
pub fn compact_command_from_text(text: &str) -> Option<String> {
    static COMMAND: OnceLock<JsRegex> = OnceLock::new();
    let regex = COMMAND.get_or_init(|| {
        JsRegex::new(r"^\/(?:compact|compress)(?:\s+([\s\S]*))?$", "iu")
            .expect("the pattern is a valid expression")
    });
    let captures = regex.captures(js_trim(text))?;
    let instructions = captures
        .get(1)
        .map(|found| js_trim(found.as_str()))
        .unwrap_or("");
    Some(if instructions.is_empty() {
        "/compact".to_string()
    } else {
        format!("/compact {instructions}")
    })
}

/// `isCompactSlashCommand`.
pub fn is_compact_slash_command(text: &str) -> bool {
    compact_command_from_text(text).is_some()
}

/// `createLocalCompactTimelineMessage`: a manual entry with the next local operation id
/// (`local-compact-<n>`, one sequence for the process).
pub fn create_local_compact_timeline_message(
    command: Option<&str>,
    reason: Option<&str>,
    status: TimelineStatus,
) -> Message {
    let sequence = LOCAL_COMPACT_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
    local_compact_timeline_message(sequence, command, reason, status)
}

fn local_compact_timeline_message(
    sequence: u64,
    command: Option<&str>,
    reason: Option<&str>,
    status: TimelineStatus,
) -> Message {
    compact_timeline_message(TimelineMessage {
        attempt: None,
        command: command.map(str::to_string),
        max_attempts: None,
        message_id: None,
        operation_id: format!("{LOCAL_COMPACT_OPERATION_PREFIX}-{sequence}"),
        reason: reason.map(str::to_string),
        status,
        trigger: Some("manual".to_string()),
        type_: CONTEXT_COMPACTION.to_string(),
    })
}

/// `stringField`: a string that is not empty.
fn string_field(payload: &Map<String, Value>, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// `numberField`, as a whole count (see the module text).
fn count_field(payload: &Map<String, Value>, key: &str) -> Option<u32> {
    let number = payload.get(key)?.as_f64().filter(|n| n.is_finite())?;
    (number.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&number))
        .then_some(number as u32)
}

/// `compactTimelineMessageFromPayload`: `None` without an operation id or a known status
/// (`status`, else `timelineStatus`).
pub fn compact_timeline_message_from_payload(payload: &Map<String, Value>) -> Option<Message> {
    let operation_id = string_field(payload, "operationId")?;
    let status = payload
        .get("status")
        .filter(|value| !value.is_null())
        .or_else(|| payload.get("timelineStatus"))
        .and_then(timeline_status_value)?;
    Some(compact_timeline_message(TimelineMessage {
        attempt: count_field(payload, "attempt"),
        command: None,
        max_attempts: count_field(payload, "maxAttempts"),
        message_id: string_field(payload, "messageId"),
        operation_id,
        reason: string_field(payload, "reason"),
        status,
        trigger: string_field(payload, "trigger"),
        type_: CONTEXT_COMPACTION.to_string(),
    }))
}

fn is_compaction(timeline: &TimelineMessage) -> bool {
    timeline.type_ == CONTEXT_COMPACTION
}

/// `upsertCompactTimelineMessage`: the entry joins the one it updates (same message id, same
/// operation, or a running local entry that a runtime entry replaces), else it is appended.
///
/// A joined entry takes every field of `next_message`'s timeline except an absent command. The
/// original spreads the new timeline, whose keys are all present when it comes from a payload
/// (absent ones as `undefined`); a local entry never joins (its operation id is new and local).
pub fn upsert_compact_timeline_message(
    mut current: Vec<Message>,
    next_message: Message,
) -> Vec<Message> {
    let Some(next) = next_message
        .timeline
        .as_ref()
        .filter(|timeline| !timeline.operation_id.is_empty())
    else {
        return current;
    };
    let existing = current.iter().position(|message| {
        let Some(timeline) = message.timeline.as_ref().filter(|t| is_compaction(t)) else {
            return false;
        };
        next.message_id
            .as_ref()
            .is_some_and(|id| timeline.message_id.as_ref() == Some(id))
            || timeline.operation_id == next.operation_id
            || (timeline
                .operation_id
                .starts_with(LOCAL_COMPACT_OPERATION_PREFIX)
                && is_running_compact_timeline_status(timeline.status)
                && !next
                    .operation_id
                    .starts_with(LOCAL_COMPACT_OPERATION_PREFIX))
    });
    let Some(index) = existing else {
        current.push(next_message);
        return current;
    };
    let message = &mut current[index];
    if let Some(timeline) = message.timeline.as_mut() {
        let command = next.command.clone().or_else(|| timeline.command.take());
        *timeline = TimelineMessage {
            command,
            ..next.clone()
        };
        if !next_message.content.is_empty() {
            message.content = next_message.content.clone();
        }
        if next_message.id.is_some() {
            message.id = next_message.id.clone();
        }
    }
    current
}

/// `latestRetryableCompactCommand`: the command of the newest failed or interrupted entry
/// (`/compact` when it has none); what Ctrl-R sends again.
pub fn latest_retryable_compact_command(messages: &[Message]) -> Option<String> {
    messages.iter().rev().find_map(|message| {
        let timeline = message.timeline.as_ref().filter(|t| is_compaction(t))?;
        matches!(
            timeline.status,
            TimelineStatus::Failed | TimelineStatus::Interrupted
        )
        .then(|| {
            timeline
                .command
                .clone()
                .unwrap_or_else(|| "/compact".to_string())
        })
    })
}

/// `failLatestStartedCompactTimeline`: the newest running entry fails with `reason`; without
/// one, a failed local entry is added.
pub fn fail_latest_started_compact_timeline(
    mut current: Vec<Message>,
    reason: &str,
) -> Vec<Message> {
    let running = current.iter().rposition(|message| {
        message
            .timeline
            .as_ref()
            .is_some_and(|t| is_compaction(t) && is_running_compact_timeline_status(t.status))
    });
    if let Some(index) = running {
        if let Some(timeline) = current[index].timeline.as_mut() {
            timeline.reason = Some(reason.to_string());
            timeline.status = TimelineStatus::Failed;
        }
        return current;
    }
    let failed = create_local_compact_timeline_message(None, Some(reason), TimelineStatus::Failed);
    upsert_compact_timeline_message(current, failed)
}

fn compact_timeline_message(timeline: TimelineMessage) -> Message {
    Message {
        content: String::new(),
        id: Some(
            timeline
                .message_id
                .clone()
                .unwrap_or_else(|| format!("compact-{}", timeline.operation_id)),
        ),
        parts: None,
        role: MessageRole::Timeline,
        stream_projected: None,
        streaming: None,
        timeline: Some(timeline),
    }
}

fn timeline_status_value(value: &Value) -> Option<TimelineStatus> {
    match value.as_str()? {
        "started" => Some(TimelineStatus::Started),
        "retrying" => Some(TimelineStatus::Retrying),
        "skipped" => Some(TimelineStatus::Skipped),
        "completed" => Some(TimelineStatus::Completed),
        "failed" => Some(TimelineStatus::Failed),
        "interrupted" => Some(TimelineStatus::Interrupted),
        _ => None,
    }
}

/// `isRunningCompactTimelineStatus`: started or retrying.
pub fn is_running_compact_timeline_status(status: TimelineStatus) -> bool {
    matches!(status, TimelineStatus::Started | TimelineStatus::Retrying)
}

/// `compactErrorMessage`: `error.message`, else `message`, else
/// [`COMPACT_ERROR_FALLBACK`].
pub fn compact_error_message(error_payload: &Value) -> String {
    let empty = Map::new();
    let payload = error_payload.as_object().unwrap_or(&empty);
    let nested = payload
        .get("error")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    string_field(nested, "message")
        .or_else(|| string_field(payload, "message"))
        .unwrap_or_else(|| COMPACT_ERROR_FALLBACK.to_string())
}

/// `applyCompactTimelineEvent`: a payload that makes an entry joins the messages.
pub fn apply_compact_timeline_event(payload: &Map<String, Value>, messages: &mut Vec<Message>) {
    let Some(message) = compact_timeline_message_from_payload(payload) else {
        return;
    };
    *messages = upsert_compact_timeline_message(std::mem::take(messages), message);
}

/// `applyCompactTurnErrorEvent`: the error becomes the last error and fails the newest running
/// entry.
pub fn apply_compact_turn_error_event(
    payload: &Value,
    last_error: &mut Option<String>,
    messages: &mut Vec<Message>,
) {
    let message = compact_error_message(payload);
    *messages = fail_latest_started_compact_timeline(std::mem::take(messages), &message);
    *last_error = Some(message);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("an object")
    }

    fn values(messages: &[Message]) -> Value {
        serde_json::to_value(messages).expect("messages serialize")
    }

    fn user() -> Message {
        Message {
            content: "hi".to_string(),
            id: None,
            parts: None,
            role: MessageRole::User,
            stream_projected: None,
            streaming: None,
            timeline: None,
        }
    }

    fn payload(value: Value) -> Message {
        compact_timeline_message_from_payload(&object(value)).expect("an entry")
    }

    fn with_status(mut message: Message, status: TimelineStatus) -> Message {
        if let Some(timeline) = message.timeline.as_mut() {
            timeline.status = status;
        }
        message
    }

    fn started() -> Message {
        local_compact_timeline_message(1, Some("/compact keep"), None, TimelineStatus::Started)
    }

    fn remote() -> Message {
        payload(json!({"operationId": "op-remote", "status": "completed", "trigger": "manual"}))
    }

    #[test]
    fn the_command_text_is_the_originals() {
        let nbsp = format!("/compact{}x", '\u{a0}');
        let cases: [(&str, Option<&str>); 11] = [
            ("/compact", Some("/compact")),
            ("  /compact  ", Some("/compact")),
            ("/COMPACT", Some("/compact")),
            ("/compress keep it short", Some("/compact keep it short")),
            ("/compact\tfoo", Some("/compact foo")),
            ("/compactx", None),
            ("/compact   ", Some("/compact")),
            ("hello", None),
            ("/compact a\nb  ", Some("/compact a\nb")),
            ("/Compress", Some("/compact")),
            (&nbsp, Some("/compact x")),
        ];
        for (text, expected) in cases {
            assert_eq!(
                compact_command_from_text(text).as_deref(),
                expected,
                "{text:?}"
            );
            assert_eq!(
                is_compact_slash_command(text),
                expected.is_some(),
                "{text:?}"
            );
        }
    }

    #[test]
    fn local_and_payload_entries_are_the_originals() {
        assert_eq!(
            values(&[
                started(),
                local_compact_timeline_message(2, None, Some("r"), TimelineStatus::Failed)
            ]),
            json!([
                {"content":"","id":"compact-local-compact-1","role":"timeline","timeline":{"command":"/compact keep","operationId":"local-compact-1","status":"started","trigger":"manual","type":"context_compaction"}},
                {"content":"","id":"compact-local-compact-2","role":"timeline","timeline":{"operationId":"local-compact-2","reason":"r","status":"failed","trigger":"manual","type":"context_compaction"}}
            ])
        );
        // The process sequence counts up from where it stands.
        let first = create_local_compact_timeline_message(None, None, TimelineStatus::Started);
        let second = create_local_compact_timeline_message(None, None, TimelineStatus::Started);
        let number = |message: &Message| -> u64 {
            let operation = &message.timeline.as_ref().unwrap().operation_id;
            operation["local-compact-".len()..].parse().unwrap()
        };
        assert!(number(&second) > number(&first));

        let cases = [
            (
                json!({"operationId": "op1", "status": "completed", "attempt": 2, "maxAttempts": 3, "messageId": "m1", "reason": "why", "trigger": "auto"}),
                json!({"content":"","id":"m1","role":"timeline","timeline":{"attempt":2,"maxAttempts":3,"messageId":"m1","operationId":"op1","reason":"why","status":"completed","trigger":"auto","type":"context_compaction"}}),
            ),
            (
                json!({"operationId": "op2", "timelineStatus": "failed"}),
                json!({"content":"","id":"compact-op2","role":"timeline","timeline":{"operationId":"op2","status":"failed","type":"context_compaction"}}),
            ),
            (
                json!({"operationId": "op3", "status": "retrying", "timelineStatus": "failed"}),
                json!({"content":"","id":"compact-op3","role":"timeline","timeline":{"operationId":"op3","status":"retrying","type":"context_compaction"}}),
            ),
            (json!({"status": "started"}), Value::Null),
            (json!({"operationId": "", "status": "started"}), Value::Null),
            (json!({"operationId": "x", "status": "bogus"}), Value::Null),
            (
                json!({"operationId": "x", "status": "started", "attempt": "2", "messageId": ""}),
                json!({"content":"","id":"compact-x","role":"timeline","timeline":{"operationId":"x","status":"started","type":"context_compaction"}}),
            ),
            (
                json!({"operationId": "x", "status": null, "timelineStatus": "skipped"}),
                json!({"content":"","id":"compact-x","role":"timeline","timeline":{"operationId":"x","status":"skipped","type":"context_compaction"}}),
            ),
        ];
        for (input, expected) in cases {
            let made = compact_timeline_message_from_payload(&object(input.clone()));
            assert_eq!(serde_json::to_value(made).unwrap(), expected, "{input}");
        }
    }

    #[test]
    fn upserts_join_or_append_as_the_original() {
        assert_eq!(
            values(&upsert_compact_timeline_message(
                vec![user(), started()],
                remote()
            )),
            json!([{"content":"hi","role":"user"},{"content":"","id":"compact-op-remote","role":"timeline","timeline":{"command":"/compact keep","operationId":"op-remote","status":"completed","trigger":"manual","type":"context_compaction"}}])
        );
        let done_local = with_status(started(), TimelineStatus::Completed);
        assert_eq!(
            values(&upsert_compact_timeline_message(
                vec![user(), done_local],
                remote()
            )),
            json!([{"content":"hi","role":"user"},{"content":"","id":"compact-local-compact-1","role":"timeline","timeline":{"command":"/compact keep","operationId":"local-compact-1","status":"completed","trigger":"manual","type":"context_compaction"}},{"content":"","id":"compact-op-remote","role":"timeline","timeline":{"operationId":"op-remote","status":"completed","trigger":"manual","type":"context_compaction"}}])
        );
        let same_op =
            payload(json!({"operationId": "op-remote", "status": "failed", "reason": "boom"}));
        assert_eq!(
            values(&upsert_compact_timeline_message(
                vec![remote(), user()],
                same_op
            )),
            json!([{"content":"","id":"compact-op-remote","role":"timeline","timeline":{"operationId":"op-remote","reason":"boom","status":"failed","type":"context_compaction"}},{"content":"hi","role":"user"}])
        );
        let by_message =
            payload(json!({"operationId": "other", "status": "completed", "messageId": "msg-9"}));
        let with_message =
            payload(json!({"operationId": "first", "status": "started", "messageId": "msg-9"}));
        assert_eq!(
            values(&upsert_compact_timeline_message(
                vec![with_message],
                by_message
            )),
            json!([{"content":"","id":"msg-9","role":"timeline","timeline":{"messageId":"msg-9","operationId":"other","status":"completed","type":"context_compaction"}}])
        );
        let no_operation = Message {
            role: MessageRole::Timeline,
            content: String::new(),
            ..user()
        };
        assert_eq!(
            values(&upsert_compact_timeline_message(vec![user()], no_operation)),
            json!([{"content":"hi","role":"user"}])
        );
    }

    #[test]
    fn retry_failure_and_error_texts_are_the_originals() {
        let failed_command = with_status(started(), TimelineStatus::Failed);
        let interrupted = payload(json!({"operationId": "f", "status": "interrupted"}));
        assert_eq!(
            latest_retryable_compact_command(&[failed_command.clone(), remote()]).as_deref(),
            Some("/compact keep")
        );
        assert_eq!(
            latest_retryable_compact_command(&[failed_command, interrupted]).as_deref(),
            Some("/compact")
        );
        assert_eq!(latest_retryable_compact_command(&[user(), remote()]), None);

        assert_eq!(
            values(&fail_latest_started_compact_timeline(
                vec![user(), started(), user()],
                "it broke"
            )),
            json!([{"content":"hi","role":"user"},{"content":"","id":"compact-local-compact-1","role":"timeline","timeline":{"command":"/compact keep","operationId":"local-compact-1","reason":"it broke","status":"failed","trigger":"manual","type":"context_compaction"}},{"content":"hi","role":"user"}])
        );
        // Without a running entry a failed local one is added (its number is the process's next).
        let added = fail_latest_started_compact_timeline(vec![user(), remote()], "it broke");
        assert_eq!(added.len(), 3);
        let mut last = serde_json::to_value(&added[2]).unwrap();
        let operation = last["timeline"]["operationId"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(operation.starts_with("local-compact-"));
        assert_eq!(last["id"], json!(format!("compact-{operation}")));
        last["id"] = json!("compact-local-compact-3");
        last["timeline"]["operationId"] = json!("local-compact-3");
        assert_eq!(
            last,
            json!({"content":"","id":"compact-local-compact-3","role":"timeline","timeline":{"operationId":"local-compact-3","reason":"it broke","status":"failed","trigger":"manual","type":"context_compaction"}})
        );

        let errors = [
            (json!({"error": {"message": "x"}, "message": "y"}), "x"),
            (json!({"message": "y"}), "y"),
            (json!({"error": {"message": ""}, "message": "z"}), "z"),
            (json!({}), "Context compression failed."),
            (json!("str"), "Context compression failed."),
            (Value::Null, "Context compression failed."),
            (json!({"message": 5}), "Context compression failed."),
        ];
        for (input, expected) in errors {
            assert_eq!(compact_error_message(&input), expected, "{input}");
        }
        let mut messages = vec![started()];
        let mut last_error = None;
        apply_compact_turn_error_event(&json!({"message": "y"}), &mut last_error, &mut messages);
        assert_eq!(last_error.as_deref(), Some("y"));
        assert_eq!(
            messages[0].timeline.as_ref().map(|t| t.status),
            Some(TimelineStatus::Failed)
        );
        apply_compact_timeline_event(
            &object(json!({"operationId": "op9", "status": "completed"})),
            &mut messages,
        );
        assert_eq!(messages.len(), 2);
    }
}
