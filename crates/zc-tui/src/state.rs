//! Port of `apps/zcode-cli/packages/tui/src/state.ts`: the small field readers and formatters the
//! session event handling uses (`asRecord`, `stringField`, `numberField`, `booleanField`,
//! `formatNumber`, `formatDuration`, `truncatePlain`, `matchesText`, `describeSessionEvent`).
//!
//! `asRecord` returns a borrowed object (the shared empty object for anything that is not one).
//! Lengths and slices count UTF-16 units as JavaScript does.

use std::sync::OnceLock;

use serde_json::{Map, Value};
use zc_contracts::events::session_events::SessionEvent;

/// `{ text, attachmentCount }` of `normalizePromptInput`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedPromptInput {
    /// The prompt text.
    pub text: String,
    /// How many attachments the prompt carries.
    pub attachment_count: usize,
}

/// The text and attachment count of a prompt.
pub fn normalize_prompt_input(input: &crate::types::TuiPromptInput) -> NormalizedPromptInput {
    match input {
        crate::types::TuiPromptInput::Text(text) => NormalizedPromptInput {
            attachment_count: 0,
            text: text.clone(),
        },
        crate::types::TuiPromptInput::Prompt(prompt) => NormalizedPromptInput {
            attachment_count: prompt.attachments.as_ref().map_or(0, Vec::len),
            text: prompt.text.clone(),
        },
    }
}

/// The event's type with `_` read as a space (`turn started`).
pub fn describe_session_event(event: &SessionEvent) -> String {
    event.type_.as_str().replace('_', " ")
}

/// The shared empty object.
fn empty_record() -> &'static Map<String, Value> {
    static EMPTY: OnceLock<Map<String, Value>> = OnceLock::new();
    EMPTY.get_or_init(Map::new)
}

/// `value` when it is an object, else the empty object (arrays are objects in JavaScript, but
/// none of the callers reads a key of an array).
pub fn as_record(value: &Value) -> &Map<String, Value> {
    match value {
        Value::Object(record) => record,
        _ => empty_record(),
    }
}

/// `as_record` of the field `key` of `record` (`asRecord(record.key)`).
pub fn record_field<'a>(record: &'a Map<String, Value>, key: &str) -> &'a Map<String, Value> {
    record.get(key).map_or(empty_record(), as_record)
}

/// A non-empty string field.
pub fn string_field<'a>(value: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    match value.get(key) {
        Some(Value::String(field)) if !field.is_empty() => Some(field),
        _ => None,
    }
}

/// A finite number field.
pub fn number_field(value: &Map<String, Value>, key: &str) -> Option<f64> {
    value
        .get(key)
        .and_then(Value::as_f64)
        .filter(|field| field.is_finite())
}

/// A boolean field.
pub fn boolean_field(value: &Map<String, Value>, key: &str) -> Option<bool> {
    value.get(key).and_then(Value::as_bool)
}

/// `value.toLocaleString("en-US")`: thousands separated by commas, at most three fraction digits.
pub fn format_number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { "\u{221e}" } else { "-\u{221e}" }.to_string();
    }
    let rounded = if value.abs() < 1e21 {
        zc_json::number::to_fixed(value.abs(), 3)
    } else {
        format!("{:.0}", value.abs())
    };
    let (whole, fraction) = rounded.split_once('.').unwrap_or((&rounded, ""));
    let fraction = fraction.trim_end_matches('0');
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let negative = value < 0.0 && (whole != "0" || !fraction.is_empty());
    let sign = if negative { "-" } else { "" };
    if fraction.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}.{fraction}")
    }
}

/// `Math.round`: halves round up.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// A duration as the sidebar shows it: `-` when unknown, `850ms`, `1.5s`, `12s`.
pub fn format_duration(duration_ms: Option<f64>) -> String {
    let Some(duration_ms) = duration_ms.filter(|ms| ms.is_finite() && *ms >= 0.0) else {
        return "-".to_string();
    };
    if duration_ms < 1_000.0 {
        return format!("{}ms", zc_json::number::to_js_string(js_round(duration_ms)));
    }
    if duration_ms < 10_000.0 {
        return format!("{}s", zc_json::number::to_fixed(duration_ms / 1_000.0, 1));
    }
    format!(
        "{}s",
        zc_json::number::to_js_string(js_round(duration_ms / 1_000.0))
    )
}

/// `value` cut to `max_length` UTF-16 units, with `...` when cut and there is room for it.
pub fn truncate_plain(value: &str, max_length: usize) -> String {
    if zc_json::utf16::len(value) <= max_length {
        return value.to_string();
    }
    if max_length <= 3 {
        return zc_json::utf16::slice(value, 0, max_length as i64);
    }
    format!(
        "{}...",
        zc_json::utf16::slice(value, 0, (max_length - 3) as i64)
    )
}

/// Whether any of `values` contains the trimmed, lower-cased `query` (an empty query matches).
pub fn matches_text(query: &str, values: &[Option<&str>]) -> bool {
    let normalized = query.trim().to_lowercase();
    if normalized.is_empty() {
        return true;
    }
    values
        .iter()
        .flatten()
        .any(|value| value.to_lowercase().contains(&normalized))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fields_and_formats_are_the_originals() {
        let record = json!({"a": "", "b": "x", "n": 1.5, "t": true});
        let record = as_record(&record);
        assert_eq!(string_field(record, "a"), None);
        assert_eq!(string_field(record, "b"), Some("x"));
        assert_eq!(number_field(record, "n"), Some(1.5));
        assert_eq!(boolean_field(record, "t"), Some(true));
        assert!(as_record(&json!([1])).is_empty());
        assert_eq!(format_number(1234567.0), "1,234,567");
        assert_eq!(format_number(30.0), "30");
        assert_eq!(format_number(1234.5678), "1,234.568");
        assert_eq!(format_duration(None), "-");
        assert_eq!(format_duration(Some(850.4)), "850ms");
        assert_eq!(format_duration(Some(1500.0)), "1.5s");
        assert_eq!(format_duration(Some(12_500.0)), "13s");
        assert_eq!(format_duration(Some(1250.0)), "1.3s");
        assert_eq!(format_duration(Some(1150.0)), "1.1s");
        assert_eq!(truncate_plain("abcdef", 5), "ab...");
        assert_eq!(truncate_plain("abcdef", 2), "ab");
        assert!(matches_text(" ", &[None]));
        assert!(matches_text("Bc", &[None, Some("abcd")]));
    }
}
