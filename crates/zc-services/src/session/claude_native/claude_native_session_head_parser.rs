//! Port of `packages/services/src/session/claude-native/claudeNativeSessionHeadParser.ts` (224
//! lines): the working directory, the title and the time of a session, from the first records of
//! its history file, and whether the file belongs to a side chain.
//!
//! Pure functions over records that are already parsed: no file, no error, no log line. The first
//! user record with visible text gives the title and the time; the path comes from the first record
//! with visible text that holds one, up to that user record.
//!
//! THE CALLER OWES A BOUND ON THE NUMBER OF RECORDS AND ON THE LENGTH OF A TEXT: this file has none
//! of its own, as the original has none. Only the title is cut, to 50 UTF-16 units.
//!
//! THE TITLE IS A USER'S TEXT AND CAN HOLD A SECRET, as in the original.
//! [`ClaudeNativeSessionHeadInfo`] holds it and a user's path, so it has no `Debug` and no serde.
//!
//! THE ZONE IS HANDED IN. The original asks the zone of its machine through `Date.parse`; here the
//! caller hands in the zone of the machine it runs on, and nothing in this file asks for it.
//! `local_offset_ms` is handed A WALL-CLOCK READING in milliseconds, taken as if it were UTC, and
//! not an instant (crates/zc-json/src/date.rs, line 268); it answers the zone's offset east of UTC
//! in milliseconds. It is asked only for a date text that names no zone.
//!
//! RECORDED DIFFERENCE, 14 rows, each named in the test. In both cases the value is no time here,
//! and the next of the ten places is asked; no value is read as a wrong time.
//! - A time is an `i64`. A number whose whole part lies outside `i64`, or its text, is no time; the
//!   original answers the number itself (8 rows). Every other fraction is cut toward zero, where
//!   the original cuts it.
//! - A date with slashes, the year first or last, with a time behind it or without one, is no time
//!   (6 rows); node reads it. THIS IS A DEBT OF ANOTHER FILE: crates/zc-json/src/date.rs,
//!   `parse_legacy`, lines 451 to 453, refuses a word with a slash.
//!
//! Proven by the 200 rows behind `meta` of lanes/t26/claude_session_head_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured).

use std::sync::LazyLock;

use serde_json::Value;
use zc_json::date::parse_date_local;
use zc_json::number::{is_js_whitespace, parse_js_number};
use zc_regex::JsRegex;

use crate::session::claude_native::json_line_record::{JsonLineRecord, read_trimmed_string};
use crate::session::session_title::derive_session_title;

static IDE_OPENED_FILE_TAG: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(r"<ide_opened_file>[\s\S]*?<\/ide_opened_file>", "gi")
        .expect("the pattern of an opened file is valid")
});

static COMMAND_TAG_BLOCK: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(
        r"<(?:local-command|command)-[^>]+>[\s\S]*?<\/(?:local-command|command)-[^>]+>",
        "gi",
    )
    .expect("the pattern of a command is valid")
});

/// What the first records of a session's history file say of it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ClaudeNativeSessionHeadInfo {
    /// The directory in which the session ran.
    pub workspace_path: Option<String>,
    /// The beginning of the first visible text of the user.
    pub preview_title: Option<String>,
    /// When that text was written, in milliseconds since the epoch.
    pub created_at: Option<i64>,
}

/// The member `key` when it is an object.
fn object<'a>(entry: &'a JsonLineRecord, key: &str) -> Option<&'a JsonLineRecord> {
    entry.get(key)?.as_object()
}

/// Whether the member `key` is `true` itself.
fn is_true(record: Option<&JsonLineRecord>, key: &str) -> bool {
    record.and_then(|record| record.get(key)) == Some(&Value::Bool(true))
}

/// The whole part of a positive number; nothing when it lies outside `i64`.
fn whole_part(value: f64) -> Option<i64> {
    // 2^63, the first number beyond i64, is a float of its own; `i64::MAX` is not.
    const BEYOND: f64 = 9_223_372_036_854_775_808.0;
    let whole = value.trunc();
    (whole < BEYOND).then_some(whole as i64)
}

