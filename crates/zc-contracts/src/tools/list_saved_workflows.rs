//! Port of `apps/zcode-cli/packages/contracts/src/tools/list-saved-workflows.ts`: the
//! ListSavedWorkflows tool, which enumerates the dwf definitions saved in this project.
//!
//! It and ListWorkflowRuns are **two different things**: that one lists the runs that happened
//! (history), this one the definitions that can be run (a catalogue). The names deliberately
//! split on "Runs" / "SavedWorkflows", because the model's most likely mistake is asking "which
//! workflows have run" when it means "which workflows are available".
//!
//! Differences from the TypeScript: the JSON Schema constants are functions.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, object};

use super::json_schema::to_tool_json_schema;
use super::saved_workflow::{
    SavedWorkflowEntry, SavedWorkflowInvalidEntry, saved_workflow_entry_schema,
    saved_workflow_invalid_entry_schema,
};
use crate::model::index::JsonSchema;

/// The tool name.
pub const LIST_SAVED_WORKFLOWS_TOOL_NAME: &str = "ListSavedWorkflows";

/// The input of ListSavedWorkflows: no parameters.
pub fn list_saved_workflows_input_schema() -> Schema {
    // The same constraint as ListWorkflowRuns: deliberately no cwd input, the tool always scans
    // the current session's working directory. The model may not scan across projects, which is
    // also the premise of `sideEffectScope: "none"`.
    object(Vec::<(&str, Schema)>::new()).strict()
}

/// The type inferred from [`list_saved_workflows_input_schema`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListSavedWorkflowsInput {}

/// `ListSavedWorkflowsInputJsonSchema`.
pub fn list_saved_workflows_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&list_saved_workflows_input_schema())
}

/// The output of ListSavedWorkflows.
pub fn list_saved_workflows_output_schema() -> Schema {
    object([
        ("workflows", array(saved_workflow_entry_schema())),
        // The files that could not be read. Absent when empty: an empty list would hang a noise
        // field on every call.
        (
            "invalid",
            array(saved_workflow_invalid_entry_schema()).optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`list_saved_workflows_output_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListSavedWorkflowsOutput {
    /// The saved definitions.
    pub workflows: Vec<SavedWorkflowEntry>,
    /// The files that could not be read; absent when empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid: Option<Vec<SavedWorkflowInvalidEntry>>,
}

/// `ListSavedWorkflowsOutputJsonSchema`.
pub fn list_saved_workflows_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&list_saved_workflows_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_empty_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_list_saved_workflows_input`).
        assert_eq!(
            serde_json::to_string(&list_saved_workflows_input_json_schema())
                .expect("schema encodes"),
            r##"{"type":"object","properties":{},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
