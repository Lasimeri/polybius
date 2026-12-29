//! Port of `packages/services/src/bots/statusFormatting.ts` (202 lines): what a bot tells a chat
//! about a task: its line, how long it worked, the files of its last turn, and its progress. It
//! opens nothing; the time is handed in.
//!
//! RECORDED DEVIATION: THE REDACTION. WHAT THESE FUNCTIONS ANSWER GOES OUT INTO A CHAT, and a tool's
//! command line can hold a key. Each of these texts passes
//! [`redact_chat_text`], whole, before blanks are joined and before anything is cut, so that no cut
//! leaves the head of a key that the function would have taken:
//! - [`format_status_stream_tool_progress`]: the event's title and kind, and the text of its input,
//!   its content or its raw payload;
//! - [`read_latest_task_progress`]: the title, the name and the kind of a saved tool call, the text
//!   of its input, its output or its raw payload, and the assistant's own text and thought.
//!
//! The original redacts nothing. A user's path loses a part by it, and an address its path, its name
//! and its query: that is part of the deviation.
//!
//! None of the 36 forms of a key in the `redact` rows passes. WHAT THE REDACTION LETS THROUGH STILL
//! GOES OUT INTO THE CHAT, IT IS NO PROOF THAT NO KEY CAN PASS. Measured, these pass:
//! - A WORD THAT NO NAME ANNOUNCES AND NO SHAPE SHOWS: a bare password of letters, a sentence like
//!   "the password is WORD", an option that says nothing (`tool -a WORD`);
//! - A VALUE THAT ITSELF BEGINS WITH `-` behind an option and a blank, where neither its beginning
//!   nor its shape shows a key;
//! - A BARE KEY THAT OTHER SIGNS OR BLANKS BREAK UP into short pieces;
//! - A KEY IN THE HOST OF AN ADDRESS that shows by a beginning with a capital letter alone.
//!
//! What is cut besides keys: hashes and ids of 12 or more letters and digits, a path of a file with
//! one in it, long names with a digit, runs of 32 letters, the path of every link and the whole link
//! where its host holds such an id, the word behind `-p`, the value of an option like `--author` or
//! `--key-file`, the rest of a line behind `key: `. The header of zc_shared::feedback_privacy lists
//! it whole.
//!
//! NOTHING BOUNDS A TEXT IN FRONT OF THE REDACTION: a tool's whole payload can stand there. Whoever
//! ports the caller that sends a status into a chat bounds what it hands over. Measured by hand in
//! the test build, a run of a million signs costs 265 ms and the time grows with its length; eleven
//! hostile texts cost 9 to 25 times the time for ten times the length, more than the length and less
//! than its square.
//!
//! [`normalize_status_progress_text`] and [`truncate_live_status_progress_text`] take a caller's
//! text and redact nothing: A CALLER THAT HANDS IN A TOOL'S OR THE MODEL'S TEXT REDACTS IT FIRST.
//!
//! Other differences:
//! - RECORDED DEVIATION: a cut that falls inside a pair of UTF-16 units answers U+FFFD at that edge,
//!   where the original leaves half a character: the text ends as a message to a person.
//! - Lines 57 and 83 to 85 ask whether a task's times are there; the port's type always holds them,
//!   so that branch is not ported.
//! - An event that is no tool call answers None; the original's type does not allow one.
//!
//! No type stands here, so none has a Debug.
//!
//! Proven by 286 of the 288 rows of lanes/t26/status_formatting_probe.out that hold the original's
//! nine functions, and by its 39 `redact` rows (the original's TypeScript under bun). Two `progress`
//! rows are void: they give a saved tool call the states `pending` and `in_progress`, which the
//! original's type does not allow and the port's type does not read. Twelve `progress` rows hold a
//! run of letters that the redaction takes: they prove the cut alone. An empty title is a title, as
//! `??` in the original's lines 150 and 162 has it: 24 rows of status_formatting_title_probe.out.

use serde::Serialize;
use serde_json::Value;
use zc_json::number::{is_js_whitespace, to_js_string};
use zc_json::utf16;
use zc_shared::feedback_privacy::redact_chat_text;
use zc_shared::zcode_task_types_core::{
    TaskStreamMirrorableEvent, ZCodePersistedMessage, ZCodePersistedMessagePart,
    ZCodePersistedMessageRole, ZCodePersistedToolCall, ZCodeSessionFile, ZCodeStreamEvent,
    ZCodeTaskChangeSummary, ZCodeTaskMeta, ZCodeTaskPersistStatus,
};

