//! JSON Merge Patch (RFC 7386) and structural equality for JSON values.
//!
//! No TypeScript file is ported here. `merge_patch` is the algorithm of `mergeObject` in
//! `packages/model-option-map/src/merge-patch.ts`: an object patch merges recursively into an
//! object (a non-object target is replaced by an empty object first), `null` deletes the key,
//! and every other patch value, arrays included, replaces the target value. Keys already in the
//! target keep their position, new keys are appended, deleted keys leave the order of the rest
//! untouched, which is what JavaScript object spread and `delete` do.

use serde_json::{Map, Value};

/// Applies the merge patch `patch` to `target` in place (RFC 7386 `MergePatch`).
///
/// A patch that is not an object replaces `target` outright. An object patch turns a
/// non-object `target` into an empty object, then for each key: `null` removes it, anything
/// else is merged into the existing value (or into nothing, so that nested `null` entries of a
/// patch for a new key are dropped rather than stored).
pub fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(patch_entries) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let Value::Object(target_entries) = target else {
        return;
    };
    for (key, value) in patch_entries {
        if value.is_null() {
            target_entries.shift_remove(key);
        } else {
            let slot = target_entries.entry(key.clone()).or_insert(Value::Null);
            merge_patch(slot, value);
        }
    }
}

/// A copy of `target` with `patch` applied; neither argument is modified.
pub fn merged(target: &Value, patch: &Value) -> Value {
    let mut result = target.clone();
    merge_patch(&mut result, patch);
    result
}

