//! Port of `apps/zcode-cli/packages/adapters/src/model/strict-tool-schema.ts` (136 lines):
//! eligibility and subset folding for Anthropic strict tool schemas.
//!
//! Anthropic `strict: true` uses constrained decoding so that `tool_use.input` satisfies
//! `input_schema` exactly, but accepts only a subset of JSON Schema (API docs, "JSON Schema
//! Limitations"):
//!   supported: object/array/string/integer/number/boolean/null, enum/const/anyOf/allOf, a set
//!   of string formats, `additionalProperties: false` (every object required).
//!   unsupported: numeric constraints (minimum/maximum/multipleOf), string length constraints,
//!   complex array constraints, recursive `$ref`, any `additionalProperties` other than false.
//! This module turns an ordinary schema into its equivalent inside the strict subset: foldable
//! constraints are folded into the description (the model still reads them and the engine-side
//! validator still enforces them); shapes that cannot be folded return `None` (the caller sends
//! the schema unchanged and without strict). The first user is the typed `submit_result` of the
//! dwf mono subagent.

use serde_json::{Map, Value};
use zc_contracts::model::index::JsonSchema;

/// The string formats strict mode knows; any other format is folded into the description.
const STRICT_STRING_FORMATS: [&str; 10] = [
    "date-time",
    "time",
    "date",
    "duration",
    "email",
    "hostname",
    "uri",
    "ipv4",
    "ipv6",
    "uuid",
];

/// `String(value)` of JavaScript over a JSON value.
fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n
            .as_f64()
            .map_or_else(|| n.to_string(), zc_json::number::to_js_string),
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

/// The keywords folded into the description and their wording (`FOLDED_KEYWORDS`).
fn folded_keyword(key: &str, v: &Value) -> Option<String> {
    let s = || js_string(v);
    Some(match key {
        "minimum" => format!("minimum {}", s()),
        "maximum" => format!("maximum {}", s()),
        "exclusiveMinimum" => format!("greater than {}", s()),
        "exclusiveMaximum" => format!("less than {}", s()),
        "multipleOf" => format!("multiple of {}", s()),
        "minLength" => format!("at least {} characters", s()),
        "maxLength" => format!("at most {} characters", s()),
        "pattern" => format!("must match /{}/", s()),
        "minItems" => format!("at least {} items", s()),
        "maxItems" => format!("at most {} items", s()),
        "default" => format!("default {v}"),
        _ => return None,
    })
}

/// Whether the model id is a first-party Anthropic model (a bare `claude-` prefix; gateway ids
/// such as `anthropic/claude-...` do not count) (`isAnthropicFirstPartyModelId`). Only
/// first-party models use strict. Compatible gateways may reject unknown tool fields, so the
/// eligibility check stays separate from the provider capability boundary; when eligibility
/// cannot be confirmed the ordinary schema behaviour applies.
pub fn is_anthropic_first_party_model_id(model_id: Option<&str>) -> bool {
    model_id.is_some_and(|id| id.starts_with("claude-"))
}

/// Turns a schema into its strict-subset equivalent; `None` when the shape is not expressible
/// (`toStrictToolSchema`).
///
/// Not expressible: `$ref`/`$defs` (recursion), `additionalProperties` as a schema
/// (`Record<string, T>`), the empty schema `{}` (`unknown`, no type to constrain), tuples
/// (`prefixItems`). Foldable: the folded keywords and any `format` outside strict. An object
/// gets `additionalProperties: false` by default (the synthesis side emits it anyway).
pub fn to_strict_tool_schema(schema: &JsonSchema) -> Option<JsonSchema> {
    strict_node(schema)
}