/// A number above 10^12 counts as milliseconds, one above 10^9 as seconds, any other as no time.
fn number_to_ms(value: f64) -> Option<i64> {
    if value > 1_000_000_000_000.0 {
        whole_part(value)
    } else if value > 1_000_000_000.0 {
        whole_part(value * 1000.0)
    } else {
        None
    }
}

fn to_timestamp_ms(value: &Value, local_offset_ms: &dyn Fn(i64) -> i64) -> Option<i64> {
    let text = match value {
        Value::Number(number) => return number_to_ms(number.as_f64()?),
        Value::String(text) => text.trim_matches(is_js_whitespace),
        _ => return None,
    };
    if text.is_empty() {
        return None;
    }
    let number = parse_js_number(text);
    if number.is_finite() {
        number_to_ms(number)
    } else {
        parse_date_local(text, local_offset_ms)
    }
}

/// The first of the ten places of a record that holds a time.
fn read_entry_timestamp(
    entry: &JsonLineRecord,
    local_offset_ms: &dyn Fn(i64) -> i64,
) -> Option<i64> {
    let message = object(entry, "message");
    let request = object(entry, "request");
    [
        entry.get("timestamp"),
        entry.get("createdAt"),
        entry.get("updatedAt"),
        entry.get("created_at"),
        entry.get("updated_at"),
        entry.get("time"),
        message.and_then(|message| message.get("timestamp")),
        message.and_then(|message| message.get("createdAt")),
        message.and_then(|message| message.get("updatedAt")),
        request.and_then(|request| request.get("timestamp")),
    ]
    .into_iter()
    .flatten()
    .find_map(|value| to_timestamp_ms(value, local_offset_ms))
}

fn read_entry_workspace_path(entry: &JsonLineRecord) -> Option<String> {
    let cwd = |record: Option<&JsonLineRecord>| read_trimmed_string(record?.get("cwd"));
    cwd(Some(entry))
        .or_else(|| cwd(object(entry, "message")))
        .or_else(|| cwd(object(entry, "request")))
}

fn read_entry_model(entry: &JsonLineRecord) -> Option<String> {
    read_trimmed_string(entry.get("model"))
        .or_else(|| read_trimmed_string(object(entry, "message")?.get("model")))
}

fn is_claude_native_sidechain_entry(entry: &JsonLineRecord) -> bool {
    is_true(Some(entry), "isSidechain")
        || is_true(object(entry, "message"), "isSidechain")
        || is_true(object(entry, "request"), "isSidechain")
}

/// Whether one of the records is marked as part of a side chain.
pub fn has_claude_native_sidechain_marker(entries: &[JsonLineRecord]) -> bool {
    entries.iter().any(is_claude_native_sidechain_entry)
}

/// The text without the blocks that the editor and the commands put into it.
fn sanitize_claude_visible_text(text: &str) -> String {
    let text = IDE_OPENED_FILE_TAG.replace(text, " ");
    let text = COMMAND_TAG_BLOCK.replace(&text, " ");
    text.replace("\r\n", "\n")
        .trim_matches(is_js_whitespace)
        .to_owned()
}

/// An error of the service or a record that the program made up: no answer of the model.
fn is_claude_native_non_visible_assistant_entry(entry: &JsonLineRecord) -> bool {
    is_true(Some(entry), "isApiErrorMessage")
        || is_true(object(entry, "message"), "isApiErrorMessage")
        || read_entry_model(entry).as_deref() == Some("<synthetic>")
}

fn extract_text_field(item: &JsonLineRecord) -> String {
    read_trimmed_string(item.get("text"))
        .or_else(|| read_trimmed_string(item.get("content")))
        .unwrap_or_default()
}

