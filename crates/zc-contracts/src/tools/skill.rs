//! Port of `apps/zcode-cli/packages/contracts/src/tools/skill.ts`: the Skill tool, which loads
//! reusable local instructions on demand.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; `SkillOutput`
//! (`string | SkillStructuredOutput`) is an untagged enum; `startedAt: Date` is epoch
//! milliseconds; the tool call and result interfaces are plain structs (`name` is always
//! `"Skill"`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{Schema, boolean, object, string, union};

use super::json_schema::to_tool_json_schema;
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::JsonSchema;

fn skill_current_input_schema() -> Schema {
    object([
        (
            "skill",
            string().describe(
                "The name of a skill from the available-skills list. Do not guess names.",
            ),
        ),
        (
            "args",
            string()
                .optional()
                .describe("Optional arguments for the skill"),
        ),
    ])
}

fn legacy_skill_input_schema() -> Schema {
    object([("name", string().min(1)), ("args", string().optional())])
}

/// The runtime input: the current shape, or the legacy `{ name, args }`, both normalized to
/// `{ args, skill }`.
pub fn skill_input_schema() -> Schema {
    union(vec![
        skill_current_input_schema(),
        legacy_skill_input_schema(),
    ])
    .transform(|input| {
        let mut output = Map::new();
        if let Some(args) = input.get("args") {
            output.insert("args".to_string(), args.clone());
        }
        let skill = input
            .get("skill")
            .or_else(|| input.get("name"))
            .cloned()
            .unwrap_or(Value::Null);
        output.insert("skill".to_string(), skill);
        Value::Object(output)
    })
}

/// The type inferred from the current input shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillInput {
    /// The skill name.
    pub skill: String,
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
}

/// The type the runtime schema produces (`{ args, skill }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillRuntimeInput {
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    /// The skill name.
    pub skill: String,
}

/// `SkillInputJsonSchema` (of the current input shape).
pub fn skill_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&skill_current_input_schema())
}

/// The structured result of loading a skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillStructuredOutput {
    /// The skill name.
    pub name: String,
    /// The instructions.
    pub content: String,
    /// The skill's directory.
    pub base_directory: String,
    /// Whether the content was truncated.
    pub truncated: bool,
}

/// The result of the Skill tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SkillOutput {
    /// Plain text.
    Text(String),
    /// The structured result.
    Structured(SkillStructuredOutput),
}

/// The structured result schema.
pub fn skill_structured_output_schema() -> Schema {
    object([
        ("name", string()),
        ("content", string()),
        ("baseDirectory", string()),
        ("truncated", boolean()),
    ])
    .strict()
}

/// The result schema.
pub fn skill_output_schema() -> Schema {
    union(vec![string(), skill_structured_output_schema()])
}

/// `SkillOutputJsonSchema`.
pub fn skill_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&skill_output_schema())
}

/// A Skill call (`SkillToolCall`; `name` is always `"Skill"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillToolCall {
    /// The tool call.
    pub id: ToolCallId,
    /// The input.
    pub input: SkillInput,
    /// The trace.
    pub trace_id: TraceId,
    /// When it started (epoch ms).
    pub started_at: i64,
}

/// A Skill result (`SkillToolResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillToolResult {
    /// The tool call.
    pub tool_call_id: ToolCallId,
    /// The result.
    pub output: SkillOutput,
    /// The trace.
    pub trace_id: TraceId,
    /// How long it took.
    pub duration_ms: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_skill_input`).
        assert_eq!(
            serde_json::to_string(&skill_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"skill":{"type":"string","description":"The name of a skill from the available-skills list. Do not guess names."},"args":{"type":"string","description":"Optional arguments for the skill"}},"required":["skill"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    #[test]
    fn legacy_input_is_normalized() {
        let schema = skill_input_schema();
        assert_eq!(
            zc_schema::zod3::parse(&schema, &json!({"name": "commit", "args": "-m x"}))
                .expect("legacy parses"),
            json!({"args": "-m x", "skill": "commit"})
        );
        assert_eq!(
            zc_schema::zod3::parse(&schema, &json!({"skill": "review"})).expect("current parses"),
            json!({"skill": "review"})
        );
    }
}
