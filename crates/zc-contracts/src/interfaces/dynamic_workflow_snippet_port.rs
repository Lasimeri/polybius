//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-snippet.port.ts`:
//! the synchronous compile-and-run boundary of workflow snippets.
//!
//! It sits beside `DynamicWorkflowRunPort` (dynamic_workflow_run_port.rs) instead of being merged
//! into it: the run port is constructed on top of a durable journal (no persistence, no run),
//! while a snippet is entirely transient and depends only on the two execution ports; hanging
//! it on the run port would make the experiment channel pay for the durability requirement.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;
use zc_rt::CancelToken;

use super::session_port::PortError;
use crate::tracing::tracer::TraceContext;

/// The JSON shape of one compile diagnostic (the same shape as CreateWorkflow's diagnostics;
/// the port does not import the zod schema).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicWorkflowSnippetDiagnostic {
    pub code: i64,
    pub column: i64,
    pub line: i64,
    pub message: String,
}

/// What [`DynamicWorkflowSnippetPort::eval_snippet`] runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowSnippetEvalRequest {
    /// The snippet source (the scratch facade vocabulary: `files.*`, `git.*`, `log`, plain TS).
    pub code: String,
    /// The working directory of the run (the sandbox child's cwd, the root of world reads).
    pub cwd: String,
    /// The wall clock of the whole snippet (ms). Clamping belongs to the tool layer; the port
    /// runs with the value as given.
    pub timeout_ms: i64,
    pub trace: TraceContext,
}

/// The `error` of a failed evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicWorkflowSnippetEvalError {
    pub code: String,
    pub message: String,
}

/// The structured result of an evaluation. The three shapes exclude each other:
///   - does not compile: `diagnostics` is non-empty and nothing ran;
///   - ran to completion: `artifact` is the script's top-level return value (an `undefined`
///     result is an absent field);
///   - ran and failed: `error` carries a stable error code (timeouts, script throws and cap
///     refusals all take this shape).
///
/// The logs are present in the last two shapes (the narrative before a failure is just as
/// valuable).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum DynamicWorkflowSnippetEvalResult {
    /// `{ kind: "diagnostics", diagnostics }`
    #[serde(rename = "diagnostics")]
    Diagnostics {
        diagnostics: Vec<DynamicWorkflowSnippetDiagnostic>,
    },
    /// `{ kind: "completed", artifact?, logs, logsTruncated }`
    #[serde(rename = "completed")]
    Completed {
        #[serde(default, skip_serializing_if = "Maybe::is_absent")]
        artifact: Maybe<Value>,
        logs: Vec<String>,
        #[serde(rename = "logsTruncated")]
        logs_truncated: bool,
    },
    /// `{ kind: "failed", error, logs, logsTruncated }`
    #[serde(rename = "failed")]
    Failed {
        error: DynamicWorkflowSnippetEvalError,
        logs: Vec<String>,
        #[serde(rename = "logsTruncated")]
        logs_truncated: bool,
    },
}

/// The snippet evaluation boundary.
pub trait DynamicWorkflowSnippetPort: Send + Sync {
    /// Compiles once and runs synchronously until settled (entirely transient: no `dwf_*` rows,
    /// no background task). `DynamicWorkflowSnippetEvalOptions` holds only `signal`, which is
    /// `cancel` here.
    fn eval_snippet(
        &self,
        request: &DynamicWorkflowSnippetEvalRequest,
        cancel: &CancelToken,
    ) -> Result<DynamicWorkflowSnippetEvalResult, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn results_are_tagged_by_kind_and_keep_a_null_artifact() {
        let cases = [
            json!({ "kind": "diagnostics", "diagnostics": [{ "code": 2304, "column": 1, "line": 2, "message": "x" }] }),
            json!({ "kind": "completed", "artifact": null, "logs": ["a"], "logsTruncated": false }),
            json!({ "kind": "completed", "logs": [], "logsTruncated": true }),
            json!({ "kind": "failed", "error": { "code": "timeout", "message": "t" }, "logs": [], "logsTruncated": false }),
        ];
        for value in cases {
            let result: DynamicWorkflowSnippetEvalResult =
                serde_json::from_value(value.clone()).expect("reads");
            assert_eq!(serde_json::to_value(&result).expect("writes"), value);
        }
    }
}