/// The visible text of a content: a text, or a list whose texts and whose objects that `counts`
/// lets through are put together with `joint` between them. Nothing when no text is left.
fn visible_text(
    content: Option<&Value>,
    counts: impl Fn(&JsonLineRecord) -> bool,
    joint: &str,
) -> Option<String> {
    let parts = match content? {
        Value::String(text) => vec![sanitize_claude_visible_text(text)],
        Value::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Value::String(text) => Some(sanitize_claude_visible_text(text)),
                Value::Object(item) if counts(item) => {
                    Some(sanitize_claude_visible_text(&extract_text_field(item)))
                }
                _ => None,
            })
            .filter(|part| !part.is_empty())
            .collect(),
        _ => return None,
    };
    let text = parts.join(joint);
    (!text.is_empty()).then_some(text)
}

fn extract_claude_user_text(entry: &JsonLineRecord) -> Option<String> {
    let message = object(entry, "message");
    if entry.get("type")? != "user" || is_true(Some(entry), "isMeta") || is_true(message, "isMeta")
    {
        return None;
    }
    let content = message
        .and_then(|message| message.get("content"))
        .filter(|content| !content.is_null())
        .or_else(|| object(entry, "request")?.get("prompt"));
    let is_visible =
        |item: &JsonLineRecord| item.get("type").is_none_or(|kind| kind != "tool_result");
    visible_text(content, is_visible, "\n\n")
}

fn extract_claude_assistant_text(entry: &JsonLineRecord) -> Option<String> {
    if entry.get("type")? != "assistant" || is_claude_native_non_visible_assistant_entry(entry) {
        return None;
    }
    let is_visible = |item: &JsonLineRecord| item.get("type").is_some_and(|kind| kind == "text");
    visible_text(object(entry, "message")?.get("content"), is_visible, "")
}