fn strict_node(node: &JsonSchema) -> Option<JsonSchema> {
    if node.contains_key("$ref") || node.contains_key("$defs") || node.contains_key("prefixItems") {
        return None;
    }

    let mut notes: Vec<String> = Vec::new();
    let mut out = Map::new();
    for (key, value) in node {
        if let Some(note) = folded_keyword(key, value) {
            notes.push(note);
            continue;
        }
        if key == "format"
            && let Value::String(format) = value
            && !STRICT_STRING_FORMATS.contains(&format.as_str())
        {
            notes.push(format!("format {format}"));
            continue;
        }
        out.insert(key.clone(), value.clone());
    }

    // Recursion: properties / items / anyOf / allOf / additionalProperties.
    if let Some(Value::Object(props)) = out.get("properties") {
        let mut properties = Map::new();
        for (name, child) in props {
            let Value::Object(child) = child else {
                return None;
            };
            properties.insert(name.clone(), Value::Object(strict_node(child)?));
        }
        out.insert("properties".into(), Value::Object(properties));
    }
    if let Some(Value::Object(items)) = out.get("items") {
        let items = strict_node(items)?;
        out.insert("items".into(), Value::Object(items));
    }
    for combinator in ["anyOf", "allOf"] {
        let Some(Value::Array(branches)) = out.get(combinator) else {
            continue;
        };
        let mut strict_branches = Vec::new();
        for branch in branches {
            let Value::Object(branch) = branch else {
                return None;
            };
            strict_branches.push(Value::Object(strict_node(branch)?));
        }
        out.insert(combinator.into(), Value::Array(strict_branches));
    }

    let has_object_type = match out.get("type") {
        Some(Value::Array(types)) => types.iter().any(|t| t == "object"),
        Some(t) => t == "object",
        None => false,
    };
    if has_object_type {
        // Record<string, T>: additionalProperties as a schema is not expressible strictly.
        if matches!(out.get("additionalProperties"), Some(Value::Object(_))) {
            return None;
        }
        if out.get("additionalProperties") != Some(&Value::Bool(false)) {
            out.insert("additionalProperties".into(), Value::Bool(false));
        }
        if !matches!(out.get("properties"), Some(Value::Object(_))) {
            out.insert("properties".into(), Value::Object(Map::new()));
        }
    }
    // The empty schema (unknown): nothing to constrain, strict does not accept it.
    if out.is_empty() && notes.is_empty() {
        return None;
    }

    if !notes.is_empty() {
        let existing = match out.get("description") {
            Some(Value::String(s)) => s.trim().to_string(),
            _ => String::new(),
        };
        let folded = notes.join("; ");
        let description = if existing.is_empty() {
            folded
        } else {
            format!("{existing} ({folded})")
        };
        out.insert("description".into(), Value::String(description));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn schema(value: Value) -> JsonSchema {
        match value {
            Value::Object(map) => map,
            other => panic!("fixture is not an object: {other}"),
        }
    }

    #[test]
    fn folds_constraints_and_closes_objects() {
        let input = schema(json!({
            "type": "object",
            "properties": {
                "n": {"type": "integer", "minimum": 1, "description": "count "},
                "s": {"type": "string", "format": "regex", "maxLength": 5}
            },
            "required": ["n"]
        }));
        let out = to_strict_tool_schema(&input).map(Value::Object);
        assert_eq!(
            out.map(|v| v.to_string()),
            Some(
                r#"{"type":"object","properties":{"n":{"type":"integer","description":"count (minimum 1)"},"s":{"type":"string","description":"format regex; at most 5 characters"}},"required":["n"],"additionalProperties":false}"#
                    .to_string()
            )
        );
    }

    #[test]
    fn rejects_inexpressible_shapes() {
        let cases = [
            json!({}),
            json!({"$ref": "#/x"}),
            json!({"type": "object", "additionalProperties": {"type": "string"}}),
            json!({"type": "array", "prefixItems": []}),
        ];
        for case in cases {
            assert_eq!(to_strict_tool_schema(&schema(case.clone())), None, "{case}");
        }
        assert!(is_anthropic_first_party_model_id(Some("claude-x")));
        assert!(!is_anthropic_first_party_model_id(Some(
            "anthropic/claude-x"
        )));
    }
}
