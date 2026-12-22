//! Port of `apps/zcode-cli/packages/cli/src/command-center/utils.ts` (23 lines).

use zc_json::date::{parse_date, to_iso_checked};
use zc_json::number::is_js_whitespace;
use zc_json::utf16;

/// The word an enum has on the wire, which the original prints as it is (port only).
pub fn wire_name<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

/// `splitArgs(args)`: the words, the first one in lower case.
pub fn split_args(args: &str) -> Vec<String> {
    args.split(is_js_whitespace)
        .filter(|part| !part.is_empty())
        .enumerate()
        .map(|(index, part)| {
            if index == 0 {
                part.to_lowercase()
            } else {
                part.to_string()
            }
        })
        .collect()
}

/// `shortText(value, maxLength)`: white space collapsed, at most `max_length` UTF-16 units.
pub fn short_text(value: &str, max_length: usize) -> String {
    let normalized = value
        .split(is_js_whitespace)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if utf16::len(&normalized) <= max_length {
        return normalized;
    }
    let kept = max_length.saturating_sub(3) as i64;
    format!("{}...", utf16::slice(&normalized, 0, kept))
}

/// `shortId(id)`.
pub fn short_id(id: &str) -> String {
    if utf16::len(id) <= 18 {
        id.to_string()
    } else {
        format!("{}...", utf16::slice(id, 0, 15))
    }
}

/// The `Date | number | string` parameter of `formatTime`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimeValue<'a> {
    /// Milliseconds since the epoch (a `Date` or a number).
    Ms(i64),
    /// A date text.
    Text(&'a str),
}

/// `formatTime(value)`: `YYYY-MM-DD HH:MM` in UTC; the value itself when it is no date.
pub fn format_time(value: TimeValue<'_>) -> String {
    let ms = match value {
        TimeValue::Ms(ms) => Some(ms),
        TimeValue::Text(text) => parse_date(text),
    };
    match ms.and_then(to_iso_checked) {
        Some(iso) => utf16::slice(&iso.replacen('T', " ", 1), 0, 16),
        None => match value {
            TimeValue::Ms(ms) => ms.to_string(),
            TimeValue::Text(text) => text.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// Every `split-args`, `short-text`, `short-id` and `format-time` row of
    /// lanes/t23/leaves_probe.out.
    #[test]
    fn the_helpers_answer_as_recorded() {
        let mut rows = 0;
        for line in include_str!("../../../../lanes/t23/leaves_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            let input = &row[1];
            let answer = match row[0].as_str() {
                Some("split-args") => json!(split_args(input.as_str().expect("args"))),
                Some("short-text") => json!(short_text(
                    input[0].as_str().expect("a text"),
                    input[1].as_u64().expect("a length") as usize
                )),
                Some("short-id") => json!(short_id(input.as_str().expect("an id"))),
                Some("format-time") => json!(format_time(match input.as_str() {
                    Some(text) => TimeValue::Text(text),
                    None => TimeValue::Ms(input.as_i64().expect("milliseconds")),
                })),
                _ => continue,
            };
            rows += 1;
            assert_eq!(answer, row[2], "row {line}");
        }
        assert_eq!(rows, 15);
    }
}
