//! Port of `apps/zcode-cli/packages/contracts/src/tools/json-schema.ts`: zod schema to the
//! provider-neutral JSON Schema of tool contracts.
//!
//! The emitter itself lives in `zc_schema::json_schema` (lane f05 ported `toToolJsonSchema`,
//! `normalizeToolJsonSchema` and the zod-to-json-schema 3.25.2 library it calls, verified against
//! the original for 46 tools). This file keeps the contracts names and delegates, so that there is
//! one emitter: every built-in tool schema goes through `to_tool_json_schema`, and runtime
//! validation and provider-facing function parameters cannot drift.

use serde_json::Value;
use zc_schema::Schema;

use crate::model::index::JsonSchema;

/// The `$schema` stamped on every tool schema (`TOOL_JSON_SCHEMA_VERSION`).
pub const TOOL_JSON_SCHEMA_VERSION: &str = zc_schema::json_schema::TOOL_JSON_SCHEMA_VERSION;

/// Converts a runtime schema into the JSON Schema subset exposed to model providers
/// (`toToolJsonSchema`): zod-to-json-schema with `$refStrategy: "none"`, `effectStrategy:
/// "input"`, `target: "jsonSchema7"`, then `normalize_tool_json_schema`, then `$schema` set to
/// draft 2020-12 as the last key.
pub fn to_tool_json_schema(schema: &Schema) -> JsonSchema {
    match zc_schema::json_schema::to_tool_json_schema(schema) {
        Value::Object(map) => map,
        // The emitter always returns an object; an empty schema is the zod-to-json-schema answer
        // for a schema it cannot describe.
        _ => JsonSchema::new(),
    }
}

/// Normalizes a JSON Schema in place for providers (`normalizeToolJsonSchema`): strips `$schema`,
/// `$id`, `$ref`, `$defs` and `definitions` from every node, turns `anyOf` into `oneOf`, infers a
/// missing `type`, and fills `propertyNames`, `properties` and `items` where providers require
/// them.
pub fn normalize_tool_json_schema(schema: &mut JsonSchema) -> &mut JsonSchema {
    let mut value = Value::Object(std::mem::take(schema));
    zc_schema::json_schema::normalize_tool_json_schema(&mut value);
    if let Value::Object(map) = value {
        *schema = map;
    }
    schema
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_schema::{object, string};

    #[test]
    fn tool_schema_has_draft_2020_12_last() {
        let schema = object([("a", string().min(1))]).strict();
        let json = to_tool_json_schema(&schema);
        assert_eq!(json.keys().next_back().map(String::as_str), Some("$schema"));
        assert_eq!(json["$schema"], json!(TOOL_JSON_SCHEMA_VERSION));
        assert_eq!(json["type"], json!("object"));
    }

    #[test]
    fn normalize_converts_any_of_and_infers_types() {
        let mut schema = json!({
            "$schema": "x",
            "anyOf": [{"enum": ["a", "b"]}, {"const": 3}],
        })
        .as_object()
        .cloned()
        .unwrap();
        normalize_tool_json_schema(&mut schema);
        assert_eq!(
            Value::Object(schema),
            json!({"oneOf": [{"enum": ["a", "b"], "type": "string"}, {"const": 3, "type": "integer"}]})
        );
    }
}
