//! Port of `packages/model-option-map/src/merge-patch.ts`: applies the JSON merge patches of
//! several options to a request body in order (RFC 7396), refusing patches that write
//! overlapping JSON paths.
//!
//! This file has its own merge on purpose (it is the reference's, not a call to
//! `zc_json::merge`, which is modelled on it; a test checks that the two agree): the conflict
//! check walks the patches with `Object.entries` order, and the results must come out with
//! JavaScript key order, see `types::js_entries`. Rust takes the body and the patches by
//! reference, so "does not mutate its arguments" is guaranteed by the types.

use serde_json::Value;

use crate::types::{JsonObject, JsonValue, ModelOptionMapError, js_entries, js_ordered};

/// A merge patch tagged with the option that produced it (`NamedJsonMergePatch`).
#[derive(Debug, Clone, PartialEq)]
pub struct NamedJsonMergePatch {
    /// The option name, used in conflict messages (`reasoningLevel`, `maxOutputTokens`).
    pub option: String,
    /// The patch: an object whose `null` members delete keys.
    pub patch: JsonObject,
}

struct OwnedPath {
    option: String,
    path: Vec<String>,
}

/// Applies `patches` to a copy of `body`, in order. The write paths of different patches may
/// not overlap (a path that is a prefix of another counts as overlapping, including a patch
/// that deletes or replaces an object another patch writes into).
pub fn apply_ordered_json_merge_patches(
    body: &JsonObject,
    patches: &[NamedJsonMergePatch],
) -> Result<JsonObject, ModelOptionMapError> {
    let mut owned_paths: Vec<OwnedPath> = Vec::new();
    let mut result = clone_object(body);
    for named_patch in patches {
        let paths = collect_written_paths(&named_patch.patch, &[]);
        for path in paths {
            if let Some(conflict) = owned_paths
                .iter()
                .find(|owned| paths_overlap(&owned.path, &path))
            {
                return Err(ModelOptionMapError::new(format!(
                    "Model option maps write conflicting JSON path {}: {} and {}",
                    format_path(&path),
                    conflict.option,
                    named_patch.option
                )));
            }
            owned_paths.push(OwnedPath {
                option: named_patch.option.clone(),
                path,
            });
        }
        result = merge_object(&result, &named_patch.patch);
    }
    Ok(result)
}

/// The paths a patch writes: every leaf, where a leaf is a non-object value (`null` included)
/// or an empty object.
fn collect_written_paths(patch: &JsonObject, prefix: &[String]) -> Vec<Vec<String>> {
    let mut paths: Vec<Vec<String>> = Vec::new();
    for (key, value) in js_entries(patch) {
        let mut path = prefix.to_vec();
        path.push(key.clone());
        match value {
            Value::Object(inner) if !inner.is_empty() => {
                paths.extend(collect_written_paths(inner, &path));
            }
            _ => paths.push(path),
        }
    }
    paths
}

fn paths_overlap(left: &[String], right: &[String]) -> bool {
    left.iter().zip(right).all(|(a, b)| a == b)
}

fn format_path(path: &[String]) -> String {
    if path.is_empty() {
        "$".to_owned()
    } else {
        format!("$.{}", path.join("."))
    }
}

fn merge_object(target: &JsonObject, patch: &JsonObject) -> JsonObject {
    let mut result = clone_object(target);
    for (key, patch_value) in js_entries(patch) {
        match patch_value {
            Value::Null => {
                result.shift_remove(key);
            }
            Value::Object(patch_object) => {
                let merged = match result.get(key) {
                    Some(Value::Object(target_object)) => merge_object(target_object, patch_object),
                    _ => merge_object(&JsonObject::new(), patch_object),
                };
                result.insert(key.clone(), Value::Object(merged));
            }
            other => {
                result.insert(key.clone(), clone_json(other));
            }
        }
    }
    js_ordered(result)
}

fn clone_json(value: &JsonValue) -> JsonValue {
    match value {
        Value::Array(elements) => Value::Array(elements.iter().map(clone_json).collect()),
        Value::Object(entries) => Value::Object(clone_object(entries)),
        other => other.clone(),
    }
}