/// The path, the title and the time of the session that begins with `entries`. `local_offset_ms`
/// answers the offset of the caller's zone for a wall-clock reading (see the header).
pub fn extract_claude_native_session_head_info(
    entries: &[JsonLineRecord],
    local_offset_ms: &dyn Fn(i64) -> i64,
) -> ClaudeNativeSessionHeadInfo {
    let mut workspace_path = None;
    for entry in entries {
        let user_text = extract_claude_user_text(entry);
        if workspace_path.is_none()
            && (user_text.is_some() || extract_claude_assistant_text(entry).is_some())
        {
            workspace_path = read_entry_workspace_path(entry);
        }
        if let Some(user_text) = user_text {
            return ClaudeNativeSessionHeadInfo {
                workspace_path,
                preview_title: Some(derive_session_title(&user_text, &[])),
                created_at: read_entry_timestamp(entry, local_offset_ms),
            };
        }
    }
    ClaudeNativeSessionHeadInfo {
        workspace_path,
        ..ClaudeNativeSessionHeadInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use zc_json::date::parse_date_local;
    use zc_json::js_parse::js_json_parse;

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/claude_session_head_probe.out");

    /// The rows whose value lies beyond `i64`. The port's side of each is the time of the next
    /// place, `fallback` of `meta`.
    const BEYOND_I64: &[&str] = &[
        "number:9223372036854776000",
        "number:10000000000000000000",
        "number:1e+300",
        "number:1.7976931348623157e+308",
        "number-as-text:\"9223372036854776000\"",
        "number-as-text:\"10000000000000000000\"",
        "number-as-text:\"1e+300\"",
        "number-as-text:\"1.7976931348623157e+308\"",
    ];

    /// The rows that differ ONLY UNTIL crates/zc-json/src/date.rs TAKES SLASHES: on that day both
    /// tests below fail on exactly these six, and this list goes. Until then the port's side of
    /// each is the time of the next place, `fallback` of `meta`.
    const DIFFERENT_UNTIL_DATE_RS_TAKES_SLASHES: &[&str] = &[
        "date:\"2026/07/02\"",
        "date:\"7/2/2026\"",
        "date:\"7/2/2026 10:00\"",
        "date:\"1/2/2026 10:00\"",
        "date:\"2026/07/02 10:00\"",
        "date:\"2026/01/02 10:00\"",
    ];

    fn rows() -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| js_json_parse(line).expect("a row is JSON"))
            .collect()
    }

    fn text<'a>(row: &'a Value, member: &str) -> &'a str {
        row[member].as_str().expect("a text")
    }

    fn entries(row: &Value) -> Vec<JsonLineRecord> {
        let entries = row["entries"].as_array().expect("a list of records");
        entries
            .iter()
            .map(|entry| entry.as_object().expect("a record").clone())
            .collect()
    }

    /// The fixture zone of the record, asked with a wall-clock reading.
    fn zone_offset(meta: &Value) -> impl Fn(i64) -> i64 {
        let zone = &meta["zone"];
        let number = |member: &str| zone[member].as_i64().expect("a number of the zone");
        let (winter, summer) = (number("winter_offset_ms"), number("summer_offset_ms"));
        let from = number("summer_from") + summer;
        let until = number("summer_until") + summer;
        move |wall_ms| {
            if (from..until).contains(&wall_ms) {
                summer
            } else {
                winter
            }
        }
    }

    #[test]
    fn a_side_chain_is_found_as_the_original_finds_it() {
        let mut failed = Vec::new();
        let mut count = 0;
        for row in rows() {
            if row["kind"] != "sidechain" {
                continue;
            }
            count += 1;
            if Value::Bool(has_claude_native_sidechain_marker(&entries(&row))) != row["answer"] {
                failed.push(text(&row, "name").to_owned());
            }
        }
        assert!(failed.is_empty(), "{} rows: {failed:?}", failed.len());
        assert_eq!(count, 11);
    }

    #[test]
    fn a_head_is_read_as_the_original_reads_it() {
        let rows = rows();
        let fallback = rows[0]["fallback"].as_f64();
        let offset = zone_offset(&rows[0]);
        let mut failed = Vec::new();
        let (mut count, mut differences) = (0, 0);
        for row in &rows[1..] {
            let (kind, name) = (text(row, "kind"), text(row, "name"));
            if kind == "sidechain" {
                continue;
            }
            count += 1;
            let answer = &row["answer"];
            let mut created_at = answer["createdAt"].as_f64();
            let slashed = DIFFERENT_UNTIL_DATE_RS_TAKES_SLASHES.contains(&name);
            if slashed || BEYOND_I64.contains(&name) {
                differences += 1;
                if created_at == fallback {
                    failed.push(format!("{kind} {name}: no difference"));
                }
                created_at = fallback;
            } else if kind == "difference" {
                failed.push(format!("{kind} {name}: in no list"));
            }
            let head = extract_claude_native_session_head_info(&entries(row), &offset);
            if head.workspace_path.as_deref() != answer["workspacePath"].as_str() {
                failed.push(format!("{kind} {name}: path"));
            }
            if head.preview_title.as_deref() != answer["previewTitle"].as_str() {
                failed.push(format!("{kind} {name}: title"));
            }
            // The largest number of the record has more digits than JavaScript prints.
            if head.created_at.map(|at| at as f64) != created_at {
                failed.push(format!("{kind} {name}: time"));
            }
        }
        let first = &failed[..failed.len().min(12)];
        assert!(
            failed.is_empty(),
            "{} finds, first {first:#?}",
            failed.len()
        );
        assert_eq!((count, differences), (189, 14));
    }

    #[test]
    fn the_shared_date_function_refuses_no_date_of_the_rows_but_the_slashed_ones() {
        let rows = rows();
        let fallback = rows[0]["fallback"].as_i64();
        let offset = zone_offset(&rows[0]);
        let mut failed = Vec::new();
        let mut count = 0;
        for row in &rows[1..] {
            let name = text(row, "name");
            if !name.starts_with("date:") {
                continue;
            }
            count += 1;
            let slashed = DIFFERENT_UNTIL_DATE_RS_TAKES_SLASHES.contains(&name);
            let answer = row["answer"]["createdAt"].as_i64();
            let expected = answer.filter(|_| !slashed && answer != fallback);
            let date = row["entries"][0]["timestamp"].as_str().expect("a date");
            if parse_date_local(date, &offset) != expected {
                failed.push(name);
            }
        }
        assert!(failed.is_empty(), "{} dates: {failed:#?}", failed.len());
        assert_eq!(count, 19);
    }
}
