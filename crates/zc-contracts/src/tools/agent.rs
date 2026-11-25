//! Port of `apps/zcode-cli/packages/contracts/src/tools/agent.ts`: the Agent tool, subagent
//! orchestration with configured subagents and asynchronous launch.
//!
//! Differences from the TypeScript:
//! - The `AgentType` constant object is [`AGENT_TYPE`] (the type `AgentType` stays `string`).
//! - The `*JsonSchema` constants are functions.
//! - `startedAt: Date` is epoch milliseconds, an ISO string in JSON.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, literal, number, object, record, string, union, unknown};

use super::contract::True;
use super::json_schema::to_tool_json_schema;
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::{JsonSchema, ModelUsage};

/// The built-in agent types (the `AgentType` constant object).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentTypes {
    /// `GeneralPurpose: "general-purpose"`
    pub general_purpose: &'static str,
    /// `Explore: "Explore"`
    pub explore: &'static str,
}

/// `AgentType`: the built-in agent types.
pub const AGENT_TYPE: AgentTypes = AgentTypes {
    general_purpose: "general-purpose",
    explore: "Explore",
};

/// Any agent type name (`type AgentType = string`).
pub type AgentType = String;

/// The input of the Agent tool.
pub fn agent_input_schema() -> Schema {
    object([
        ("description", string().describe("A short (3-5 word) description of the task")),
        ("prompt", string().describe("The task for the agent to perform")),
        (
            "subagent_type",
            string()
                .optional()
                .describe("The type of specialized agent to use for this task"),
        ),
        // The subagent model is decided by Settings / the Markdown profile alone; exposing a
        // per-call model to the parent model would make historical tool calls keep producing
        // old overrides that win over the current configuration.
        (
            "run_in_background",
            boolean().optional().describe(
                "Set to true to run this agent in the background. You will be notified when it completes.",
            ),
        ),
    ])
}

/// The type inferred from [`agent_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInput {
    pub description: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_in_background: Option<bool>,
}

/// `AgentInputJsonSchema`.
pub fn agent_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&agent_input_schema())
}

/// The `type: "text"` of [`AgentTextContentBlock`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AgentTextContentBlockType {
    /// `"text"`
    #[default]
    #[serde(rename = "text")]
    Text,
}

/// One text block of a completed agent's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTextContentBlock {
    #[serde(rename = "type")]
    pub type_: AgentTextContentBlockType,
    pub text: String,
}

/// The result of an agent run, discriminated by `status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all_fields = "camelCase")]
pub enum AgentOutput {
    /// `AgentCompletedOutput`.
    #[serde(rename = "completed")]
    Completed {
        agent_id: String,
        agent_type: AgentType,
        description: String,
        prompt: String,
        content: Vec<AgentTextContentBlock>,
        total_tool_use_count: i64,
        total_duration_ms: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total_tokens: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<ModelUsage>,
    },
    /// `AgentBackgroundedOutput`.
    #[serde(rename = "async_launched")]
    AsyncLaunched {
        is_async: True,
        agent_id: String,
        agent_type: AgentType,
        description: String,
        prompt: String,
        child_session_id: String,
        background_task_id: String,
        output_file: String,
        can_read_output_file: bool,
    },
}

pub fn agent_text_content_block_schema() -> Schema {
    object([("type", literal("text")), ("text", string())]).strict()
}

pub fn agent_completed_output_schema() -> Schema {
    object([
        ("status", literal("completed")),
        ("agentId", string()),
        ("agentType", string()),
        ("description", string()),
        ("prompt", string()),
        ("content", array(agent_text_content_block_schema())),
        ("totalToolUseCount", number().int().nonnegative()),
        ("totalDurationMs", number().int().nonnegative()),
        ("totalTokens", number().int().nonnegative().optional()),
        ("usage", record(string(), unknown()).optional()),
    ])
    .strict()
}

pub fn agent_backgrounded_output_schema() -> Schema {
    object([
        ("status", literal("async_launched")),
        ("isAsync", literal(true)),
        ("agentId", string()),
        ("agentType", string()),
        ("description", string()),
        ("prompt", string()),
        ("childSessionId", string()),
        ("backgroundTaskId", string()),
        ("outputFile", string()),
        ("canReadOutputFile", boolean()),
    ])
    .strict()
}

pub fn agent_output_schema() -> Schema {
    union(vec![
        agent_completed_output_schema(),
        agent_backgrounded_output_schema(),
    ])
}

/// `AgentOutputJsonSchema`.
pub fn agent_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&agent_output_schema())
}

/// The `name: "Agent"` of [`AgentToolCall`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AgentToolName {
    /// `"Agent"`
    #[default]
    Agent,
}

/// One call of the Agent tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentToolCall {
    pub id: ToolCallId,
    pub name: AgentToolName,
    pub input: AgentInput,
    pub trace_id: TraceId,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub started_at: i64,
}

