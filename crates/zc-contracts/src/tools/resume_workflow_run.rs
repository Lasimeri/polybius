//! Port of `apps/zcode-cli/packages/contracts/src/tools/resume-workflow-run.ts`: resuming a
//! cancelled / Interrupted workflow run (see the contract of the port
//! `DynamicWorkflowRunPort.resume`).
//!
//! This is the third entry point of resuming a run (after the UI detail page button and the CLI
//! `/dwf resume`) with zero change to the execution base: the same `port.resume(runId)`, the same
//! runId continued in place (the script pinned by scriptHash, arguments and caps taken from the
//! journal, finished nodes replayed, unfinished nodes dispatched again).
//!
//! The output only has the success shape: failures go through ToolHandlerFailure (core side),
//! so every field is required. `status: "backgrounded"` lets the executor's automatic tracking
//! claim it by output shape, through the same trackBackgroundTask as CreateWorkflow.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; the literals are
//! `True` and a one-variant enum.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, literal, object, string};

use super::contract::True;
use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const RESUME_WORKFLOW_RUN_TOOL_NAME: &str = "ResumeWorkflowRun";

/// The input of ResumeWorkflowRun.
pub fn resume_workflow_run_input_schema() -> Schema {
    object([
        // snake_case like GetWorkflowRun's run_id (which follows TaskOutput's task_id): to the
        // model these three keys are run/task identifiers of one family. The resumable set
        // (cancelled and failed+Interrupted) is in the description; the authority is the server
        // side of port.resume, this is only routing guidance.
        (
            "run_id",
            string().min(1).describe(
                "The workflow run ID to resume \u{2014} a cancelled run or one that failed with code `Interrupted`, as seen with GetWorkflowRun or ListWorkflowRuns",
            ),
        ),
    ])
    .strict()
}

/// The type inferred from [`resume_workflow_run_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeWorkflowRunInput {
    /// The run to resume.
    pub run_id: String,
}

/// `ResumeWorkflowRunInputJsonSchema`.
pub fn resume_workflow_run_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&resume_workflow_run_input_schema())
}

/// The literal `"backgrounded"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ResumeWorkflowRunStatus {
    /// `"backgrounded"`
    #[default]
    #[serde(rename = "backgrounded")]
    Backgrounded,
}

/// The success output: the run resumed and is flying in the background.
///
/// - `backgroundTaskId` equals `runId` (the same identity as CreateWorkflow's backgrounded
///   output); cancellation, TaskOutput queries and the final notification share this one key.
/// - `status` only takes the literal `"backgrounded"`: the executor's background tracking fires
///   on this shape, and one more value would be one more lifecycle branch to explain.
/// - `response` is the guidance text for the model (do not poll, wait for the notification),
///   built by the core handler; it is prose, not a contract field, and the schema only
///   guarantees it is present.
pub fn resume_workflow_run_output_schema() -> Schema {
    object([
        ("ok", literal(true)),
        ("runId", string().min(1)),
        ("response", string()),
        ("status", literal("backgrounded")),
        ("backgroundTaskId", string().min(1)),
    ])
    .strict()
}

/// The type inferred from [`resume_workflow_run_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeWorkflowRunOutput {
    /// Always `true`.
    pub ok: True,
    /// The resumed run.
    pub run_id: String,
    /// The guidance text for the model.
    pub response: String,
    /// Always `"backgrounded"`.
    pub status: ResumeWorkflowRunStatus,
    /// Equals `run_id`.
    pub background_task_id: String,
}

/// `ResumeWorkflowRunOutputJsonSchema`.
pub fn resume_workflow_run_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&resume_workflow_run_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_resume_workflow_run_input`).
        let expected = r##"{"type":"object","properties":{"run_id":{"type":"string","minLength":1,"description":"The workflow run ID to resume @EM@ a cancelled run or one that failed with code `Interrupted`, as seen with GetWorkflowRun or ListWorkflowRuns"}},"required":["run_id"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##;
        assert_eq!(
            serde_json::to_string(&resume_workflow_run_input_json_schema())
                .expect("schema encodes"),
            expected.replace("@EM@", "\u{2014}")
        );
    }
}
