//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/data.ts`: shape checks on values of
//! unknown type.
//!
//! `unknown` is `serde_json::Value` (PORTING section 4). The TypeScript type guards return
//! `bool`; a caller that needs the narrowed record takes `Value::as_object`, which holds exactly
//! when [`is_plain_record`] holds.

use serde_json::{Map, Value};
use zc_json::stringify::js_entries;

/// `isRuntimeDiffHunk`: `value` has the shape of a
/// [`DiffHunk`](zc_contracts::tools::write::DiffHunk) (four numbers and a list of strings).
pub fn is_runtime_diff_hunk(value: &Value) -> bool {
    if !is_plain_record(value) {
        return false;
    }
    let Some(record) = value.as_object() else {
        return false;
    };
    record.get("oldStart").is_some_and(Value::is_number)
        && record.get("oldLines").is_some_and(Value::is_number)
        && record.get("newStart").is_some_and(Value::is_number)
        && record.get("newLines").is_some_and(Value::is_number)
        && record
            .get("lines")
            .and_then(Value::as_array)
            .is_some_and(|lines| lines.iter().all(Value::is_string))
}

/// `isPlainRecord`: an object that is neither `null` nor an array.
pub fn is_plain_record(value: &Value) -> bool {
    value.is_object()
}

/// `objectKeys`: the first 20 keys of an object (JavaScript key order) or indexes of an array;
/// `None` for every value that is falsy or not an object.
pub fn object_keys(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::Object(record) => Some(
            js_entries(record)
                .into_iter()
                .take(20)
                .map(|(key, _)| key.clone())
                .collect(),
        ),
        Value::Array(items) => Some(
            (0..items.len().min(20))
                .map(|index| index.to_string())
                .collect(),
        ),
        _ => None,
    }
}

/// `stringProperty`: `record[key]` when it is a string.
pub fn string_property<'a>(record: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    record.get(key).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Every expected value below is printed by the original: lanes/t6/batch1_probe.ts.

    #[test]
    fn diff_hunk_shape() {
        let hunk = json!({"oldStart": 1, "oldLines": 2, "newStart": 1, "newLines": 3, "lines": ["a", "b"]});
        assert!(is_runtime_diff_hunk(&hunk));
        let mut bad_line = hunk.clone();
        bad_line["lines"] = json!([1]);
        assert!(!is_runtime_diff_hunk(&bad_line));
        let missing = json!({"oldStart": 1, "oldLines": 2, "newStart": 1, "lines": []});
        assert!(!is_runtime_diff_hunk(&missing));
        assert!(!is_runtime_diff_hunk(&json!([hunk])));
        assert!(!is_runtime_diff_hunk(&Value::Null));
    }

    #[test]
    fn object_keys_follow_javascript() {
        let mixed = json!({"b": 1, "10": 2, "a": 3, "2": 4});
        assert_eq!(object_keys(&mixed).unwrap(), ["2", "10", "b", "a"]);
        assert_eq!(object_keys(&json!([5, 6])).unwrap(), ["0", "1"]);
        assert_eq!(object_keys(&json!("str")), None);
        assert_eq!(object_keys(&json!(0)), None);
        assert_eq!(object_keys(&Value::Null), None);
        let mut many = Map::new();
        for index in 0..25 {
            many.insert(format!("k{index}"), json!(index));
        }
        let keys = object_keys(&Value::Object(many)).unwrap();
        let expected: Vec<String> = (0..20).map(|index| format!("k{index}")).collect();
        assert_eq!(keys, expected);
    }

    #[test]
    fn string_property_reads_strings_only() {
        let record = json!({"a": "x", "b": 1});
        let record = record.as_object().unwrap();
        assert_eq!(string_property(record, "a"), Some("x"));
        assert_eq!(string_property(record, "b"), None);
    }
}
