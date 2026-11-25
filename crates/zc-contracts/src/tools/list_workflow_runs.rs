//! Port of `apps/zcode-cli/packages/contracts/src/tools/list-workflow-runs.ts`: the
//! ListWorkflowRuns tool, which lists the workflow runs of the project (the session's working
//! directory), cross-session history included.
//!
//! Differences from the TypeScript: schema constants and JSON Schema constants are functions.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{Schema, array, boolean, enum_, number, object, preprocess, string};

use super::json_schema::to_tool_json_schema;
use crate::model::index::JsonSchema;

/// The tool name.
pub const LIST_WORKFLOW_RUNS_TOOL_NAME: &str = "ListWorkflowRuns";

/// The lifecycle vocabulary of a run. The literals are the same set as
/// `DynamicWorkflowRunLifecycleStatus` (port side), but declared again here as a zod enum: the
/// schema is the **runtime** validation surface, and a type-only union is useless here. If the
/// two diverge, a legal status passed down by the model is rejected by the tool, so the port side
/// comment points back here.
pub const WORKFLOW_RUN_LIFECYCLE_STATUSES: [&str; 5] =
    ["completed", "errored", "pending", "running", "stopped"];

/// Why a run is `stopped` (the zod face of the port's `DynamicWorkflowRunStopReason`).
pub const WORKFLOW_RUN_STOP_REASONS: [&str; 5] =
    ["user", "model", "provider", "interrupted", "superseded"];

/// The lower bound of `limit`.
pub const LIST_WORKFLOW_RUNS_MIN_LIMIT: i64 = 1;
/// The upper bound of `limit`: runs are a low-cardinality entity, so 50 needs no cursor paging.
pub const LIST_WORKFLOW_RUNS_MAX_LIMIT: i64 = 50;
/// The default `limit`.
pub const LIST_WORKFLOW_RUNS_DEFAULT_LIMIT: i64 = 20;

/// The lifecycle state of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowRunLifecycleStatus {
    /// Completed.
    #[serde(rename = "completed")]
    Completed,
    /// Errored.
    #[serde(rename = "errored")]
    Errored,
    /// Pending.
    #[serde(rename = "pending")]
    Pending,
    /// Running.
    #[serde(rename = "running")]
    Running,
    /// Stopped.
    #[serde(rename = "stopped")]
    Stopped,
}

/// Why a run stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowRunStopReason {
    /// The user stopped it.
    #[serde(rename = "user")]
    User,
    /// The model stopped it.
    #[serde(rename = "model")]
    Model,
    /// The provider stopped it.
    #[serde(rename = "provider")]
    Provider,
    /// The process was interrupted.
    #[serde(rename = "interrupted")]
    Interrupted,
    /// A revision replaced it.
    #[serde(rename = "superseded")]
    Superseded,
}

/// `ListWorkflowRunsInputSchema`. There is deliberately no `cwd` input: the tool always queries
/// the current session's working directory (the model may not scan across projects, which is
/// also what makes `sideEffectScope: "none"` true). `.strict()` turns "one extra cwd" into a
/// visible error.
pub fn list_workflow_runs_input_schema() -> Schema {
    object([
        (
            "limit",
            clamped_limit().describe(&format!(
                "Maximum number of runs to return ({LIST_WORKFLOW_RUNS_MIN_LIMIT}-{LIST_WORKFLOW_RUNS_MAX_LIMIT}, default {LIST_WORKFLOW_RUNS_DEFAULT_LIMIT}). Most recently updated runs come first."
            )),
        ),
        (
            "statuses",
            array(enum_(&WORKFLOW_RUN_LIFECYCLE_STATUSES))
                .optional()
                .describe(
                    "Optional status filter. Omit to see every run in this project. Pass [\"running\", \"pending\"] to see only what is still in flight.",
                ),
        ),
    ])
    .strict()
}

/// The ListWorkflowRuns input (`ListWorkflowRunsInput`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListWorkflowRunsInput {
    /// The page size (clamped to 1..=50, default 20).
    pub limit: i64,
    /// The status filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statuses: Option<Vec<WorkflowRunLifecycleStatus>>,
}

/// `ListWorkflowRunsInputJsonSchema`.
pub fn list_workflow_runs_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&list_workflow_runs_input_schema())
}

/// `WorkflowRunSummarySchema`: the cross-section shared by the list and the detail (the schema
/// face of the port's `DynamicWorkflowRunSummary`).
///
/// One shared bag of fields rather than two independently evolving tables: one run showing a
/// different name or ownership in the list than in the detail is the kind of inconsistency tests
/// hardly catch and that most directly damages trust. The bag lives on the **list** side because
/// the list is the shallowest projection of this cross-section; the detail extends it.
pub fn workflow_run_summary_schema() -> Schema {
    object([
        ("runId", string().min(1)),
        // The cooked display label (name, then the script's first line, then runId, derived on
        // the service side).
        ("label", string()),
        // "name" = a name the user gave; "script" = derived from the script on read (runId as
        // the last fallback).
        ("labelSource", enum_(&["name", "script"])),
        ("status", enum_(&WORKFLOW_RUN_LIFECYCLE_STATUSES)),
        // Present only when status === "stopped".
        ("stopReason", enum_(&WORKFLOW_RUN_STOP_REASONS).optional()),
        // The run this one revises (dwf_run.resumed_from); absent when it is not a revision.
        ("resumedFrom", string().min(1).optional()),
        // The revision that stopped and replaced this run (the settlement of
        // stopped(superseded)); absent when not replaced.
        ("supersededBy", string().min(1).optional()),
        ("ownedByThisSession", boolean()),
        // "This session cannot prove it is still alive"; present only when true. Never a status
        // rewrite.
        ("possiblyInterrupted", boolean().optional()),
        // Epoch ms (the journal's time_created / time_updated).
        ("createdAt", number()),
        ("updatedAt", number()),
    ])
}

