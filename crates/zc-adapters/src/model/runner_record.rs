//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-record.ts` (24 lines): small
//! accessors over loosely typed JSON records.

use serde_json::{Map, Value};

/// The value as an object, or an empty object (`asRecord`). Arrays are objects in JavaScript;
/// they have no string keys here, so an array becomes the empty object as well.
pub fn as_record(value: &Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    }
}

/// Whether the value is a non-null object (`isRecord`; arrays count, as `typeof [] === "object"`).
pub fn is_record(value: &Value) -> bool {
    matches!(value, Value::Object(_) | Value::Array(_))
}

/// A non-empty string property (`stringProperty`).
pub fn string_property(record: &Map<String, Value>, key: &str) -> Option<String> {
    match record.get(key) {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

/// A finite number property (`numberProperty`).
pub fn number_property(record: Option<&Map<String, Value>>, key: &str) -> Option<f64> {
    record?.get(key)?.as_f64().filter(|n| n.is_finite())
}

/// The value when it is a string (`stringMetadata`).
pub fn string_metadata(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn accessors_follow_the_typeof_checks() {
        let record = as_record(&json!({"a": "", "b": "x", "n": 1.5}));
        assert_eq!(string_property(&record, "a"), None);
        assert_eq!(string_property(&record, "b"), Some("x".into()));
        assert_eq!(number_property(Some(&record), "n"), Some(1.5));
        assert_eq!(number_property(None, "n"), None);
        assert!(is_record(&json!([])));
        assert!(!is_record(&Value::Null));
        assert_eq!(as_record(&json!("s")), Map::new());
    }
}