use crate::session::task_change_summary::build_per_turn_change_summaries;

const MS_IN_SECOND: f64 = 1_000.0;
const MS_IN_MINUTE: f64 = 60.0 * MS_IN_SECOND;
const MS_IN_HOUR: f64 = 60.0 * MS_IN_MINUTE;
const MS_IN_DAY: f64 = 24.0 * MS_IN_HOUR;

/// The longest progress text, in UTF-16 units.
const PROGRESS_LENGTH: i64 = 180;
/// The longest live text unless the caller names another length.
const LIVE_PROGRESS_LENGTH: usize = 1000;

/// The members of a tool's payload that say what it does, the first one that holds a text wins.
const TOOL_TEXT_MEMBERS: [&str; 5] = ["command", "path", "file_path", "filePath", "prompt"];

/// The task's status; a task without one is running.
pub fn task_status(task: &ZCodeTaskMeta) -> ZCodeTaskPersistStatus {
    task.status.unwrap_or(ZCodeTaskPersistStatus::Running)
}

/// A duration as `1d 2h 3m 4s`, without the units that are 0.
pub fn format_task_running_duration(duration_ms: f64) -> String {
    let duration = duration_ms.max(0.0);
    let units = [
        ((duration / MS_IN_DAY).floor(), "d"),
        ((duration % MS_IN_DAY / MS_IN_HOUR).floor(), "h"),
        ((duration % MS_IN_HOUR / MS_IN_MINUTE).floor(), "m"),
        ((duration % MS_IN_MINUTE / MS_IN_SECOND).floor(), "s"),
    ];
    let parts: Vec<String> = units
        .iter()
        .filter(|(count, _)| *count > 0.0)
        .map(|(count, unit)| format!("{}{unit}", to_js_string(*count)))
        .collect();
    if parts.is_empty() {
        return "0s".to_string();
    }
    parts.join(" ")
}

fn messages(snapshot: Option<&ZCodeSessionFile>) -> &[ZCodePersistedMessage] {
    snapshot.map_or(&[], |snapshot| &snapshot.messages)
}

fn last_of(
    snapshot: Option<&ZCodeSessionFile>,
    role: ZCodePersistedMessageRole,
) -> Option<&ZCodePersistedMessage> {
    messages(snapshot)
        .iter()
        .rev()
        .find(|message| message.role == role)
}

/// The line of a task; the label is `Task` when there is none.
pub fn format_status_task_line(task: &ZCodeTaskMeta, label: Option<&str>) -> String {
    format!(
        "{}: {} ({})",
        label.unwrap_or("Task"),
        task.title,
        task.task_id
    )
}

/// How long a task has worked, as the interface shows it: a running one since the assistant's last
/// message, else since the user's, else since its creation; another one as long as the assistant's
/// last message says, else from its creation to its last change.
pub fn read_task_worked_duration_ms(
    snapshot: Option<&ZCodeSessionFile>,
    task: &ZCodeTaskMeta,
    now_ms: i64,
) -> Option<f64> {
    let assistant = last_of(snapshot, ZCodePersistedMessageRole::Assistant);
    if task_status(task) == ZCodeTaskPersistStatus::Running {
        let started_at = assistant
            .or_else(|| last_of(snapshot, ZCodePersistedMessageRole::User))
            .map_or(task.created_at, |message| message.timestamp);
        return Some(now_ms.saturating_sub(started_at).max(0) as f64);
    }
    assistant
        .and_then(|message| message.duration_ms)
        .or_else(|| {
            (task.updated_at >= task.created_at)
                .then(|| task.updated_at.saturating_sub(task.created_at) as f64)
        })
}

/// The files that the assistant's last turn changed. The summary of the task itself is no answer
/// here: it holds the changes of earlier turns as well.
pub fn read_latest_assistant_turn_change_summary(
    snapshot: Option<&ZCodeSessionFile>,
) -> Option<ZCodeTaskChangeSummary> {
    let file_changes = snapshot?.file_changes.as_ref()?;
    let latest_turn = messages(snapshot)
        .iter()
        .rev()
        .filter(|message| message.role == ZCodePersistedMessageRole::Assistant)
        .find_map(|message| message.turn_index)?;
    build_per_turn_change_summaries(file_changes)
        .into_iter()
        .find(|(turn, _)| *turn == latest_turn)
        .map(|(_, summary)| summary)
        .filter(|summary| summary.file_count > 0 && !summary.files.is_empty())
}

