//! Port of `apps/zcode-cli/packages/contracts/src/tools/fill-workflow-hole.ts`: the
//! FillWorkflowHole tool, which gives a hole that waits for code its function body
//! (docs/dynamic-workflow/launch.md, "The `FillWorkflowHole` tool"; engine side: "Holes" in
//! apps/zcode-cli/packages/dynamic-workflow/docs/execution-engine.md; port method
//! `DynamicWorkflowRunPort.fillHole`).
//!
//! Why it is a tool apart from AmendWorkflow: filling **starts nothing**; the run keeps its id,
//! journal and subagents and only grows the piece the model wrote where the hole stands. The
//! output shares one shape with CreateWorkflow / AmendWorkflow, so the display payload of a valid
//! script rides on the tool row like a start does, and the run card takes the latest one under
//! its run id.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions;
//! `FillWorkflowHoleOutputSchema` is `create_workflow_output_schema` itself.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{Schema, boolean, number, object, string};

use super::create_workflow::{
    CreateWorkflowOutput, create_workflow_output_json_schema, create_workflow_output_schema,
};
use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const FILL_WORKFLOW_HOLE_TOOL_NAME: &str = "FillWorkflowHole";

/// The violation text of "give exactly one body source". The same place and tone as
/// `CREATE_WORKFLOW_SOURCE_ERROR`; unlike AmendWorkflow, giving neither is **also** a violation
/// here: there is no body to keep.
pub const FILL_WORKFLOW_HOLE_SOURCE_ERROR: &str = "Provide exactly one body source: `script` for the hole's statements written inline, or `path` for a file holding them (usually the fill file a rejected attempt was saved to). Passing both, or neither, is ambiguous.";

/// The model-facing input. `hole` is not here: it is the fact resolveInput fills in (below),
/// and the model's JSON schema does not list it.
fn fill_workflow_hole_model_input_shape() -> Vec<(&'static str, Schema)> {
    vec![
        (
            "run_id",
            string()
                .min(1)
                .describe("ID of the run that is waiting at the hole (from the hole notification)."),
        ),
        (
            "hole_id",
            string().min(1).describe(
                "The hole's site id from the notification or from GetWorkflowRun's holes, e.g. `hole#21b40fca`.",
            ),
        ),
        // The body is **only statements**: no `hole(...)` call, no arrow, none of the script
        // around it. The tool splices it into the run's archived script as the hole's function
        // body and compiles the whole (docs/dynamic-workflow/launch.md, "Input and output").
        (
            "script",
            string().min(1).optional().describe(
                "The body: only the statements of the hole's function, inline. This OR `path`, never both. It is compiled where the hole stands and sees every binding declared before it; it must return the hole's type.",
            ),
        ),
        // The return trip of a rejected attempt ("The fill file"): an inline submission is
        // written to the fill file, the diagnostics give that file's line numbers, and the next
        // attempt changes one line and hands the same path back.
        (
            "path",
            string().min(1).optional().describe(
                "A file holding those statements \u{2014} usually the fill file named by a rejected attempt, edited in place. This OR `script`, never both.",
            ),
        ),
    ]
}

/// The hole facts resolveInput fills in (docs/dynamic-workflow/launch.md, "Approval").
///
/// The permission decision (runs of this session need no confirmation) and the confirmation
/// window (the hole's name and type, the draft path) both read it, both before the handler and
/// both synchronously, so resolveInput (asynchronous, the only port read of the whole flow)
/// computes it into the input. Normalization **always overwrites** it: a model forging it has no
/// effect (the same precedent as AmendWorkflow's `predecessor`).
///
/// `owned_by_this_session` folds in the second condition of the amend rule: the run belongs to
/// this session **and** was not stopped by the user. A run the user stopped cannot still wait at
/// a hole, so in practice this bit is only false because of ownership.
pub fn fill_workflow_hole_hole_schema() -> Schema {
    object([
        // The hole's literal name (`"decide grouping"` of `hole<T>("decide grouping", ...)`).
        ("name", string().min(1)),
        // The hole's type argument as written in the script (`Verdict`, `string[]`).
        ("type", string().min(1)),
        // The run's draft file (absolute path); absent when the run recorded no file.
        ("draft_path", string().min(1).optional()),
        // The line of the hole call in the draft (from 1); absent when unreadable.
        ("line", number().int().positive().optional()),
        ("owned_by_this_session", boolean()),
    ])
    .strict()
}

