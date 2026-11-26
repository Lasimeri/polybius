//! Port of `apps/zcode-cli/packages/contracts/src/tools/task-stop.ts`: the TaskStop tool, which
//! stops a background task.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, object, string};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const TASK_STOP_TOOL_NAME: &str = "TaskStop";

/// The input of TaskStop.
pub fn task_stop_input_schema() -> Schema {
    object([
        (
            "task_id",
            string()
                .optional()
                .describe("The ID of the background task to stop"),
        ),
        (
            "shell_id",
            string()
                .optional()
                .describe("Deprecated: use task_id instead"),
        ),
    ])
    .strict()
}

/// The type inferred from [`task_stop_input_schema`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskStopInput {
    /// The ID of the background task to stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// Deprecated: use task_id instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell_id: Option<String>,
}

/// `TaskStopInputJsonSchema`.
pub fn task_stop_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&task_stop_input_schema())
}

/// The output of TaskStop.
pub fn task_stop_output_schema() -> Schema {
    object([
        ("message", string()),
        ("task_id", string()),
        ("task_type", string()),
        ("command", string().optional()),
    ])
    .strict()
}

/// The type inferred from [`task_stop_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskStopOutput {
    /// What happened.
    pub message: String,
    /// The stopped task.
    pub task_id: String,
    /// The kind of the stopped task.
    pub task_type: String,
    /// The command of a stopped shell task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

/// `TaskStopOutputJsonSchema`.
pub fn task_stop_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&task_stop_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_task_stop_input`).
        assert_eq!(
            serde_json::to_string(&task_stop_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"task_id":{"type":"string","description":"The ID of the background task to stop"},"shell_id":{"type":"string","description":"Deprecated: use task_id instead"}},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
