//! Port of `apps/zcode-cli/packages/contracts/src/tools/task-output.ts`: the (deprecated)
//! TaskOutput tool, which reads the output of a background task.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions;
//! `TaskOutputInputJsonSchema` is the tool schema with `required` overridden, as the TypeScript
//! spreads it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{Schema, boolean, enum_, number, object, preprocess, string};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const TASK_OUTPUT_TOOL_NAME: &str = "TaskOutput";

/// The names the tool also answers to.
pub const TASK_OUTPUT_ALIASES: [&str; 4] = [
    "AgentOutputTool",
    "BashOutputTool",
    "AgentOutput",
    "BashOutput",
];

/// The description sent to providers.
pub const TASK_OUTPUT_PROVIDER_DESCRIPTION: &str = "DEPRECATED: Background tasks return their output file path in the tool result, and you receive a <task-notification> with the same path when the task completes.\n- For bash tasks: prefer using the Read tool on that output file path \u{2014} it contains stdout/stderr.\n- For local_agent tasks: use the Agent tool result directly. Do NOT Read the .output file \u{2014} it is a symlink to the full subagent conversation transcript (JSONL) and will overflow your context window.\n- For remote_agent tasks: prefer using the Read tool on the output file path \u{2014} it contains the streamed remote session output (same as bash).\n\n- Retrieves output from a running or completed task (background shell, agent, or remote session)\n- Takes a task_id parameter identifying the task\n- Returns the task output along with status information\n- Use block=true (default) to wait for task completion\n- Use block=false for non-blocking check of current status\n- Task IDs can be found using the /tasks command\n- Works with all task types: background shells, async agents, and remote sessions";

/// The input of TaskOutput.
pub fn task_output_input_schema() -> Schema {
    object([
        (
            "task_id",
            string().describe("The task ID to get output from"),
        ),
        (
            "block",
            semantic_boolean(boolean().default_(true)).describe("Whether to wait for completion"),
        ),
        (
            "timeout",
            number()
                .min(0)
                .max(600_000)
                .default_(30_000)
                .describe("Max wait time in ms"),
        ),
    ])
    .strict()
}

/// The type inferred from [`task_output_input_schema`] (with the defaults applied).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskOutputInput {
    /// The task.
    pub task_id: String,
    /// Wait for completion.
    pub block: bool,
    /// The longest wait in ms.
    #[serde(with = "crate::events::session_events::js_number")]
    pub timeout: f64,
}

/// `TaskOutputInputJsonSchema`: the provider schema still asks the model for `task_id`, `block`
/// and `timeout` explicitly.
pub fn task_output_input_json_schema() -> JsonSchema {
    let mut schema = to_tool_json_schema(&task_output_input_schema());
    schema.insert(
        "required".to_string(),
        Value::from(vec!["task_id", "block", "timeout"]),
    );
    schema
}

/// One task of a TaskOutput result.
pub fn task_output_task_schema() -> Schema {
    object([
        ("task_id", string()),
        ("task_type", string()),
        ("status", string()),
        ("description", string()),
        ("output", string()),
        ("exitCode", number().nullable().optional()),
        ("error", string().optional()),
        ("prompt", string().optional()),
        ("result", string().optional()),
        ("outputFile", string().optional()),
    ])
    .strict()
}

/// The type inferred from [`task_output_task_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskOutputTask {
    /// The task.
    pub task_id: String,
    /// The kind of task.
    pub task_type: String,
    /// Its status.
    pub status: String,
    /// Its description.
    pub description: String,
    /// The output so far.
    pub output: String,
    /// The exit code of a shell task.
    #[serde(
        rename = "exitCode",
        default,
        skip_serializing_if = "zc_json::Maybe::is_absent"
    )]
    pub exit_code: zc_json::Maybe<i64>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The prompt of an agent task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// The result of an agent task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// The output file.
    #[serde(
        rename = "outputFile",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub output_file: Option<String>,
}

/// How the retrieval ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TaskOutputRetrievalStatus {
    /// `"success"`
    #[serde(rename = "success")]
    Success,
    /// `"not_ready"`
    #[serde(rename = "not_ready")]
    NotReady,
    /// `"timeout"`
    #[serde(rename = "timeout")]
    Timeout,
}

/// The result of TaskOutput.
pub fn task_output_result_schema() -> Schema {
    object([
        (
            "retrieval_status",
            enum_(&["success", "not_ready", "timeout"]),
        ),
        ("task", task_output_task_schema().nullable()),
    ])
    .strict()
}

/// The type inferred from [`task_output_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskOutputResult {
    /// How the retrieval ended.
    pub retrieval_status: TaskOutputRetrievalStatus,
    /// The task, `null` when unknown.
    pub task: Option<TaskOutputTask>,
}

/// `TaskOutputResultJsonSchema`.
pub fn task_output_result_json_schema() -> JsonSchema {
    to_tool_json_schema(&task_output_result_schema())
}

fn semantic_boolean(schema: Schema) -> Schema {
    preprocess(
        |value| match value.as_str() {
            Some("true") => Value::Bool(true),
            Some("false") => Value::Bool(false),
            _ => value.clone(),
        },
        schema,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_task_output_input`).
        assert_eq!(
            serde_json::to_string(&task_output_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"task_id":{"type":"string","description":"The task ID to get output from"},"block":{"type":"boolean","default":true,"description":"Whether to wait for completion"},"timeout":{"type":"number","minimum":0,"maximum":600000,"default":30000,"description":"Max wait time in ms"}},"required":["task_id","block","timeout"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    #[test]
    fn result_json_schema_is_the_reference() {
        // Pinned from the original (`./x js`, TaskOutputResultJsonSchema).
        assert_eq!(
            serde_json::to_string(&task_output_result_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"retrieval_status":{"type":"string","enum":["success","not_ready","timeout"]},"task":{"oneOf":[{"type":"object","properties":{"task_id":{"type":"string"},"task_type":{"type":"string"},"status":{"type":"string"},"description":{"type":"string"},"output":{"type":"string"},"exitCode":{"type":["number","null"]},"error":{"type":"string"},"prompt":{"type":"string"},"result":{"type":"string"},"outputFile":{"type":"string"}},"required":["task_id","task_type","status","description","output"],"additionalProperties":false},{"type":"null"}]}},"required":["retrieval_status","task"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }

    #[test]
    fn block_accepts_the_strings_true_and_false() {
        let parsed = zc_schema::zod3::parse(
            &task_output_input_schema(),
            &json!({"task_id": "t", "block": "false"}),
        )
        .expect("the input parses");
        assert_eq!(
            parsed,
            json!({"task_id": "t", "block": false, "timeout": 30000})
        );
    }

    #[test]
    fn an_absent_block_is_the_default() {
        // The original: `runtimeInputSchema.parse({ task_id: "a" })` (lanes/t2/task_tools_probe.ts,
        // `parse.defaults`).
        let parsed = task_output_input_schema()
            .parse(&json!({"task_id": "a"}))
            .expect("the input parses");
        assert_eq!(
            parsed,
            json!({"task_id": "a", "block": true, "timeout": 30000})
        );
    }
}
