//! Port of `apps/zcode-cli/packages/contracts/src/tools/eval-workflow-snippet.ts`: the
//! EvalWorkflowSnippet tool, which compiles and runs a dynamic workflow snippet synchronously
//! (the scratch facade).
//!
//! The experiment channel of workflow authoring: the same compile / lowering / sandbox /
//! world-read execution surface, an in-memory journal, fully transient.
//!
//! Differences from the TypeScript: the JSON Schema constants are functions.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, number, object, string};

use super::create_workflow::{CreateWorkflowDiagnostic, create_workflow_diagnostic_schema};
use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const EVAL_WORKFLOW_SNIPPET_TOOL_NAME: &str = "EvalWorkflowSnippet";

/// The snippet wall clock defaults to 60 s, at most 600 s (real build-like checks need room).
pub const EVAL_WORKFLOW_SNIPPET_DEFAULT_TIMEOUT_MS: i64 = 60_000;
/// The largest wall clock.
pub const EVAL_WORKFLOW_SNIPPET_MAX_TIMEOUT_MS: i64 = 600_000;
/// The smallest wall clock.
pub const EVAL_WORKFLOW_SNIPPET_MIN_TIMEOUT_MS: i64 = 1_000;

/// The violation text of "give exactly one snippet" (the same tone as the other three tools).
pub const EVAL_WORKFLOW_SNIPPET_SOURCE_ERROR: &str = "Provide exactly one snippet source: `code` for the snippet inline, or `path` for a file holding it. Passing both, or neither, is ambiguous.";

/// The input of EvalWorkflowSnippet.
pub fn eval_workflow_snippet_input_schema() -> Schema {
    object([
        (
            "code",
            string()
                .min(1)
                .optional()
                .describe("The snippet, inline. This OR `path`, never both."),
        ),
        // The second source of the snippet. **The whole file is code**: a snippet has none of
        // the semantics of a saved definition, and a file that happens to start with
        // `/* zcode-workflow` must not be stripped as a declaration block.
        (
            "path",
            string()
                .min(1)
                .optional()
                .describe("A file holding the snippet, read whole. This OR `code`, never both."),
        ),
        (
            "timeoutMs",
            number()
                .int()
                .min(EVAL_WORKFLOW_SNIPPET_MIN_TIMEOUT_MS)
                .max(EVAL_WORKFLOW_SNIPPET_MAX_TIMEOUT_MS)
                .optional()
                .describe(
                    "Wall clock for the whole snippet, in ms. Default 60000, at most 600000.",
                ),
        ),
    ])
    .strict()
}

/// The type inferred from [`eval_workflow_snippet_input_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalWorkflowSnippetInput {
    /// The snippet, inline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// A file holding the snippet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The wall clock in ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
}

/// `EvalWorkflowSnippetInputJsonSchema`.
pub fn eval_workflow_snippet_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&eval_workflow_snippet_input_schema())
}

// The bound of logs (every payload on a protocol boundary is bounded): count times length of
// one entry; the service truncates beyond it and marks the truncation.

/// The most log entries.
pub const EVAL_WORKFLOW_SNIPPET_MAX_LOGS: usize = 100;
/// The longest log entry.
pub const EVAL_WORKFLOW_SNIPPET_MAX_LOG_CHARS: usize = 2_048;
/// The serialization limit of the top-level return value (the harness does not measure artifact
/// size; this bound belongs to the service/tool layer).
pub const EVAL_WORKFLOW_SNIPPET_MAX_ARTIFACT_BYTES: usize = 256 * 1024;

/// The output of EvalWorkflowSnippet.
pub fn eval_workflow_snippet_output_schema() -> Schema {
    object([
        // True when the compile is clean and the script returned normally; false with
        // diagnostics or a failed run (timeout / throw / cap).
        ("ok", boolean()),
        ("diagnostics", array(create_workflow_diagnostic_schema())),
        // The engine's `log()` events in arrival order (bounded; when truncated the last entry
        // is the mark).
        (
            "logs",
            array(string().max(EVAL_WORKFLOW_SNIPPET_MAX_LOG_CHARS)),
        ),
        // The text for the model: the serialized artifact / the diagnostics list / the
        // structured failure (error code + message).
        ("response", string()),
        ("durationMs", number().int().nonnegative()),
    ])
    .strict()
}

/// The type inferred from [`eval_workflow_snippet_output_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalWorkflowSnippetOutput {
    /// Whether the snippet compiled and returned.
    pub ok: bool,
    /// The diagnostics.
    pub diagnostics: Vec<CreateWorkflowDiagnostic>,
    /// The captured log lines.
    pub logs: Vec<String>,
    /// The text for the model.
    pub response: String,
    /// How long it ran.
    pub duration_ms: i64,
}

/// `EvalWorkflowSnippetOutputJsonSchema`.
pub fn eval_workflow_snippet_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&eval_workflow_snippet_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_json_schema_is_the_reference() {
        // Pinned in crates/zc-schema/tests/zod_golden.rs (`tool_eval_workflow_snippet_input`).
        assert_eq!(
            serde_json::to_string(&eval_workflow_snippet_input_json_schema())
                .expect("schema encodes"),
            r##"{"type":"object","properties":{"code":{"type":"string","minLength":1,"description":"The snippet, inline. This OR `path`, never both."},"path":{"type":"string","minLength":1,"description":"A file holding the snippet, read whole. This OR `code`, never both."},"timeoutMs":{"type":"integer","minimum":1000,"maximum":600000,"description":"Wall clock for the whole snippet, in ms. Default 60000, at most 600000."}},"additionalProperties":false,"$schema":"https://json-schema.org/draft/2020-12/schema"}"##
        );
    }
}