/// The text with each run of blanks as one blank and none at its ends.
pub fn normalize_status_progress_text(value: &str) -> String {
    let words: Vec<&str> = value
        .split(is_js_whitespace)
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

/// A text of a tool or of the assistant as it may go out: redacted whole, then its blanks joined.
fn outgoing(text: &str) -> String {
    normalize_status_progress_text(&redact_chat_text(text))
}

/// The head of an outgoing text. It takes a text that is redacted already: nothing is cut before.
fn truncate_status_progress_text(value: &str) -> String {
    // A text of at most 180 units has nothing behind the unit 180.
    if utf16::slice_from(value, PROGRESS_LENGTH).is_empty() {
        value.to_string()
    } else {
        format!("{}...", utf16::slice(value, 0, PROGRESS_LENGTH - 3))
    }
}

/// The end of a live text, 1,000 UTF-16 units unless told otherwise.
pub fn truncate_live_status_progress_text(value: &str, max_length: Option<usize>) -> String {
    let length = utf16::len(value);
    let max_length = max_length.unwrap_or(LIVE_PROGRESS_LENGTH);
    match i64::try_from(length.saturating_sub(max_length)) {
        Ok(start) if start > 0 => utf16::slice_from(value, start),
        _ => value.to_string(),
    }
}

/// The outgoing text of a tool's payload: the payload itself where it is a text, else its first
/// member that says what the tool does.
fn read_tool_text(value: &Value) -> Option<String> {
    let holds_text = |text: &&str| !text.trim_matches(is_js_whitespace).is_empty();
    let text = match value {
        Value::String(text) => Some(text.as_str()).filter(holds_text),
        Value::Object(record) => TOOL_TEXT_MEMBERS
            .iter()
            .filter_map(|name| record.get(*name)?.as_str())
            .find(holds_text),
        _ => None,
    }?;
    Some(outgoing(text))
}

/// The name of an enum's value on the wire.
fn wire_name(value: &impl Serialize) -> Option<String> {
    let value = serde_json::to_value(value).ok()?;
    value.as_str().map(str::to_string)
}

/// `title [status]: text`; `title` is redacted here, `text` is an outgoing text already.
fn format_tool_line(title: &str, status: Option<String>, text: Option<String>) -> String {
    let status = status.map_or(String::new(), |status| format!(" [{status}]"));
    let text = text.map_or(String::new(), |text| format!(": {text}"));
    format!("{}{status}{text}", outgoing(title))
}

fn format_status_tool_progress(tool: &ZCodePersistedToolCall) -> String {
    let title = [&tool.title, &tool.tool_name, &tool.kind]
        .into_iter()
        .find_map(Option::as_deref)
        .unwrap_or("tool");
    let text = read_tool_text(&tool.input)
        .or_else(|| tool.output.as_ref().and_then(read_tool_text))
        .or_else(|| tool.raw.as_ref().and_then(read_tool_text));
    format_tool_line(title, tool.status.as_ref().and_then(wire_name), text)
}

/// The progress line of a tool call that is running; None for an event that is no tool call. The
/// line is not cut.
pub fn format_status_stream_tool_progress(event: &ZCodeStreamEvent) -> Option<String> {
    match event {
        ZCodeStreamEvent::Mirrorable(TaskStreamMirrorableEvent::ToolCall(call)) => {
            let text = read_tool_text(&call.input).or_else(|| read_tool_text(&call.raw));
            Some(format_tool_line(&call.title, None, text))
        }
        ZCodeStreamEvent::Mirrorable(TaskStreamMirrorableEvent::ToolCallUpdate(update)) => {
            let title = update.title.as_deref().or(update.kind.as_deref());
            let text = [&update.input, &update.content]
                .into_iter()
                .find_map(|payload| payload.as_ref().and_then(read_tool_text))
                .or_else(|| read_tool_text(&update.raw));
            Some(format_tool_line(
                title.unwrap_or("tool"),
                wire_name(&update.status),
                text,
            ))
        }
        _ => None,
    }
}

/// The progress that one message of the assistant shows.
fn read_message_progress(message: &ZCodePersistedMessage) -> Option<String> {
    let shown = |text: &str| Some(outgoing(text)).filter(|text| !text.is_empty());
    let tools = message.tools.as_deref().unwrap_or_default();
    let tool_line = |tool: &ZCodePersistedToolCall| {
        Some(format_status_tool_progress(tool)).filter(|line| !line.is_empty())
    };
    let parts = message.parts.as_deref().unwrap_or_default();
    parts
        .iter()
        .rev()
        .find_map(|part| match part {
            ZCodePersistedMessagePart::Content { content }
            | ZCodePersistedMessagePart::Thought { content } => shown(content),
            ZCodePersistedMessagePart::ToolCall { tool_index } => usize::try_from(*tool_index)
                .ok()
                .and_then(|index| tools.get(index))
                .and_then(tool_line),
        })
        .or_else(|| shown(&message.content))
        .or_else(|| message.thought.as_deref().and_then(shown))
        .or_else(|| tools.last().and_then(tool_line))
}

/// The task's last progress, out of the assistant's messages alone: the last message can be the
/// user's, and what the user asked is no progress.
pub fn read_latest_task_progress(snapshot: Option<&ZCodeSessionFile>) -> Option<String> {
    messages(snapshot)
        .iter()
        .rev()
        .filter(|message| message.role == ZCodePersistedMessageRole::Assistant)
        .find_map(read_message_progress)
        .map(|text| truncate_status_progress_text(&text))
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};
    use zc_json::js_parse::js_json_parse;
    use zc_json::utf16::from_code_units;
    use zc_shared::feedback_privacy::{RedactFeedbackTextOptions, redact_feedback_text};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/status_formatting_probe.out");
    /// Stands where a key would stand, in a form that the redaction takes.
    const KEY: &str = "Invented1234567890abcdefKEY";

    /// The rows of a kind with their lines in the record.
    fn rows(kind: &str, count: usize) -> Vec<(usize, Value)> {
        let rows: Vec<_> = RECORD
            .lines()
            .enumerate()
            .map(|(line, text)| (line + 1, js_json_parse(text).expect("a row is JSON")))
            .filter(|(_, row)| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    fn typed<T: DeserializeOwned>(value: Value, line: usize) -> T {
        match serde_json::from_value(value) {
            Ok(value) => value,
            Err(_) => panic!("line {line}: the port's type does not read the row"),
        }
    }

    fn task(row: &Value, line: usize) -> ZCodeTaskMeta {
        let mut task = row["task"].clone();
        task["mode"] = json!("default");
        typed(task, line)
    }

    fn snapshot(value: &Value, line: usize) -> Option<ZCodeSessionFile> {
        if value.is_null() {
            return None;
        }
        let mut value = value.clone();
        value["meta"] = json!({
            "taskId": "t1", "traceId": "tr", "title": "A title", "workspacePath": "/w",
            "createdAt": 1, "updatedAt": 1, "mode": "default",
        });
        Some(typed(value, line))
    }

    /// The text that a row expects: a half pair of the original is U+FFFD here.
    fn expected(row: &Value) -> Option<String> {
        if let Some(units) = row.get("units").and_then(Value::as_array) {
            let units: Vec<u16> = units
                .iter()
                .filter_map(Value::as_u64)
                .filter_map(|unit| u16::try_from(unit).ok())
                .collect();
            return Some(from_code_units(&units));
        }
        row["value"].as_str().map(str::to_string)
    }

    fn check(kind: &str, count: usize, answer: impl Fn(&Value, usize) -> Option<String>) {
        let wrong: Vec<_> = rows(kind, count)
            .into_iter()
            .filter(|(line, row)| answer(row, *line) != expected(row))
            .map(|(line, _)| line)
            .collect();
        assert!(wrong.is_empty(), "{kind}: lines {wrong:?} of the record");
    }

    #[test]
    fn durations_lines_and_plain_texts_are_the_originals() {
        check("duration", 19, |row, _| {
            row["ms"].as_f64().map(format_task_running_duration)
        });
        check("line", 2, |row, line| {
            let task = task(row, line);
            Some(format_status_task_line(&task, row["label"].as_str()))
        });
        check("normalize", 7, |row, _| {
            row["text"].as_str().map(normalize_status_progress_text)
        });
    }

    #[test]
    fn a_live_text_keeps_its_end() {
        check("live", 8, |row, _| {
            let max = row["max"]
                .as_u64()
                .and_then(|max| usize::try_from(max).ok());
            let text = row["text"].as_str()?;
            Some(truncate_live_status_progress_text(text, max))
        });
    }

    #[test]
    fn a_status_and_a_worked_time_are_the_originals() {
        let mut wrong = Vec::new();
        for (line, row) in rows("worked", 48) {
            let task = task(&row, line);
            let snapshot = snapshot(&row["snapshot"], line);
            let status = json!(task_status(&task));
            let worked = read_task_worked_duration_ms(snapshot.as_ref(), &task, 1_800_000_000_000);
            if status != row["status"] || worked != row["value"].as_f64() {
                wrong.push(line);
            }
        }
        assert!(wrong.is_empty(), "lines {wrong:?} of the record");
    }

    #[test]
    fn the_files_of_the_last_turn_are_the_originals() {
        let mut wrong = Vec::new();
        for (line, row) in rows("summary", 8) {
            let snapshot = snapshot(&row["snapshot"], line);
            let summary = read_latest_assistant_turn_change_summary(snapshot.as_ref());
            if json!(summary) != row["value"] {
                wrong.push(line);
            }
        }
        assert!(wrong.is_empty(), "lines {wrong:?} of the record");
    }

    #[test]
    fn a_running_tool_and_the_last_progress_are_the_originals() {
        check("event", 94, |row, line| {
            format_status_stream_tool_progress(&typed(row["event"].clone(), line))
        });
        // Two rows are void: the probe gave a saved call a state that its type does not allow.
        let void = std::cell::Cell::new(0);
        // Twelve rows hold a run of 175 or more letters, which the redaction takes for a key: the
        // cut alone is compared with the original there, and the answer with the redacted text.
        let runs = std::cell::Cell::new(0);
        check("progress", 102, |row, line| {
            let message = &row["snapshot"]["messages"][0];
            let tool = &message["tools"][0];
            if tool["status"] == "pending" || tool["status"] == "in_progress" {
                void.set(void.get() + 1);
                return expected(row);
            }
            let answer = read_latest_task_progress(snapshot(&row["snapshot"], line).as_ref());
            let run = "x".repeat(175);
            let content = [&message["content"], &message["parts"][0]["content"]]
                .into_iter()
                .filter_map(Value::as_str)
                .find(|text| text.contains(&run))
                .map(str::to_string);
            let command = tool["input"]["command"].as_str();
            let whole = content.or_else(|| {
                command
                    .filter(|text| text.contains(&run))
                    .map(|text| format!("T: {text}"))
            });
            let Some(whole) = whole else {
                return answer;
            };
            runs.set(runs.get() + 1);
            assert!(answer == Some(outgoing(&whole)), "line {line}: redacted");
            Some(truncate_status_progress_text(&whole))
        });
        assert_eq!((void.get(), runs.get()), (2, 12), "void rows and runs");
    }

    /// An empty title, name or kind names the tool: only one that is not there is passed over.
    #[test]
    fn an_empty_title_is_a_title() {
        let record = include_str!("../../../../lanes/t26/status_formatting_title_probe.out");
        assert_eq!(record.lines().count(), 24);
        let wrong: Vec<_> = (1..)
            .zip(record.lines())
            .filter(|&(line, text)| {
                let row = js_json_parse(text).expect("a row is JSON");
                let answer = if row["kind"] == "event" {
                    format_status_stream_tool_progress(&typed(row["event"].clone(), line))
                } else {
                    read_latest_task_progress(snapshot(&row["snapshot"], line).as_ref())
                };
                answer != expected(&row)
            })
            .map(|(line, _)| line)
            .collect();
        assert!(wrong.is_empty(), "lines {wrong:?} of the record");
    }

    fn event(more: Value) -> ZCodeStreamEvent {
        let mut event = json!({
            "type": "tool_call_update", "taskId": "t1", "traceId": "tr", "toolId": "id",
            "status": "completed", "raw": null,
        });
        for (name, value) in more.as_object().expect("an object") {
            event[name] = value.clone();
        }
        typed(event, 0)
    }

    fn progress(message: Value) -> Option<String> {
        let mut message = message;
        message["role"] = json!("assistant");
        message["timestamp"] = json!(1);
        if message.get("content").is_none() {
            message["content"] = json!("");
        }
        read_latest_task_progress(snapshot(&json!({ "messages": [message] }), 0).as_ref())
    }

    /// None of the measured forms of a key passes through a tool's line; 15 of them pass the
    /// original's redaction alone.
    #[test]
    fn a_command_line_goes_out_as_the_redaction_leaves_it() {
        let mut passed = Vec::new();
        for (_, row) in rows("redact", 39) {
            let form = row["form"].as_str().expect("a form").to_string();
            let text = row["text"].as_str().expect("a text");
            let left = row["value"].as_str().expect("a value");
            let same = redact_feedback_text(text, RedactFeedbackTextOptions::default()) == left;
            assert!(same, "{form}: the redaction differs from the original's");
            let answer =
                format_status_stream_tool_progress(&event(json!({ "title": "T", "input": text })));
            if answer_holds_key(answer.as_deref()) {
                passed.push(form);
                continue;
            }
            let left = zc_shared::feedback_privacy::redact_chat_text(text);
            let line = format!("T [completed]: {}", normalize_status_progress_text(&left));
            assert!(answer == Some(line), "{form}: the line of the tool");
        }
        assert!(passed.is_empty(), "these forms pass: {passed:?}");
    }

    fn answer_holds_key(answer: Option<&str>) -> bool {
        answer.is_some_and(|answer| answer.contains(KEY))
    }

    /// Every payload in which a tool's text can stand: the whole text and each of the five members.
    fn payloads() -> Vec<(&'static str, Value)> {
        let text = format!("tool --token={KEY} run");
        let mut payloads = vec![("the whole payload", json!(text))];
        for name in ["command", "path", "file_path", "filePath", "prompt"] {
            payloads.push((name, json!({ name: text })));
        }
        payloads
    }

    #[test]
    fn no_text_of_a_running_tool_brings_a_key_into_the_chat() {
        let check = |place: &str, more: Value| {
            let answer = format_status_stream_tool_progress(&event(more));
            assert!(
                answer
                    .as_ref()
                    .is_some_and(|answer| answer.contains("[REDACTED]")),
                "{place}: the text is not in the answer"
            );
            assert!(!answer_holds_key(answer.as_deref()), "{place}: the key");
        };
        let text = format!("tool --token={KEY} run");
        check("title", json!({ "title": text }));
        check("kind", json!({ "kind": text }));
        for (name, payload) in payloads() {
            for place in ["input", "content", "raw"] {
                check(&format!("{place}, {name}"), json!({ place: payload }));
            }
        }
    }

    #[test]
    fn no_text_of_a_saved_tool_or_of_the_assistant_brings_a_key_into_the_chat() {
        let check = |place: &str, message: Value| {
            let answer = progress(message);
            assert!(
                answer
                    .as_ref()
                    .is_some_and(|answer| answer.contains("[REDACTED]")),
                "{place}: the text is not in the answer"
            );
            assert!(!answer_holds_key(answer.as_deref()), "{place}: the key");
        };
        let text = format!("tool --token={KEY} run");
        for place in ["title", "toolName", "kind"] {
            check(place, json!({ "tools": [{ place: text }] }));
        }
        for (name, payload) in payloads() {
            for place in ["input", "output", "raw"] {
                let tool = json!({ place: payload });
                check(
                    &format!("{place}, {name}, the last tool"),
                    json!({ "tools": [tool] }),
                );
                let part = json!([{ "type": "tool-call", "toolIndex": 0 }]);
                check(
                    &format!("{place}, {name}, a part"),
                    json!({ "tools": [tool], "parts": part }),
                );
            }
        }
        check("the assistant's text", json!({ "content": text }));
        check("the assistant's thought", json!({ "thought": text }));
        for kind in ["content", "thought"] {
            let parts = json!([{ "type": kind, "content": text }]);
            check(
                &format!("a part of the kind {kind}"),
                json!({ "parts": parts }),
            );
        }
    }

    /// The edge of 180 units falls into the key. A text that was cut first and redacted afterwards
    /// is shorter than 180 units: the length shows the order.
    #[test]
    fn a_text_is_redacted_before_it_is_cut() {
        let head = &KEY[..8];
        let text = format!(
            "{}https://name:{KEY}@host.example.test/a {}",
            "word ".repeat(28),
            "word ".repeat(10)
        );
        for (place, message) in [
            ("a tool", json!({ "tools": [{ "input": text }] })),
            ("the text", json!({ "content": text })),
            ("the thought", json!({ "thought": text })),
            (
                "a part",
                json!({ "parts": [{ "type": "content", "content": text }] }),
            ),
        ] {
            let answer = progress(message).unwrap_or_default();
            assert_eq!(zc_json::utf16::len(&answer), 180, "{place}: the length");
            assert!(answer.ends_with("..."), "{place}: the cut");
            assert!(!answer.contains(head), "{place}: the head of the key");
        }
    }

    #[test]
    fn an_event_that_is_no_tool_call_has_no_line() {
        let event = json!({
            "type": "turn_steer_queued", "taskId": "t1", "traceId": "tr", "pendingInputId": "p",
            "content": "text",
        });
        assert!(format_status_stream_tool_progress(&typed(event, 0)).is_none());
    }
}
