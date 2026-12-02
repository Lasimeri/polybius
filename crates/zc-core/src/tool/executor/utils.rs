//! Port of `apps/zcode-cli/packages/core/src/tool/executor/utils.ts` (26 lines): the small value
//! helpers of the executor.
//!
//! Differences: the input is JSON (`&Value`), so `undefined`, functions and BigInt cannot reach
//! these functions; `previewHookValue`'s `catch` (a circular value or a BigInt makes
//! `JSON.stringify` throw) therefore has no Rust counterpart. Lengths and the 4,000-unit cut are
//! JavaScript UTF-16 units (`zc_json::utf16`).

use serde_json::{Map, Value, json};

/// `isRecord`: a plain object (not `null`, not an array).
pub fn is_record(value: &Value) -> bool {
    value.is_object()
}

/// `summarizeInput`: the shape of a tool input without its content (type, length, the first 20
/// keys in JavaScript key order).
pub fn summarize_input(input: &Value) -> Map<String, Value> {
    let summary = match input {
        Value::Null => json!({ "type": "null" }),
        Value::Array(items) => json!({ "type": "array", "length": items.len() }),
        Value::Object(map) => {
            let keys: Vec<Value> = zc_json::stringify::js_entries(map)
                .into_iter()
                .take(20)
                .map(|(key, _)| Value::String(key.clone()))
                .collect();
            json!({ "type": "object", "keys": keys })
        }
        Value::String(text) => json!({ "type": "string", "length": zc_json::utf16::len(text) }),
        Value::Number(_) => json!({ "type": "number" }),
        Value::Bool(_) => json!({ "type": "boolean" }),
    };
    match summary {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// `previewHookValue`: a string as it is, anything else as its JSON, cut after 4,000 UTF-16
/// units with `...[truncated]`.
pub fn preview_hook_value(value: &Value) -> String {
    let serialized = match value {
        Value::String(text) => text.clone(),
        other => zc_json::stringify::to_string(other),
    };
    if serialized.is_empty() {
        return String::new();
    }
    if zc_json::utf16::len(&serialized) <= 4000 {
        serialized
    } else {
        format!(
            "{}...[truncated]",
            zc_json::utf16::slice(&serialized, 0, 4000)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every expected value below was printed by the original (lanes/t7/batch1_probe.ts).

    #[test]
    fn summaries_name_the_shape_only() {
        let cases = [
            (json!(null), json!({"type": "null"})),
            (json!([1, 2, 3]), json!({"type": "array", "length": 3})),
            (
                json!({"b": 1, "2": 0, "a": 2}),
                json!({"type": "object", "keys": ["2", "b", "a"]}),
            ),
            (
                json!("h\u{e9}llo\u{1F600}"),
                json!({"type": "string", "length": 7}),
            ),
            (json!(5), json!({"type": "number"})),
            (json!(true), json!({"type": "boolean"})),
        ];
        for (input, expected) in cases {
            let summary = Value::Object(summarize_input(&input));
            assert_eq!(
                zc_json::stringify::to_string(&summary),
                zc_json::stringify::to_string(&expected)
            );
        }
        let mut many = Map::new();
        for index in 0..25 {
            many.insert(format!("k{index}"), json!(index));
        }
        let keys: Vec<String> = (0..20).map(|index| format!("k{index}")).collect();
        assert_eq!(
            Value::Object(summarize_input(&Value::Object(many))),
            json!({"type": "object", "keys": keys})
        );
        assert!(is_record(&json!({})));
        assert!(!is_record(&json!([])));
        assert!(!is_record(&json!(null)));
    }

    #[test]
    fn previews_cut_after_four_thousand_units() {
        assert_eq!(preview_hook_value(&json!("x")), "x");
        assert_eq!(
            preview_hook_value(&json!({"a": "\u{e9}", "n": 1.5})),
            "{\"a\":\"\u{e9}\",\"n\":1.5}"
        );
        assert_eq!(preview_hook_value(&json!("")), "");
        assert_eq!(preview_hook_value(&json!(5)), "5");
        let long = preview_hook_value(&json!("y".repeat(4001)));
        assert_eq!(zc_json::utf16::len(&long), 4014);
        assert!(long.ends_with("yyyyy...[truncated]"));
    }
}
