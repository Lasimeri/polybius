//! Port of `apps/zcode-cli/packages/contracts/src/tools/resolve-workflow-question.ts`: the main
//! agent answers a blocking question an actor escalated (see the port
//! `DynamicWorkflowRunPort.resolveQuestion`).
//!
//! Only the qid is taken, not a `(run_id, question_id)` pair: the qid is globally unique (across
//! runs), and letting the model pair them while several runs are in flight breeds mismatches.
//! Failures go through ToolHandlerFailure (core side), so this output only has the success
//! shape.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions; `ok: true` is
//! `tools::contract::True`.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, literal, object, string};

use super::contract::True;
use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const RESOLVE_WORKFLOW_QUESTION_TOOL_NAME: &str = "ResolveWorkflowQuestion";

/// The input of ResolveWorkflowQuestion.
pub fn resolve_workflow_question_input_schema() -> Schema {
    object([
        // snake_case like GetWorkflowRun's run_id / ResumeWorkflowRun's run_id: to the model
        // these are opaque identifier keys of one family.
        (
            "question_id",
            string().min(1).describe(
                "The question ID from the escalation notification, or from GetWorkflowRun's pending questions (looks like `dwfq-...`)",
            ),
        ),
        (
            "answer",
            string()
                .min(1)
                .describe("The answer text, delivered verbatim to the subagent that asked"),
        ),
    ])
    .strict()
}

/// The type inferred from [`resolve_workflow_question_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolveWorkflowQuestionInput {
    /// The question (`dwfq-...`).
    pub question_id: String,
    /// The answer text.
    pub answer: String,
}

/// `ResolveWorkflowQuestionInputJsonSchema`.
pub fn resolve_workflow_question_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&resolve_workflow_question_input_schema())
}

/// The output of ResolveWorkflowQuestion.
pub fn resolve_workflow_question_output_schema() -> Schema {
    object([
        ("ok", literal(true)),
        ("qid", string().min(1)),
        // The confirmation text for the model (prose, not a contract field; the schema only
        // guarantees it is present).
        ("response", string()),
    ])
    .strict()
}

/// The type inferred from [`resolve_workflow_question_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolveWorkflowQuestionOutput {
    /// Always `true`.
    pub ok: True,
    /// The answered question.
    pub qid: String,
    /// The confirmation text for the model.
    pub response: String,
}

/// `ResolveWorkflowQuestionOutputJsonSchema`.
pub fn resolve_workflow_question_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&resolve_workflow_question_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_resolve_workflow_question_input`).
        assert_eq!(
            serde_json::to_string(&resolve_workflow_question_input_json_schema())
                .expect("schema encodes"),
            r##"{"type":"object","properties":{"question_id":{"type":"string","minLength":1,"description":"The question ID from the escalation notification, or from GetWorkflowRun's pending questions (looks like `dwfq-...`)"},"answer":{"type":"string","minLength":1,"description":"The answer text, delivered verbatim to the subagent that asked"}},"required":["question_id","answer"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
