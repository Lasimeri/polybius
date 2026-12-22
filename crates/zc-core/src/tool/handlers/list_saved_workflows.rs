//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/list-saved-workflows.ts` (170
//! lines).
//!
//! ListSavedWorkflows: the dynamic-workflow definitions saved in this project
//! (`SAVED_WORKFLOW_PROJECT_DIR`) and the global archive, as rows the model can run through
//! CreateWorkflow's `saved` source.
//!
//! Differences:
//! - The scan is `saved_workflows::list_saved_workflows` with the session's working directory
//!   (`"."` when empty, the original's `?? "."`) and the real home directory, as the original's
//!   `listSavedWorkflows({ cwd })`. The handler's body is `list_saved_workflows_output(cwd,
//!   home_dir)` so a test can pass a home directory under its scratch folder.
//! - A failed input `parse` is a `CoreError`.

use std::sync::Arc;

use serde_json::Value;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::ToolPermissionPatternSource;
use zc_contracts::tools::list_saved_workflows::{
    LIST_SAVED_WORKFLOWS_TOOL_NAME, ListSavedWorkflowsOutput,
    list_saved_workflows_input_json_schema, list_saved_workflows_input_schema,
    list_saved_workflows_output_json_schema, list_saved_workflows_output_schema,
};
use zc_contracts::tools::saved_workflow::SAVED_WORKFLOW_PROJECT_DIR;
use zc_json::Maybe;

use crate::tool::handlers::list_workflow_runs::{
    RunToolSpec, failed, run_tool_entry, to_value, wire,
};
use crate::tool::handlers::saved_workflows::{ListSavedWorkflowsOptions, list_saved_workflows};
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext};

const LIST_SAVED_WORKFLOWS_TIMEOUT_MS: i64 = 10_000;
const LIST_SAVED_WORKFLOWS_MODEL_BYTES: i64 = 24_000;

/// `LIST_SAVED_WORKFLOWS_DESCRIPTION`.
fn list_saved_workflows_description() -> String {
    [
        format!(
            "Lists the dynamic workflows saved in this project (`{SAVED_WORKFLOW_PROJECT_DIR}/`, keyed on the session's working directory) and the global archive (`~/.zcode/workflows`, available from every project). These are workflow DEFINITIONS you can run, not past runs \u{2014} for the run history use ListWorkflowRuns instead."
        ),
        String::new(),
        "- Each row gives the name, what the workflow does, when to reach for it, and the arguments it takes.".to_string(),
        "- Run one by passing its name to CreateWorkflow as `saved: { name, args }`. The user still confirms the run.".to_string(),
        "- Check here before writing a workflow from scratch: if the project already saved one that fits, running it beats rebuilding it.".to_string(),
        "- `invalid` lists saved files that could not be read (usually a hand-edited metadata block). They are named so they can be fixed, not silently skipped.".to_string(),
    ]
    .join("\n")
}

/// `listSavedWorkflowsHandler(input, context)`.
fn list_saved_workflows_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    zc_schema::zod3::parse(&list_saved_workflows_input_schema(), input)
        .map_err(|error| failed(&error.to_string()))?;
    let cwd = if context.working_directory.is_empty() {
        "."
    } else {
        context.working_directory.as_str()
    };
    to_value(list_saved_workflows_output(cwd, None))
}

/// The handler's output for `cwd`; `home_dir` `None` is the real home directory.
fn list_saved_workflows_output(cwd: &str, home_dir: Option<&str>) -> ListSavedWorkflowsOutput {
    let result = list_saved_workflows(&ListSavedWorkflowsOptions {
        cwd,
        scope: None,
        home_dir,
    });
    ListSavedWorkflowsOutput {
        workflows: result.entries,
        invalid: if result.invalid.is_empty() {
            None
        } else {
            Some(result.invalid)
        },
    }
}

