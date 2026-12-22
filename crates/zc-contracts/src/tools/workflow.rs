//! Port of `apps/zcode-cli/packages/contracts/src/tools/workflow.ts`: the Workflow tool, the
//! deterministic multi-agent workflow launcher.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions;
//! `WORKFLOW_RUN_ID_PATTERN` is a lazily compiled `JsRegex`; `WorkflowOutputStatus` is an enum.
//! A stated difference in text (ruling R-ROOT-4): the `name` field's description names
//! `.polybius/workflows/` first and the original's `.zcode/workflows/` second (the original
//! names only the latter).

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_regex::JsRegex;
use zc_schema::{IssueCode, IssueSpec, Schema, enum_, object, string, unknown};

use super::json_schema::to_tool_json_schema;
use crate::interfaces::shared::TraceId;
use crate::model::index::JsonSchema;

/// The longest inline script.
pub const WORKFLOW_SCRIPT_MAX_LENGTH: usize = 524_288;

/// `/^wf_[a-z0-9-]{6,}$/`: the shape of a workflow run id.
pub static WORKFLOW_RUN_ID_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new("^wf_[a-z0-9-]{6,}$", "").expect("the workflow run id pattern is valid")
});

fn is_present(input: &Value, key: &str) -> bool {
    match input.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// The input of Workflow.
pub fn workflow_input_schema() -> Schema {
    object([
        (
            "args",
            unknown().optional().describe(
                "Optional input value exposed to the script as the global `args`, verbatim. Pass arrays/objects as actual JSON values, NOT as a JSON-encoded string \u{2014} a stringified list breaks `args.filter`/`args.map` in the script. Use for parameterized named workflows (e.g. a research question).",
            ),
        ),
        (
            "description",
            string()
                .optional()
                .describe("Ignored \u{2014} set the workflow description in the script's `meta` block."),
        ),
        (
            "name",
            string().min(1).optional().describe(
                // Ruling R-ROOT-4: a stated difference from the original's text (which names
                // only `.zcode/workflows/`): this program's directory first, the original's
                // second, from the one definition (zc_shared::project_names).
                concat!(
                    "Name of a predefined workflow (built-in or from ",
                    zc_shared::project_dir_name!(),
                    "/workflows/ or ",
                    zc_shared::original_project_dir_name!(),
                    "/workflows/). Resolves to a self-contained script."
                ),
            ),
        ),
        (
            "resumeFromRunId",
            string()
                .regex(WORKFLOW_RUN_ID_PATTERN.clone())
                .optional()
                .describe(
                    "Run ID of a prior Workflow invocation to resume from. Completed agent() calls with unchanged (prompt, opts) return their cached results instantly; only edited or new calls re-run. Same-session only. Stop the prior run first (TaskStop) before resuming.",
                ),
        ),
        (
            "script",
            string().max(WORKFLOW_SCRIPT_MAX_LENGTH).optional().describe(
                "Self-contained workflow script. Must begin with `export const meta = { name, description, phases }` (pure literal, no computed values) followed by the script body using agent()/parallel()/pipeline()/phase().",
            ),
        ),
        (
            "scriptPath",
            string().min(1).optional().describe(
                "Path to a workflow script file on disk. Every Workflow invocation persists its script under the session directory and returns the path in the tool result. To iterate, edit that file with Write/Edit and re-invoke Workflow with the same `scriptPath` instead of re-sending the full script. Takes precedence over `script` and `name`.",
            ),
        ),
        (
            "title",
            string()
                .optional()
                .describe("Ignored \u{2014} set the workflow title in the script's `meta` block."),
        ),
    ])
    .strict()
    .super_refine(|input, context| {
        if ["scriptPath", "script", "name", "resumeFromRunId"]
            .iter()
            .any(|key| is_present(input, key))
        {
            return;
        }
        context.add_issue(
            IssueSpec::new(IssueCode::Custom)
                .message("Workflow requires scriptPath, script, name, or resumeFromRunId."),
        );
    })
}

/// The type inferred from [`workflow_input_schema`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowInput {
    /// The value exposed to the script as `args`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
    /// Ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// A predefined workflow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A prior run to resume from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_from_run_id: Option<String>,
    /// An inline script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// A script file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    /// Ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// `WorkflowInputJsonSchema`.
pub fn workflow_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&workflow_input_schema())
}