/// Where a run's label came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowRunLabelSource {
    /// A name the user gave.
    #[serde(rename = "name")]
    Name,
    /// Derived from the script.
    #[serde(rename = "script")]
    Script,
}

/// `ListWorkflowRunsRunSchema`: the summary plus `spentTokens`, strict.
pub fn list_workflow_runs_run_schema() -> Schema {
    workflow_run_summary_schema()
        .extend([("spentTokens", number())])
        .strict()
}

/// One run of the list (`ListWorkflowRunsRun`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListWorkflowRunsRun {
    /// The run.
    pub run_id: String,
    /// The display label.
    pub label: String,
    /// Where the label came from.
    pub label_source: WorkflowRunLabelSource,
    /// The lifecycle state.
    pub status: WorkflowRunLifecycleStatus,
    /// Why it stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// The run this one revises.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<String>,
    /// The revision that replaced this run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    /// Whether this session owns the run.
    pub owned_by_this_session: bool,
    /// Present (true) when the session cannot prove the run is alive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possibly_interrupted: Option<bool>,
    /// Creation time (epoch ms).
    #[serde(with = "crate::events::session_events::js_number")]
    pub created_at: f64,
    /// Update time (epoch ms).
    #[serde(with = "crate::events::session_events::js_number")]
    pub updated_at: f64,
    /// Tokens spent.
    #[serde(with = "crate::events::session_events::js_number")]
    pub spent_tokens: f64,
}

/// `ListWorkflowRunsOutputSchema`.
pub fn list_workflow_runs_output_schema() -> Schema {
    object([
        ("runs", array(list_workflow_runs_run_schema())),
        // More runs did not fit this page (probed with limit + 1); present only when true.
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The ListWorkflowRuns output (`ListWorkflowRunsOutput`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListWorkflowRunsOutput {
    /// The runs.
    pub runs: Vec<ListWorkflowRunsRun>,
    /// More runs exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `ListWorkflowRunsOutputJsonSchema`.
pub fn list_workflow_runs_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&list_workflow_runs_output_schema())
}

/// `limit` is **clamped**, not rejected: a read-only listing has no reason to turn an
/// out-of-range number into a tool error the model must recover from; the default is 20 and the
/// value is clamped to [1, 50].
///
/// The clamp sits in a preprocess rather than in the handler so that two things hold at once:
/// the JSON Schema is still projected from the inner schema (`type: integer` plus
/// minimum/maximum/default, so the model sees the bounds), and out-of-range runtime values are
/// folded into range. A `Math.min/max` in the handler would be pre-empted by this schema's
/// min/max and never run. Semantic coercion through preprocess is the established convention
/// (task-output's semanticBoolean, bash's timeout).
fn clamped_limit() -> Schema {
    preprocess(
        |value| match value.as_f64() {
            Some(number) if number.is_finite() => {
                let clamped = number
                    .trunc()
                    .max(LIST_WORKFLOW_RUNS_MIN_LIMIT as f64)
                    .min(LIST_WORKFLOW_RUNS_MAX_LIMIT as f64);
                zc_json::number::canonical(clamped)
                    .map(Value::Number)
                    .unwrap_or_else(|| value.clone())
            }
            _ => value.clone(),
        },
        number()
            .int()
            .min(LIST_WORKFLOW_RUNS_MIN_LIMIT)
            .max(LIST_WORKFLOW_RUNS_MAX_LIMIT)
            .default_(LIST_WORKFLOW_RUNS_DEFAULT_LIMIT),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn limit_is_clamped_truncated_and_defaulted() {
        let schema = list_workflow_runs_input_schema();
        let cases = [
            (json!({}), json!({"limit": 20})),
            (json!({"limit": 0}), json!({"limit": 1})),
            (json!({"limit": 500}), json!({"limit": 50})),
            (json!({"limit": 7.9}), json!({"limit": 7})),
            (
                json!({"limit": 3, "statuses": ["running"]}),
                json!({"limit": 3, "statuses": ["running"]}),
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(zc_schema::zod3::parse(&schema, &input).unwrap(), expected);
        }
        assert!(zc_schema::zod3::parse(&schema, &json!({"cwd": "/"})).is_err());
        assert!(zc_schema::zod3::parse(&schema, &json!({"limit": "5"})).is_err());
    }

    #[test]
    fn run_round_trips() {
        let value = json!({
            "runId": "r1", "label": "Lint", "labelSource": "name", "status": "stopped",
            "stopReason": "user", "ownedByThisSession": true, "createdAt": 1, "updatedAt": 2,
            "spentTokens": 300
        });
        let parsed = zc_schema::zod3::parse(&list_workflow_runs_run_schema(), &value).unwrap();
        let run: ListWorkflowRunsRun = serde_json::from_value(parsed).unwrap();
        assert_eq!(serde_json::to_value(&run).unwrap(), value);
    }
}
