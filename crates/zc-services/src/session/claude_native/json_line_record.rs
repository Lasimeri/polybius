//! Port of `packages/services/src/session/claude-native/jsonLineRecord.ts` (14 lines).
//!
//! No type of its own: [`JsonLineRecord`] is an alias of the JSON map and has that map's `Debug`. A
//! record holds the text of a conversation, so no file that reads one formats it.
//!
//! Proven by the 21 `line-value` rows of lanes/t26/group_b_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use serde_json::{Map, Value};

/// One line of a session's history file.
pub type JsonLineRecord = Map<String, Value>;

/// Whether `value` is an object: neither null nor a list.
pub fn is_object_record(value: &Value) -> bool {
    value.is_object()
}

/// The text of `value`, trimmed by JavaScript's rule; nothing when `value` is absent, is no text or
/// is blank.
pub fn read_trimmed_string(value: Option<&Value>) -> Option<String> {
    let text = value?
        .as_str()?
        .trim_matches(zc_json::number::is_js_whitespace);
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/group_b_probe.out");

    #[test]
    fn a_value_is_read_as_the_original_reads_it() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "line-value" {
                continue;
            }
            count += 1;
            let value = &row["value"];
            assert_eq!(
                is_object_record(value),
                row["isObject"] == true,
                "object, row {count}"
            );
            assert!(
                read_trimmed_string(Some(value)).as_deref() == row["text"].as_str(),
                "text, row {count}"
            );
        }
        assert_eq!(count, 21);
        assert!(read_trimmed_string(None).is_none(), "an absent value");
    }
}
