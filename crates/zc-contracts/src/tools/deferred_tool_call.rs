//! Port of `apps/zcode-cli/packages/contracts/src/tools/deferred-tool-call.ts`: the wrapper tool
//! through which the model calls a deferred tool.
//!
//! Differences from the TypeScript: the JSON Schema constant is a function; it is
//! zod-to-json-schema with the library defaults (`zc_schema::json_schema::to_json_schema`), as
//! the TypeScript calls it directly instead of `toToolJsonSchema`. `ModelCallWrapper` (the
//! literal `"DeferredToolCall"`) is a one-variant enum.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::json_schema::{JsonSchemaOptions, to_json_schema};
use zc_schema::{Schema, literal, object, record, string, unknown};

use crate::model::index::JsonSchema;

/// The name of the wrapper tool.
pub const DEFERRED_TOOL_CALL_NAME: &str = "DeferredToolCall";

/// The input of the wrapper: the target tool's name and its arguments.
pub fn deferred_tool_call_input_schema() -> Schema {
    object([
        ("name", string().min(1)),
        ("input", record(string(), unknown())),
    ])
    .strict()
}

/// The type inferred from [`deferred_tool_call_input_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeferredToolCallInput {
    /// The target tool.
    pub name: String,
    /// The target tool's arguments.
    pub input: Map<String, Value>,
}

/// `DeferredToolCallInputJsonSchema`.
pub fn deferred_tool_call_input_json_schema() -> JsonSchema {
    match to_json_schema(
        &deferred_tool_call_input_schema(),
        &JsonSchemaOptions::default(),
    ) {
        Value::Object(map) => map,
        _ => JsonSchema::new(),
    }
}

// The original target name and arguments are kept by the call itself; only the wrapper mark
// needed to restore the model protocol is recorded.

/// `ModelCallWrapperSchema`: the literal [`DEFERRED_TOOL_CALL_NAME`].
pub fn model_call_wrapper_schema() -> Schema {
    literal(DEFERRED_TOOL_CALL_NAME)
}

/// The type inferred from [`model_call_wrapper_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelCallWrapper {
    /// `"DeferredToolCall"`
    #[serde(rename = "DeferredToolCall")]
    DeferredToolCall,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_matches_the_library_defaults() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`lib_deferred_tool_call_input`).
        assert_eq!(
            serde_json::to_string(&deferred_tool_call_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"name":{"type":"string","minLength":1},"input":{"type":"object","additionalProperties":{}}},"required":["name","input"],"additionalProperties":false,"$schema":"http://json-schema.org/draft-07/schema#"}"##
        );
    }
}