/// Structural equality as JavaScript test libraries define it for JSON data (`toEqual`,
/// lodash `isEqual`): objects are equal when they have the same keys with equal values in any
/// order, arrays when they have equal elements in the same order, numbers when they have the
/// same numeric value (`1` equals `1.0`, and `0` equals `-0`), everything else when identical.
pub fn deep_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Number(a), Value::Number(b)) => {
            if let (Some(x), Some(y)) = (a.as_i64(), b.as_i64()) {
                return x == y;
            }
            if let (Some(x), Some(y)) = (a.as_u64(), b.as_u64()) {
                return x == y;
            }
            a.as_f64() == b.as_f64()
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| deep_equal(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, x)| b.get(key).is_some_and(|y| deep_equal(x, y)))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stringify::to_string;
    use serde_json::json;

    #[test]
    fn rfc_7386_appendix_a_examples() {
        // (original, patch, result): the table of RFC 7386 appendix A.
        let vectors: &[(&str, &str, &str)] = &[
            (r#"{"a":"b"}"#, r#"{"a":"c"}"#, r#"{"a":"c"}"#),
            (r#"{"a":"b"}"#, r#"{"b":"c"}"#, r#"{"a":"b","b":"c"}"#),
            (r#"{"a":"b"}"#, r#"{"a":null}"#, r#"{}"#),
            (r#"{"a":"b","b":"c"}"#, r#"{"a":null}"#, r#"{"b":"c"}"#),
            (r#"{"a":["b"]}"#, r#"{"a":"c"}"#, r#"{"a":"c"}"#),
            (r#"{"a":"c"}"#, r#"{"a":["b"]}"#, r#"{"a":["b"]}"#),
            (
                r#"{"a":{"b":"c"}}"#,
                r#"{"a":{"b":"d","c":null}}"#,
                r#"{"a":{"b":"d"}}"#,
            ),
            (r#"{"a":[{"b":"c"}]}"#, r#"{"a":[1]}"#, r#"{"a":[1]}"#),
            (r#"["a","b"]"#, r#"["c","d"]"#, r#"["c","d"]"#),
            (r#"{"a":"b"}"#, r#"["c"]"#, r#"["c"]"#),
            (r#"{"a":"foo"}"#, r#"null"#, r#"null"#),
            (r#"{"a":"foo"}"#, r#""bar""#, r#""bar""#),
            (r#"{"e":null}"#, r#"{"a":1}"#, r#"{"e":null,"a":1}"#),
            (r#"[1,2]"#, r#"{"a":"b","c":null}"#, r#"{"a":"b"}"#),
            (
                r#"{}"#,
                r#"{"a":{"bb":{"ccc":null}}}"#,
                r#"{"a":{"bb":{}}}"#,
            ),
        ];
        for (original, patch, expected) in vectors {
            let mut target: Value = serde_json::from_str(original).unwrap_or(Value::Null);
            let patch: Value = serde_json::from_str(patch).unwrap_or(Value::Null);
            merge_patch(&mut target, &patch);
            assert_eq!(&to_string(&target), expected, "{original} patched");
        }
    }

    #[test]
    fn model_option_map_case_from_the_typescript_test() {
        let body = json!({"keep": true, "nested": {"remove": 1, "replace": 2}, "array": [1, 2]});
        let patch = json!({"added": "yes", "array": [3], "nested": {"remove": null, "replace": 3}});
        let result = merged(&body, &patch);
        assert_eq!(
            result,
            json!({"added": "yes", "array": [3], "keep": true, "nested": {"replace": 3}})
        );
        // The key order is the target's, with new keys appended.
        assert_eq!(
            to_string(&result),
            r#"{"keep":true,"nested":{"replace":3},"array":[3],"added":"yes"}"#
        );
        // Neither argument was changed.
        assert_eq!(
            body,
            json!({"keep": true, "nested": {"remove": 1, "replace": 2}, "array": [1, 2]})
        );
        assert_eq!(
            patch,
            json!({"added": "yes", "array": [3], "nested": {"remove": null, "replace": 3}})
        );
    }

    #[test]
    fn sibling_leaf_writes_combine() {
        let mut target = json!({});
        merge_patch(&mut target, &json!({"reasoning": {"effort": "high"}}));
        merge_patch(&mut target, &json!({"reasoning": {"max_tokens": 32000}}));
        assert_eq!(
            target,
            json!({"reasoning": {"effort": "high", "max_tokens": 32000}})
        );
    }

    #[test]
    fn deleting_a_key_keeps_the_order_of_the_others() {
        let mut target = json!({"a": 1, "b": 2, "c": 3, "d": 4});
        merge_patch(&mut target, &json!({"b": null}));
        assert_eq!(to_string(&target), r#"{"a":1,"c":3,"d":4}"#);
    }

    #[test]
    fn an_object_patch_over_a_scalar_starts_from_an_empty_object() {
        let mut target = json!({"a": 5});
        merge_patch(&mut target, &json!({"a": {"b": 1}}));
        assert_eq!(target, json!({"a": {"b": 1}}));
        let mut target = json!({"a": [1, 2]});
        merge_patch(&mut target, &json!({"a": {}}));
        assert_eq!(target, json!({"a": {}}));
    }

    #[test]
    fn deep_equal_ignores_key_order_but_not_array_order() {
        assert!(deep_equal(
            &json!({"a": 1, "b": [1, 2]}),
            &json!({"b": [1, 2], "a": 1})
        ));
        assert!(!deep_equal(&json!({"a": [1, 2]}), &json!({"a": [2, 1]})));
        assert!(!deep_equal(&json!({"a": 1}), &json!({"a": 1, "b": null})));
        assert!(!deep_equal(&json!({"a": 1, "b": null}), &json!({"a": 1})));
        assert!(!deep_equal(&json!({"a": null}), &json!({"b": null})));
    }

    #[test]
    fn deep_equal_compares_numbers_by_value() {
        assert!(deep_equal(&json!(1), &json!(1.0)));
        assert!(deep_equal(&json!(0), &json!(-0.0)));
        assert!(deep_equal(&json!(u64::MAX), &json!(u64::MAX)));
        assert!(!deep_equal(&json!(1), &json!(1.5)));
        assert!(!deep_equal(&json!(u64::MAX), &json!(i64::MAX)));
        assert!(!deep_equal(&json!(1), &json!("1")));
    }

    #[test]
    fn deep_equal_distinguishes_types() {
        assert!(!deep_equal(&json!(null), &json!(false)));
        assert!(!deep_equal(&json!([]), &json!({})));
        assert!(!deep_equal(&json!(""), &json!(null)));
        assert!(deep_equal(&json!([]), &json!([])));
        assert!(deep_equal(&json!({}), &json!({})));
        assert!(deep_equal(&json!("x"), &json!("x")));
        assert!(deep_equal(&json!(true), &json!(true)));
        assert!(!deep_equal(&json!(true), &json!(false)));
    }
}
