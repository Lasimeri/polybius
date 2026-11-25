//! Re-exports of the `serde_json` value types (built with key order preserved) and two small
//! accessors that follow JavaScript naming: path lookup and `typeof`-style type names.
//!
//! No TypeScript file is ported here; this module replaces the plain-object handling that the
//! TypeScript code does with property access and `typeof`.

pub use serde_json::{Map, Value, json};

/// Parses a path segment as a canonical JavaScript array index (`"0"`, `"17"`, no leading zero,
/// no sign, at most 2^32 - 2). Returns `None` for every other string.
fn array_index(segment: &str) -> Option<usize> {
    let bytes = segment.as_bytes();
    if bytes.is_empty() || bytes.len() > 10 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if bytes.len() > 1 && bytes[0] == b'0' {
        return None;
    }
    let index: u64 = segment.parse().ok()?;
    if index >= u64::from(u32::MAX) {
        return None;
    }
    usize::try_from(index).ok()
}

/// Follows `path` through nested objects and arrays, like `a.b[0].c` in JavaScript.
///
/// An object segment is a key; an array segment must be a canonical decimal index. Any other
/// combination (a segment into a string, number, boolean or null, a missing key, an index past
/// the end) yields `None`. The empty path returns `value` itself.
pub fn get_path<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut current = value;
    for segment in path {
        current = match current {
            Value::Object(map) => map.get(*segment)?,
            Value::Array(items) => items.get(array_index(segment)?)?,
            _ => return None,
        };
    }
    Some(current)
}

/// Mutable form of [`get_path`].
pub fn get_path_mut<'a>(value: &'a mut Value, path: &[&str]) -> Option<&'a mut Value> {
    let mut current = value;
    for segment in path {
        current = match current {
            Value::Object(map) => map.get_mut(*segment)?,
            Value::Array(items) => items.get_mut(array_index(segment)?)?,
            _ => return None,
        };
    }
    Some(current)
}

/// The `typeof`-style name of a JSON value: `"null"`, `"boolean"`, `"number"`, `"string"`,
/// `"array"` or `"object"`.
///
/// This differs from JavaScript's `typeof` in the two places where TypeScript code branches on
/// `Array.isArray(v)` and `v === null` before it looks at `typeof`: arrays and null get their
/// own names instead of `"object"`.
pub fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_names_cover_every_variant() {
        assert_eq!(type_name(&json!(null)), "null");
        assert_eq!(type_name(&json!(true)), "boolean");
        assert_eq!(type_name(&json!(1)), "number");
        assert_eq!(type_name(&json!(1.5)), "number");
        assert_eq!(type_name(&json!("s")), "string");
        assert_eq!(type_name(&json!([])), "array");
        assert_eq!(type_name(&json!({})), "object");
    }

    #[test]
    fn get_path_walks_objects_and_arrays() {
        let value = json!({"a": {"b": [10, {"c": "deep"}]}, "x": null});
        assert_eq!(get_path(&value, &[]), Some(&value));
        assert_eq!(get_path(&value, &["a", "b", "0"]), Some(&json!(10)));
        assert_eq!(
            get_path(&value, &["a", "b", "1", "c"]),
            Some(&json!("deep"))
        );
        assert_eq!(get_path(&value, &["x"]), Some(&json!(null)));
        assert_eq!(get_path(&value, &["a", "b", "2"]), None);
        assert_eq!(get_path(&value, &["a", "z"]), None);
        assert_eq!(get_path(&value, &["x", "y"]), None);
        assert_eq!(get_path(&value, &["a", "b", "length"]), None);
    }

    #[test]
    fn array_segments_must_be_canonical_indices() {
        let value = json!({"list": [1, 2, 3]});
        assert_eq!(get_path(&value, &["list", "01"]), None);
        assert_eq!(get_path(&value, &["list", "+1"]), None);
        assert_eq!(get_path(&value, &["list", "-1"]), None);
        assert_eq!(get_path(&value, &["list", ""]), None);
        assert_eq!(get_path(&value, &["list", "1.0"]), None);
        assert_eq!(get_path(&value, &["list", "4294967295"]), None);
        assert_eq!(get_path(&value, &["list", "2"]), Some(&json!(3)));
    }

    #[test]
    fn a_numeric_segment_on_an_object_is_a_key() {
        let value = json!({"0": "zero", "1": {"2": "two"}});
        assert_eq!(get_path(&value, &["0"]), Some(&json!("zero")));
        assert_eq!(get_path(&value, &["1", "2"]), Some(&json!("two")));
    }

    #[test]
    fn get_path_mut_allows_in_place_edits() {
        let mut value = json!({"a": [1, {"b": 2}]});
        if let Some(slot) = get_path_mut(&mut value, &["a", "1", "b"]) {
            *slot = json!("changed");
        }
        assert_eq!(value, json!({"a": [1, {"b": "changed"}]}));
        assert!(get_path_mut(&mut value, &["a", "9"]).is_none());
    }

    #[test]
    fn map_keeps_insertion_order() {
        let value = json!({"zebra": 1, "apple": 2, "mango": 3});
        let keys: Vec<&str> = match &value {
            Value::Object(map) => map.keys().map(String::as_str).collect(),
            _ => Vec::new(),
        };
        assert_eq!(keys, ["zebra", "apple", "mango"]);
    }
}