/// The type inferred from [`fill_workflow_hole_hole_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FillWorkflowHoleHole {
    /// The hole's literal name.
    pub name: String,
    /// The hole's type argument.
    #[serde(rename = "type")]
    pub type_: String,
    /// The run's draft file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_path: Option<String>,
    /// The line of the hole call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    /// The run belongs to this session and was not stopped by the user.
    pub owned_by_this_session: bool,
}

/// "This run belongs to this session and was not stopped by the user": the owner rule that
/// needs no confirmation (docs/dynamic-workflow/launch.md, "Approval", reading "Amending this
/// session's runs").
///
/// The same argument as `isAmendWorkflowOwnedPredecessor`: it lives in the contract, and the
/// permission service and the handler read one predicate. It takes `unknown`: the permission
/// service has the unparsed tool input, the handler the parsed fact block.
pub fn is_fill_workflow_hole_owned_run(hole: Option<&Value>) -> bool {
    hole.and_then(Value::as_object)
        .is_some_and(|hole| hole.get("owned_by_this_session") == Some(&Value::Bool(true)))
}

/// The runtime input: the model-facing keys plus the filled-in `hole`. `.strict()`: any old
/// spelling is a visible error here. After normalization `script` (the body's bytes) and `path`
/// may both be present: a `path` submission is read into `script` and the path stays as
/// provenance, the same "read once, only once" discipline as AmendWorkflow.
pub fn fill_workflow_hole_input_schema() -> Schema {
    let mut shape = fill_workflow_hole_model_input_shape();
    shape.push(("hole", fill_workflow_hole_hole_schema().optional()));
    object(shape).strict()
}

/// The type inferred from [`fill_workflow_hole_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FillWorkflowHoleInput {
    /// The waiting run.
    pub run_id: String,
    /// The hole's site id.
    pub hole_id: String,
    /// The body, inline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// A file holding the body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The filled-in hole facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole: Option<FillWorkflowHoleHole>,
}

/// The JSON schema given to the model: without `hole`.
pub fn fill_workflow_hole_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&object(fill_workflow_hole_model_input_shape()).strict())
}

/// The output **is** `CreateWorkflowOutput` (the same schema, not a copy): the display payload
/// therefore has the protocol shape of a start row, and the UI's CreateWorkflow row renderer
/// picks this tool's rows by tool name. Filling starts nothing, so `status: "backgrounded"` and
/// `backgroundTaskId` are always absent here.
pub fn fill_workflow_hole_output_schema() -> Schema {
    create_workflow_output_schema()
}

/// The type inferred from [`fill_workflow_hole_output_schema`].
pub type FillWorkflowHoleOutput = CreateWorkflowOutput;

/// `FillWorkflowHoleOutputJsonSchema`.
pub fn fill_workflow_hole_output_json_schema() -> JsonSchema {
    create_workflow_output_json_schema()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_fill_workflow_hole_input`).
        let expected = r##"{"type":"object","properties":{"run_id":{"type":"string","minLength":1,"description":"ID of the run that is waiting at the hole (from the hole notification)."},"hole_id":{"type":"string","minLength":1,"description":"The hole's site id from the notification or from GetWorkflowRun's holes, e.g. `hole#21b40fca`."},"script":{"type":"string","minLength":1,"description":"The body: only the statements of the hole's function, inline. This OR `path`, never both. It is compiled where the hole stands and sees every binding declared before it; it must return the hole's type."},"path":{"type":"string","minLength":1,"description":"A file holding those statements @EM@ usually the fill file named by a rejected attempt, edited in place. This OR `script`, never both."}},"required":["run_id","hole_id"],"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##;
        assert_eq!(
            serde_json::to_string(&fill_workflow_hole_input_json_schema()).expect("schema encodes"),
            expected.replace("@EM@", "\u{2014}")
        );
    }

    #[test]
    fn only_an_explicit_true_owns_the_run() {
        assert!(is_fill_workflow_hole_owned_run(Some(
            &json!({"owned_by_this_session": true})
        )));
        assert!(!is_fill_workflow_hole_owned_run(Some(
            &json!({"owned_by_this_session": "true"})
        )));
        assert!(!is_fill_workflow_hole_owned_run(Some(&json!(null))));
        assert!(!is_fill_workflow_hole_owned_run(None));
    }
}
