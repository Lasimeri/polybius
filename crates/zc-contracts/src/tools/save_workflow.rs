//! Port of `apps/zcode-cli/packages/contracts/src/tools/save-workflow.ts`: the SaveWorkflow
//! tool, which stores a dwf script with its metadata as a reusable definition of the project.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, object, string};

use super::create_workflow::{CreateWorkflowDiagnostic, create_workflow_diagnostic_schema};
use super::json_schema::to_tool_json_schema;
use super::saved_workflow::{
    SAVED_WORKFLOW_MAX_NAME_CHARS, SavedWorkflowArgsDeclaration, SavedWorkflowScope,
    SavedWorkflowShadowing, saved_workflow_args_declaration_schema, saved_workflow_scope_schema,
    saved_workflow_shadowing_schema,
};
use crate::model::index::JsonSchema;

/// The tool name.
pub const SAVE_WORKFLOW_TOOL_NAME: &str = "SaveWorkflow";

/// The violation text of "give exactly one body source". The field is not called `path`
/// because `path` is already the tool's **resolved destination** (the confirmation window and the
/// UI read it); two fields of one name, one input and one output, would only make the model pass
/// the save target in as the source file.
pub const SAVE_WORKFLOW_SOURCE_ERROR: &str = "Provide exactly one script source: `script` for the body inline, or `script_path` for the file holding it (a draft, usually). Passing both, or neither, is ambiguous.";

/// The business failure text when the model passes a script that brings its own frontmatter.
pub const SAVE_WORKFLOW_SENTINEL_IN_SCRIPT_ERROR: &str = "The `script` must be the workflow body only \u{2014} it already starts with a `/* zcode-workflow` metadata block. Pass the metadata through the `description` / `whenToUse` / `args` fields instead; the block is written for you.";