/// `formatListSavedWorkflowsModelContent(output)`.
fn format_list_saved_workflows_model_content(output: &Value) -> ModelMessageContent {
    let invalid_result =
        || ModelMessageContent::Text("ListSavedWorkflows returned an invalid result.".to_string());
    let Ok(parsed) = zc_schema::zod3::parse(&list_saved_workflows_output_schema(), output) else {
        return invalid_result();
    };
    let Ok(parsed) = serde_json::from_value::<ListSavedWorkflowsOutput>(parsed) else {
        return invalid_result();
    };
    let workflows = &parsed.workflows;

    if workflows.is_empty() && parsed.invalid.is_none() {
        return ModelMessageContent::Text(
            [
                "<saved_workflows count=\"0\">".to_string(),
                format!(
                    "No workflows are saved in this project yet. Saved definitions live in {SAVED_WORKFLOW_PROJECT_DIR}/."
                ),
                "</saved_workflows>".to_string(),
            ]
            .join("\n"),
        );
    }

    let blocks: Vec<String> = workflows
        .iter()
        .map(|workflow| {
            let mut lines = vec![
                format!(
                    "<workflow name=\"{}\" scope=\"{}\">",
                    escape_attribute(&workflow.name),
                    wire(&workflow.scope)
                ),
                format!("  {}", workflow.description),
            ];
            if let Some(when) = &workflow.when_to_use {
                lines.push(format!("  When to use: {when}"));
            }
            for (key, spec) in workflow.args.iter().flat_map(|args| args.0.iter()) {
                let mut notes = vec![wire(&spec.type_)];
                if spec.required == Some(true) {
                    notes.push("required".to_string());
                }
                match &spec.default {
                    Maybe::Absent => {}
                    Maybe::Null => notes.push("default null".to_string()),
                    Maybe::Value(value) => notes.push(format!(
                        "default {}",
                        zc_json::stringify::stringify(value).unwrap_or_default()
                    )),
                }
                let description = match &spec.description {
                    None => String::new(),
                    Some(description) => format!(" \u{2014} {description}"),
                };
                lines.push(format!("  arg {key} ({}){description}", notes.join(", ")));
            }
            lines.push("</workflow>".to_string());
            lines.join("\n")
        })
        .collect();

    let invalid_lines = parsed.invalid.iter().flatten().map(|entry| {
        format!(
            "<invalid path=\"{}\">{}</invalid>",
            escape_attribute(&entry.path),
            entry.reason
        )
    });

    let mut lines = vec![format!("<saved_workflows count=\"{}\">", workflows.len())];
    lines.extend(blocks);
    lines.extend(invalid_lines);
    lines.push("</saved_workflows>".to_string());
    ModelMessageContent::Text(lines.join("\n"))
}

/// `escapeAttribute(value)`.
fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

/// `listSavedWorkflowsToolEntry`.
pub fn list_saved_workflows_tool_entry() -> ToolEntry {
    run_tool_entry(RunToolSpec {
        capability: "List the reusable dynamic-workflow definitions saved in this project",
        name: LIST_SAVED_WORKFLOWS_TOOL_NAME,
        description: list_saved_workflows_description(),
        read_only: true,
        permission: "listSavedWorkflows",
        permission_reason: "ListSavedWorkflows reads the saved workflow definitions of the current project",
        pattern_sources: vec![ToolPermissionPatternSource::ToolName],
        timeout_ms: LIST_SAVED_WORKFLOWS_TIMEOUT_MS,
        model_bytes: LIST_SAVED_WORKFLOWS_MODEL_BYTES,
        cancel_message: "ListSavedWorkflows scans the project's workflow directory synchronously and cannot be cancelled",
        propagate_to_adapters: false,
        input_json_schema: list_saved_workflows_input_json_schema(),
        output_json_schema: list_saved_workflows_output_json_schema(),
        input_schema: list_saved_workflows_input_schema(),
        output_schema: list_saved_workflows_output_schema(),
        handler: Arc::new(list_saved_workflows_handler),
        format: format_list_saved_workflows_model_content,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(value: &Value) -> String {
        match format_list_saved_workflows_model_content(value) {
            ModelMessageContent::Text(text) => text,
            other => panic!("not text: {other:?}"),
        }
    }

    /// lanes/t7/saved_workflows_probe.ts, lines `lswModel`, `lswEmpty`, `lswInvalid`.
    #[test]
    fn the_rows_answer_as_the_original() {
        let output = json!({
            "workflows": [{
                "name": "a\"b", "description": "Does it.", "whenToUse": "Often.",
                "args": { "n": { "type": "number", "required": true, "default": 3,
                                 "description": "how many" },
                          "s": { "type": "string" } },
                "scope": "project", "path": "p/a.ts"
            }],
            "invalid": [{ "path": "x<y.ts", "reason": "bad <meta>" }]
        });
        assert_eq!(
            text(&output),
            "<saved_workflows count=\"1\">\n<workflow name=\"a&quot;b\" scope=\"project\">\n  Does it.\n  When to use: Often.\n  arg n (number, required, default 3) \u{2014} how many\n  arg s (string)\n</workflow>\n<invalid path=\"x&lt;y.ts\">bad <meta></invalid>\n</saved_workflows>"
        );
        // The original's row with its project directory mapped to this program's (R-ROOT-1).
        assert_eq!(
            text(&json!({ "workflows": [] })),
            "<saved_workflows count=\"0\">\nNo workflows are saved in this project yet. Saved definitions live in .zcode/workflows/.\n</saved_workflows>"
                .replace(
                    zc_contracts::tools::saved_workflow::ORIGINAL_SAVED_WORKFLOW_PROJECT_DIR,
                    SAVED_WORKFLOW_PROJECT_DIR
                )
        );
        assert_eq!(
            text(&json!({ "workflows": 1 })),
            "ListSavedWorkflows returned an invalid result."
        );
    }

    #[test]
    fn an_empty_project_lists_nothing() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../lanes/t7/scratch/list_saved_workflows_empty");
        let root = root.to_str().expect("utf-8");
        let output = list_saved_workflows_output(root, Some(root));
        assert_eq!(to_value(output).unwrap(), json!({ "workflows": [] }));
    }
}