/// `WorkflowOutputStatusSchema`.
pub fn workflow_output_status_schema() -> Schema {
    enum_(&["backgrounded", "completed", "failed"])
}

/// The type inferred from [`workflow_output_status_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowOutputStatus {
    /// `"backgrounded"`
    #[serde(rename = "backgrounded")]
    Backgrounded,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
}

/// The output of Workflow.
pub fn workflow_output_schema() -> Schema {
    object([
        (
            "backgroundTaskId",
            string().regex(WORKFLOW_RUN_ID_PATTERN.clone()),
        ),
        ("name", string().min(1).optional()),
        ("response", string()),
        ("runId", string().regex(WORKFLOW_RUN_ID_PATTERN.clone())),
        ("scriptPath", string().min(1).optional()),
        ("status", workflow_output_status_schema()),
        ("traceId", string().min(1)),
    ])
    .strict()
}

/// The type inferred from [`workflow_output_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowOutput {
    /// The background task (the run id).
    pub background_task_id: String,
    /// The workflow name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The text for the model.
    pub response: String,
    /// The run.
    pub run_id: String,
    /// The persisted script file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    /// The outcome.
    pub status: WorkflowOutputStatus,
    /// The trace.
    pub trace_id: String,
}

/// `WorkflowOutputJsonSchema`.
pub fn workflow_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&workflow_output_schema())
}

/// A Workflow result (`WorkflowToolResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowToolResult {
    /// The result.
    pub output: WorkflowOutput,
    /// The trace.
    pub trace_id: TraceId,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_workflow_input`).
        let expected = r##"{"type":"object","properties":{"args":{"description":"Optional input value exposed to the script as the global `args`, verbatim. Pass arrays/objects as actual JSON values, NOT as a JSON-encoded string @EM@ a stringified list breaks `args.filter`/`args.map` in the script. Use for parameterized named workflows (e.g. a research question)."},"description":{"type":"string","description":"Ignored @EM@ set the workflow description in the script's `meta` block."},"name":{"type":"string","minLength":1,"description":"Name of a predefined workflow (built-in or from .polybius/workflows/ or .zcode/workflows/). Resolves to a self-contained script."},"resumeFromRunId":{"type":"string","pattern":"^wf_[a-z0-9-]{6,}$","description":"Run ID of a prior Workflow invocation to resume from. Completed agent() calls with unchanged (prompt, opts) return their cached results instantly; only edited or new calls re-run. Same-session only. Stop the prior run first (TaskStop) before resuming."},"script":{"type":"string","maxLength":524288,"description":"Self-contained workflow script. Must begin with `export const meta = { name, description, phases }` (pure literal, no computed values) followed by the script body using agent()/parallel()/pipeline()/phase()."},"scriptPath":{"type":"string","minLength":1,"description":"Path to a workflow script file on disk. Every Workflow invocation persists its script under the session directory and returns the path in the tool result. To iterate, edit that file with Write/Edit and re-invoke Workflow with the same `scriptPath` instead of re-sending the full script. Takes precedence over `script` and `name`."},"title":{"type":"string","description":"Ignored @EM@ set the workflow title in the script's `meta` block."}},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##;
        assert_eq!(
            serde_json::to_string(&workflow_input_json_schema()).expect("schema encodes"),
            expected.replace("@EM@", "\u{2014}")
        );
    }

    #[test]
    fn a_script_source_is_required() {
        let schema = workflow_input_schema();
        let error = zc_schema::zod3::parse(&schema, &json!({"title": "x"})).expect_err("no source");
        assert_eq!(
            error.issues[0].message,
            "Workflow requires scriptPath, script, name, or resumeFromRunId."
        );
        assert!(zc_schema::zod3::parse(&schema, &json!({"name": "review"})).is_ok());
    }
}
