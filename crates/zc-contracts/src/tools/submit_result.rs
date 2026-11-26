//! Port of `apps/zcode-cli/packages/contracts/src/tools/submit-result.ts`: the terminal
//! structured-result submission of a workflow actor.
//!
//! A workflow actor (a child AgentRuntime) submits the structured result of this ask with it.
//! The declared input is generic arbitrary JSON (one `result` property); the concrete schema of
//! each ask is not part of the tool declaration but travels in the epilogue of the ask
//! instruction message, which keeps the frozen-per-actor tool cache invariant.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; `status:
//! "accepted"` is a one-variant enum.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{Schema, literal, object, unknown};

use super::json_schema::{TOOL_JSON_SCHEMA_VERSION, to_tool_json_schema};
use crate::model::index::JsonSchema;

/// The tool name.
pub const SUBMIT_RESULT_TOOL_NAME: &str = "submit_result";

/// The generic input of submit_result.
pub fn submit_result_input_schema() -> Schema {
    object([
        // Deliberately generic: the shape of result is not constrained. The concrete per-ask
        // schema is in the ask instruction epilogue and the engine checks it on the
        // WorkflowSubmitPort side; so the tool declaration can stay frozen across asks and hit the
        // prompt cache.
        (
            "result",
            unknown().describe(
                "The structured result for this ask, matching the JSON schema given in the ask instructions.",
            ),
        ),
    ])
    .strict()
}

/// The type inferred from [`submit_result_input_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubmitResultInput {
    /// The structured result (`undefined` when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
}

/// `SubmitResultInputJsonSchema`.
pub fn submit_result_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&submit_result_input_schema())
}

/// The typed tool declaration of a mono subagent: the sub-schema of `result` is the actor's only
/// ask result schema. Runtime validation still uses the generic [`submit_result_input_schema`]:
/// the engine checks the per-ask shape on the WorkflowSubmitPort side, and the declaration only
/// lets the provider see (and natively constrain, where supported) it. The outer object has the
/// shape of the generic declaration: one required `result`, no extra keys.
pub fn typed_submit_result_input_schema(result_schema: &Map<String, Value>) -> Map<String, Value> {
    let mut result = Map::new();
    result.insert(
        "description".to_string(),
        Value::String("The structured result for this ask.".to_string()),
    );
    for (key, value) in result_schema {
        result.insert(key.clone(), value.clone());
    }
    let mut properties = Map::new();
    properties.insert("result".to_string(), Value::Object(result));
    let mut schema = Map::new();
    schema.insert("type".to_string(), Value::String("object".to_string()));
    schema.insert("properties".to_string(), Value::Object(properties));
    schema.insert(
        "required".to_string(),
        Value::Array(vec![Value::String("result".to_string())]),
    );
    schema.insert("additionalProperties".to_string(), Value::Bool(false));
    schema.insert(
        "$schema".to_string(),
        Value::String(TOOL_JSON_SCHEMA_VERSION.to_string()),
    );
    schema
}

/// The literal `"accepted"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SubmitResultStatus {
    /// `"accepted"`
    #[default]
    #[serde(rename = "accepted")]
    Accepted,
}

/// The output of submit_result.
pub fn submit_result_output_schema() -> Schema {
    object([("status", literal("accepted"))]).strict()
}

/// The type inferred from [`submit_result_output_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmitResultOutput {
    /// Always `"accepted"`.
    pub status: SubmitResultStatus,
}

/// `SubmitResultOutputJsonSchema`.
pub fn submit_result_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&submit_result_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_submit_result_input`).
        assert_eq!(
            serde_json::to_string(&submit_result_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"result":{"description":"The structured result for this ask, matching the JSON schema given in the ask instructions."}},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    #[test]
    fn typed_declaration_spreads_the_result_schema_after_the_description() {
        let result_schema = json!({"type": "string", "description": "override"});
        let typed = typed_submit_result_input_schema(result_schema.as_object().expect("an object"));
        assert_eq!(
            serde_json::to_string(&typed).expect("schema encodes"),
            r##"{"type":"object","properties":{"result":{"description":"override","type":"string"}},"required":["result"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