/// The result of one call of the Agent tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentToolResult {
    pub tool_call_id: ToolCallId,
    pub output: AgentOutput,
    pub trace_id: TraceId,
    pub duration_ms: i64,
}

/// The error codes of the Agent tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentErrorCode {
    /// `SUBAGENT_UNAVAILABLE: "agent_subagent_unavailable"`
    #[serde(rename = "agent_subagent_unavailable")]
    SubagentUnavailable,
    /// `BACKGROUND_UNAVAILABLE: "agent_background_unavailable"`
    #[serde(rename = "agent_background_unavailable")]
    BackgroundUnavailable,
    /// `UNKNOWN_AGENT_TYPE: "agent_unknown_type"`
    #[serde(rename = "agent_unknown_type")]
    UnknownAgentType,
    /// `CHILD_RUNTIME_FAILED: "agent_child_runtime_failed"`
    #[serde(rename = "agent_child_runtime_failed")]
    ChildRuntimeFailed,
}

impl AgentErrorCode {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            AgentErrorCode::SubagentUnavailable => "agent_subagent_unavailable",
            AgentErrorCode::BackgroundUnavailable => "agent_background_unavailable",
            AgentErrorCode::UnknownAgentType => "agent_unknown_type",
            AgentErrorCode::ChildRuntimeFailed => "agent_child_runtime_failed",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn text(schema: JsonSchema) -> String {
        serde_json::to_string(&Value::Object(schema)).expect("serializes")
    }

    /// The golden text of `tool_agent_input` in crates/zc-schema/tests/zod_golden.rs.
    #[test]
    fn the_input_json_schema_is_the_one_the_original_emits() {
        assert_eq!(
            text(agent_input_json_schema()),
            r##"{"type":"object","properties":{"description":{"type":"string","description":"A short (3-5 word) description of the task"},"prompt":{"type":"string","description":"The task for the agent to perform"},"subagent_type":{"type":"string","description":"The type of specialized agent to use for this task"},"run_in_background":{"type":"boolean","description":"Set to true to run this agent in the background. You will be notified when it completes."}},"required":["description","prompt"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    /// Printed by `./x js lanes/f05/obs-tools.mjs lines` (agent:AgentOutputJsonSchema).
    #[test]
    fn the_output_json_schema_is_the_one_the_original_emits() {
        assert_eq!(
            text(agent_output_json_schema()),
            r##"{"oneOf":[{"type":"object","properties":{"status":{"type":"string","const":"completed"},"agentId":{"type":"string"},"agentType":{"type":"string"},"description":{"type":"string"},"prompt":{"type":"string"},"content":{"type":"array","items":{"type":"object","properties":{"type":{"type":"string","const":"text"},"text":{"type":"string"}},"required":["type","text"],"additionalProperties":false}},"totalToolUseCount":{"type":"integer","minimum":0},"totalDurationMs":{"type":"integer","minimum":0},"totalTokens":{"type":"integer","minimum":0},"usage":{"type":"object","additionalProperties":{},"propertyNames":{"type":"string"}}},"required":["status","agentId","agentType","description","prompt","content","totalToolUseCount","totalDurationMs"],"additionalProperties":false},{"type":"object","properties":{"status":{"type":"string","const":"async_launched"},"isAsync":{"type":"boolean","const":true},"agentId":{"type":"string"},"agentType":{"type":"string"},"description":{"type":"string"},"prompt":{"type":"string"},"childSessionId":{"type":"string"},"backgroundTaskId":{"type":"string"},"outputFile":{"type":"string"},"canReadOutputFile":{"type":"boolean"}},"required":["status","isAsync","agentId","agentType","description","prompt","childSessionId","backgroundTaskId","outputFile","canReadOutputFile"],"additionalProperties":false}],"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    #[test]
    fn outputs_validate_and_round_trip() {
        let launched = json!({
            "status": "async_launched",
            "isAsync": true,
            "agentId": "a",
            "agentType": "Explore",
            "description": "d",
            "prompt": "p",
            "childSessionId": "sess_c",
            "backgroundTaskId": "bg",
            "outputFile": "/o",
            "canReadOutputFile": true
        });
        assert!(zc_schema::zod3::safe_parse(&agent_output_schema(), &launched).success);
        let output: AgentOutput = serde_json::from_value(launched.clone()).expect("reads");
        assert_eq!(serde_json::to_value(&output).expect("writes"), launched);
        let mut wrong = launched;
        wrong["isAsync"] = json!(false);
        assert!(!zc_schema::zod3::safe_parse(&agent_output_schema(), &wrong).success);
        assert_eq!(AGENT_TYPE.general_purpose, "general-purpose");
        assert_eq!(
            AgentErrorCode::UnknownAgentType.as_str(),
            "agent_unknown_type"
        );
    }
}