/// The input of SaveWorkflow.
pub fn save_workflow_input_schema() -> Schema {
    object([
        (
            "name",
            string()
                .min(1)
                .max(SAVED_WORKFLOW_MAX_NAME_CHARS)
                .describe("File-safe identifier: letters, digits, dot, dash and underscore."),
        ),
        (
            "description",
            string()
                .min(1)
                .describe("One line saying what the workflow does."),
        ),
        (
            "whenToUse",
            string()
                .min(1)
                .optional()
                .describe("When this workflow is the right answer."),
        ),
        (
            "args",
            saved_workflow_args_declaration_schema()
                .optional()
                .describe("Argument declarations the script reads off `args`."),
        ),
        (
            "script",
            string().optional().describe(
                "The script body, inline, without a metadata block. This OR `script_path`, never both.",
            ),
        ),
        // The second source of the body: a file already on disk, usually the draft that just
        // ran. When the file carries a metadata block **the block is dropped**: the fields of
        // this call decide the metadata, and the user approves those fields, not the file's.
        (
            "script_path",
            string().min(1).optional().describe(
                "A file holding the script body, usually a draft a result named. This OR `script`, never both.",
            ),
        ),
        // The **model** states the scope, the system does not guess: no default, a decision every
        // time. The criterion is neutral: does the script refer to anything of this repository?
        // Yes: project, no: global.
        (
            "scope",
            saved_workflow_scope_schema().describe(
                "\"project\" when the script depends on this repository; \"global\" when it depends on nothing in it. Required, no default.",
            ),
        ),
        // Provenance (docs/dynamic-workflow/launch.md, "`SaveWorkflow`"): which run this
        // definition was distilled from. **Not a third body source**: the body still only comes
        // from `script` / `script_path`, and the handler does not read it. Its only purpose is to
        // let that run's completion card recognize it was saved
        // (docs/dynamic-workflow/transcript-and-notifications.md, "Which workflow a run is saved
        // as"), and it is the **only** lasting link between the saved definition and that run:
        // the model picks a new name and rewrites the script, neither joins back.
        (
            "run_id",
            string().min(1).optional().describe(
                "Provenance only: the id of the run this workflow was distilled from, when saving a workflow that just ran. Pass it whenever you know it; it does not change what is saved.",
            ),
        ),
        // The three fields below are filled in by `resolveInput`, not by the model. They are the
        // **facts the confirmation window shows**: which file this save lands in, whether it is
        // an overwrite, whether it shadows the other scope. They travel in the input rather than
        // the display because the input channel is a schemaless pass-through for every client
        // version, so old desktops and legacy v3 also see the whole content.
        // Resolved: the destination file.
        ("path", string().min(1).optional()),
        // Resolved: the target exists, this approval is an **overwrite**.
        ("overwrite", boolean().optional()),
        // Resolved: the other scope has a definition of the same name (a shadowing fact for the
        // confirmation window). Absent means no namesake.
        ("shadowing", saved_workflow_shadowing_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`save_workflow_input_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveWorkflowInput {
    /// The file-safe name.
    pub name: String,
    /// One line of description.
    pub description: String,
    /// When to use the workflow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    /// The argument declarations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<SavedWorkflowArgsDeclaration>,
    /// The body, inline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// A file holding the body.
    #[serde(
        rename = "script_path",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub script_path: Option<String>,
    /// The scope.
    pub scope: SavedWorkflowScope,
    /// The run the workflow was distilled from.
    #[serde(rename = "run_id", default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// Resolved: the destination file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Resolved: the save overwrites.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite: Option<bool>,
    /// Resolved: the shadowing fact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadowing: Option<SavedWorkflowShadowing>,
}

/// `SaveWorkflowInputJsonSchema`.
pub fn save_workflow_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&save_workflow_input_schema())
}

/// The output shares the diagnostic shape of CreateWorkflow: both tools run **the same** type
/// checker, and diagnostics of two shapes would only teach the model two parsers.
///
/// `overwritten` only appears when a file was really written: a diagnostics-only result has no
/// "overwritten or not", and sending `false` would make the model think the save succeeded.
pub fn save_workflow_output_schema() -> Schema {
    object([
        ("diagnostics", array(create_workflow_diagnostic_schema())),
        ("ok", boolean()),
        ("response", string()),
        ("name", string().min(1)),
        ("scope", saved_workflow_scope_schema()),
        // The destination (when nothing was written: where it **would** have gone, so the model
        // can explain the error).
        ("path", string().min(1)),
        ("overwritten", boolean().optional()),
    ])
    .strict()
}

/// The type inferred from [`save_workflow_output_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveWorkflowOutput {
    /// The diagnostics.
    pub diagnostics: Vec<CreateWorkflowDiagnostic>,
    /// Whether the definition was saved.
    pub ok: bool,
    /// The text for the model.
    pub response: String,
    /// The name.
    pub name: String,
    /// The scope.
    pub scope: SavedWorkflowScope,
    /// The destination.
    pub path: String,
    /// Whether an existing file was overwritten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwritten: Option<bool>,
}

/// `SaveWorkflowOutputJsonSchema`.
pub fn save_workflow_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&save_workflow_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_save_workflow_input`).
        assert_eq!(
            serde_json::to_string(&save_workflow_input_json_schema()).expect("schema encodes"),
            r##"{"type":"object","properties":{"name":{"type":"string","minLength":1,"maxLength":64,"description":"File-safe identifier: letters, digits, dot, dash and underscore."},"description":{"type":"string","minLength":1,"description":"One line saying what the workflow does."},"whenToUse":{"type":"string","minLength":1,"description":"When this workflow is the right answer."},"args":{"type":"object","additionalProperties":{"type":"object","properties":{"type":{"type":"string","enum":["string","number","boolean","json"],"description":"Value type. \"json\" accepts any JSON value without further checking."},"description":{"type":"string","description":"What this argument means, for whoever calls the workflow later."},"required":{"type":"boolean","description":"When true the workflow cannot run without this argument."},"default":{"description":"Value used when the caller omits this argument."}},"required":["type"],"additionalProperties":false},"description":"Argument declarations the script reads off `args`.","propertyNames":{"type":"string"}},"script":{"type":"string","description":"The script body, inline, without a metadata block. This OR `script_path`, never both."},"script_path":{"type":"string","minLength":1,"description":"A file holding the script body, usually a draft a result named. This OR `script`, never both."},"scope":{"type":"string","enum":["project","global"],"description":"\"project\" when the script depends on this repository; \"global\" when it depends on nothing in it. Required, no default."},"run_id":{"type":"string","minLength":1,"description":"Provenance only: the id of the run this workflow was distilled from, when saving a workflow that just ran. Pass it whenever you know it; it does not change what is saved."},"path":{"type":"string","minLength":1},"overwrite":{"type":"boolean"},"shadowing":{"type":"string","enum":["hides_global","hidden_by_project"]}},"required":["name","description","scope"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
