//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/parsers/json.ts` (89 lines).
//!
//! Differences:
//! - `JSON.parse` is `serde_json::from_str`; when the text is not JSON the error carries the
//!   message of `serde_json`, not the `JSON Parse error: ...` text of the JavaScript engine.
//! - The fence regular expression ``/```(?:json)?\s*([\s\S]*?)\s*```/`` is written as a scan
//!   with the same leftmost, lazy result; `\s` and `trim()` use the JavaScript white space set.
//! - `key in record` sees only the record's own keys (the records come from `JSON.parse`; an
//!   inherited name such as `constructor` is never one of the keys asked for).

use std::collections::HashSet;
use std::fmt;

use serde_json::{Map, Value};
use zc_json::number::{is_integer, is_js_whitespace};
use zc_json::stringify::js_entries;

/// A plain `throw new Error(message)` of the workflow code: the text of the original `Error`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowError {
    pub message: String,
}

impl WorkflowError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for WorkflowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for WorkflowError {}

pub(crate) const PLANNER_JSON_ERROR: &str =
    "Workflow planner did not return JSON graph expansion data";

fn json_parse(text: &str) -> Result<Value, WorkflowError> {
    serde_json::from_str(text).map_err(|error| WorkflowError::new(error.to_string()))
}

fn skip_js_whitespace(text: &str, mut at: usize) -> usize {
    while let Some(c) = text[at..].chars().next() {
        if !is_js_whitespace(c) {
            break;
        }
        at += c.len_utf8();
    }
    at
}

/// The capture of ``/```(?:json)?\s*([\s\S]*?)\s*```/``, or `None` when it does not match.
fn fenced_capture(text: &str) -> Option<&str> {
    let open = text.find("```")?;
    let mut start = open + 3;
    if text[start..].starts_with("json") {
        start += 4;
    }
    start = skip_js_whitespace(text, start);
    let close = start + text[start..].find("```")?;
    let body = &text[start..close];
    Some(body.trim_end_matches(is_js_whitespace))
}

pub fn parse_planner_json(response: &str) -> Result<Value, WorkflowError> {
    let trimmed = response.trim_matches(is_js_whitespace);
    if trimmed.starts_with('{') {
        return json_parse(trimmed);
    }
    if let Some(fenced) = fenced_capture(trimmed).filter(|body| !body.is_empty()) {
        return json_parse(fenced);
    }
    let start = trimmed.find('{');
    let end = trimmed.rfind('}');
    if let (Some(start), Some(end)) = (start, end)
        && end > start
    {
        return json_parse(&trimmed[start..=end]);
    }
    Err(WorkflowError::new(PLANNER_JSON_ERROR))
}

pub fn is_record(value: &Value) -> bool {
    value.is_object()
}

fn normalize_loose_field_key(key: &str) -> String {
    key.trim_matches(is_js_whitespace)
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

pub fn read_loose_value<'a>(record: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for key in keys {
        if let Some(value) = record.get(*key) {
            return Some(value);
        }
    }

    let normalized_keys: HashSet<String> = keys
        .iter()
        .map(|key| normalize_loose_field_key(key))
        .filter(|key| !key.is_empty())
        .collect();
    if normalized_keys.is_empty() {
        return None;
    }

    js_entries(record)
        .into_iter()
        .find(|(key, _)| normalized_keys.contains(&normalize_loose_field_key(key)))
        .map(|(_, value)| value)
}

pub fn read_loose_array<'a>(
    record: &'a Map<String, Value>,
    keys: &[&str],
) -> Option<&'a Vec<Value>> {
    read_loose_value(record, keys).and_then(Value::as_array)
}

pub fn read_loose_string(record: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    string_value(read_loose_value(record, keys))
}

pub fn read_loose_string_array(record: &Map<String, Value>, keys: &[&str]) -> Option<Vec<String>> {
    let value = read_loose_value(record, keys)?.as_array()?;
    Some(
        value
            .iter()
            .filter_map(|item| string_value(Some(item)))
            .collect(),
    )
}

pub fn read_loose_boolean(record: &Map<String, Value>, keys: &[&str]) -> Option<bool> {
    read_loose_value(record, keys).and_then(Value::as_bool)
}

/// `typeof value === "number" && Number.isInteger(value) && value > 0`; the number itself is
/// returned so that it prints as the original printed it.
pub fn read_loose_positive_integer(record: &Map<String, Value>, keys: &[&str]) -> Option<Value> {
    let value = read_loose_value(record, keys)?;
    let number = value.as_f64()?;
    if is_integer(number) && number > 0.0 {
        zc_json::number::canonical(number).map(Value::Number)
    } else {
        None
    }
}

pub fn string_value(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    let trimmed = text.trim_matches(is_js_whitespace);
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows printed by `lanes/t19/parsers_probe.ts` for `parsePlannerJson`: input, then either
    /// `{"ok": value}` or `{"err": message}`. A `JSON.parse` failure is compared as a failure
    /// only (see the module header).
    #[test]
    fn parse_planner_json_matches_the_original() {
        let rows = include_str!("../../../../../../lanes/t19/parsers_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            if row[0] != "json" {
                continue;
            }
            let input = row[2].as_str().expect("input");
            let got = parse_planner_json(input);
            match (&row[3].get("ok"), got) {
                (Some(expected), Ok(value)) => {
                    assert_eq!(
                        zc_json::stringify::to_string(&value),
                        zc_json::stringify::to_string(expected),
                        "{line}"
                    );
                }
                (None, Err(error)) => {
                    let message = row[3]["err"].as_str().expect("err");
                    if !message.starts_with("JSON Parse error") {
                        assert_eq!(error.message, message, "{line}");
                    }
                }
                (_, other) => panic!("{line}: {other:?}"),
            }
            replayed += 1;
        }
        assert!(replayed > 0);
    }

    #[test]
    fn loose_reads() {
        let record = serde_json::json!({"Node_ID": " x ", "n": 2.0, "f": 1.5, "b": true});
        let record = record.as_object().expect("object");
        assert_eq!(read_loose_string(record, &["nodeId"]).as_deref(), Some("x"));
        assert_eq!(
            read_loose_positive_integer(record, &["n"]),
            Some(serde_json::json!(2))
        );
        assert_eq!(read_loose_positive_integer(record, &["f"]), None);
        assert_eq!(read_loose_boolean(record, &["b"]), Some(true));
        assert_eq!(read_loose_value(record, &["--"]), None);
    }
}