fn clone_object(object: &JsonObject) -> JsonObject {
    let mut result = JsonObject::new();
    for (key, entry) in js_entries(object) {
        result.insert(key.clone(), clone_json(entry));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Value) -> JsonObject {
        match value {
            Value::Object(map) => map,
            other => panic!("object expected, got {other}"),
        }
    }

    fn named(option: &str, patch: Value) -> NamedJsonMergePatch {
        NamedJsonMergePatch {
            option: option.to_owned(),
            patch: object(patch),
        }
    }

    fn apply(body: Value, patches: &[NamedJsonMergePatch]) -> Result<String, String> {
        apply_ordered_json_merge_patches(&object(body), patches)
            .map(|result| serde_json::to_string(&result).unwrap_or_default())
            .map_err(|error| error.message)
    }

    #[test]
    fn implements_rfc_7396_add_replace_recursive_merge_array_replace_and_null_delete() {
        let result = apply_ordered_json_merge_patches(
            &object(json!({"keep": true, "nested": {"remove": 1, "replace": 2}, "array": [1, 2]})),
            &[named(
                "reasoningLevel",
                json!({"added": "yes", "array": [3], "nested": {"remove": null, "replace": 3}}),
            )],
        );
        assert_eq!(
            result.map(Value::Object).ok(),
            Some(json!({"added": "yes", "array": [3], "keep": true, "nested": {"replace": 3}}))
        );
    }

    #[test]
    fn allows_sibling_leaf_writes_from_ordered_options() {
        let result = apply_ordered_json_merge_patches(
            &JsonObject::new(),
            &[
                named("reasoningLevel", json!({"reasoning": {"effort": "high"}})),
                named(
                    "maxOutputTokens",
                    json!({"reasoning": {"max_tokens": 32000}}),
                ),
            ],
        );
        assert_eq!(
            result.map(Value::Object).ok(),
            Some(json!({"reasoning": {"effort": "high", "max_tokens": 32000}}))
        );
    }

    #[test]
    fn rejects_overlapping_option_write_paths() {
        let cases = [
            vec![
                named("reasoningLevel", json!({"value": 1})),
                named("maxOutputTokens", json!({"value": 2})),
            ],
            vec![
                named("reasoningLevel", json!({"reasoning": null})),
                named("maxOutputTokens", json!({"reasoning": {"max_tokens": 2}})),
            ],
            vec![
                named("reasoningLevel", json!({"reasoning": {"effort": "high"}})),
                named("maxOutputTokens", json!({"reasoning": []})),
            ],
        ];
        for patches in cases {
            let error = apply_ordered_json_merge_patches(&JsonObject::new(), &patches);
            let error = error
                .err()
                .unwrap_or_else(|| ModelOptionMapError::new("no error"));
            assert!(
                error.message.contains("conflicting JSON path"),
                "{}",
                error.message
            );
        }
        assert_eq!(
            apply(
                json!({}),
                &[
                    named("reasoningLevel", json!({"reasoning": null})),
                    named("maxOutputTokens", json!({"reasoning": {"max_tokens": 2}}))
                ]
            ),
            Err("Model option maps write conflicting JSON path $.reasoning.max_tokens: reasoningLevel and maxOutputTokens".to_string())
        );
    }

    #[test]
    fn does_not_mutate_the_source_body_or_patches() {
        let body = object(json!({"nested": {"before": true}}));
        let patch = named("reasoningLevel", json!({"nested": {"after": true}}));
        let result = apply_ordered_json_merge_patches(&body, std::slice::from_ref(&patch));

        assert_eq!(
            result.map(Value::Object).ok(),
            Some(json!({"nested": {"after": true, "before": true}}))
        );
        assert_eq!(Value::Object(body), json!({"nested": {"before": true}}));
        assert_eq!(
            Value::Object(patch.patch),
            json!({"nested": {"after": true}})
        );
    }

    #[test]
    fn empty_objects_are_leaves_and_replace_non_objects() {
        assert_eq!(
            apply(json!({"a": 1}), &[named("x", json!({"a": {}}))]),
            Ok("{\"a\":{}}".to_string())
        );
        assert_eq!(
            apply(json!({"a": 1}), &[named("x", json!({"a": {"b": 2}}))]),
            Ok("{\"a\":{\"b\":2}}".to_string())
        );
        assert_eq!(
            apply(json!({"a": [1]}), &[named("x", json!({"a": {"b": 2}}))]),
            Ok("{\"a\":{\"b\":2}}".to_string())
        );
        assert_eq!(
            apply(json!({"a": {"b": 1}}), &[named("x", json!({"a": {}}))]),
            Ok("{\"a\":{\"b\":1}}".to_string())
        );
        let conflict = apply(
            json!({}),
            &[
                named("x", json!({"a": {}})),
                named("y", json!({"a": {"b": 1}})),
            ],
        );
        assert_eq!(
            conflict,
            Err("Model option maps write conflicting JSON path $.a.b: x and y".to_string())
        );
    }

    #[test]
    fn nulls_inside_new_objects_and_arrays_follow_rfc_7396() {
        assert_eq!(
            apply(json!({}), &[named("x", json!({"a": {"b": null, "c": 1}}))]),
            Ok("{\"a\":{\"c\":1}}".to_string())
        );
        assert_eq!(
            apply(json!({}), &[named("x", json!({"a": [null, {"b": null}]}))]),
            Ok("{\"a\":[null,{\"b\":null}]}".to_string())
        );
        assert_eq!(
            apply(json!({"a": 1}), &[named("x", json!({"missing": null}))]),
            Ok("{\"a\":1}".to_string())
        );
        assert_eq!(apply(json!({"a": 1}), &[]), Ok("{\"a\":1}".to_string()));
    }

    #[test]
    fn keys_keep_javascript_order_through_merges() {
        let body = json!({"z": 1, "b": 2, "10": 3, "2": 4});
        assert_eq!(
            apply(
                body,
                &[named("reasoningLevel", json!({"7": 1, "y": 2, "1": 3}))]
            ),
            Ok("{\"1\":3,\"2\":4,\"7\":1,\"10\":3,\"z\":1,\"b\":2,\"y\":2}".to_string())
        );
        assert_eq!(
            apply(
                json!({"a": 1, "b": 2, "c": 3}),
                &[
                    named("reasoningLevel", json!({"a": null, "d": 4})),
                    named("maxOutputTokens", json!({"b": 5}))
                ]
            ),
            Ok("{\"b\":5,\"c\":3,\"d\":4}".to_string())
        );
        assert_eq!(
            apply(
                json!({}),
                &[named("reasoningLevel", json!({"x": 1, "5": 2})), named("maxOutputTokens", json!({"x": 1, "5": 2}))]
            ),
            Err("Model option maps write conflicting JSON path $.5: reasoningLevel and maxOutputTokens".to_string())
        );
    }

    #[test]
    fn agrees_with_the_shared_merge_patch_of_zc_json() {
        // zc_json::merge::merge_patch is modelled on this file's `merge_object`; for keys that are
        // not integer-like (which only this file orders the JavaScript way) both give the same
        // object, key order included.
        let cases = [
            (json!({}), json!({"a": 1})),
            (json!({"a": 1, "b": 2}), json!({"a": null})),
            (
                json!({"a": {"b": 1, "c": 2}}),
                json!({"a": {"b": null, "d": 3}}),
            ),
            (json!({"a": [1, 2]}), json!({"a": [3]})),
            (json!({"a": 1}), json!({"a": {"b": null, "c": 1}})),
            (json!({"a": {"b": 1}}), json!({"a": {}})),
            (json!({"a": [1]}), json!({"a": {"b": 2}})),
            (json!({"z": 1, "y": 2}), json!({"y": 3, "x": 4, "z": null})),
            (
                json!({"a": {"b": {"c": 1}}}),
                json!({"a": {"b": {"d": [null, {"e": null}]}}}),
            ),
            (json!({}), json!({"a": null, "b": {"c": null}})),
        ];
        for (body, patch) in cases {
            let ours = apply(body.clone(), &[named("x", patch.clone())]);
            let mut shared = body;
            zc_json::merge::merge_patch(&mut shared, &patch);
            assert_eq!(
                ours,
                Ok(serde_json::to_string(&shared).unwrap_or_default()),
                "patch {patch}"
            );
        }
    }

    #[test]
    fn paths_format_and_overlap_like_the_reference() {
        let path = |parts: &[&str]| parts.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
        assert_eq!(format_path(&[]), "$");
        assert_eq!(format_path(&path(&["a", "b"])), "$.a.b");
        assert!(paths_overlap(&path(&["a"]), &path(&["a", "b"])));
        assert!(paths_overlap(&path(&["a", "b"]), &path(&["a"])));
        assert!(!paths_overlap(&path(&["a", "b"]), &path(&["a", "c"])));
        assert!(!paths_overlap(&path(&["a"]), &path(&["b"])));
    }
}
