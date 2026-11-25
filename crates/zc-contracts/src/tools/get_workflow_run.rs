//! Port of `apps/zcode-cli/packages/contracts/src/tools/get-workflow-run.ts`: the GetWorkflowRun
//! tool, the adaptive detail of one workflow run (progress summary, artifacts, failure).
//!
//! The situation cross-section schemas (phases, subagents, health) live in
//! `get_workflow_run_roster.rs` and are re-exported here, as the TypeScript does, to keep the
//! import path. That file has no lane in wave 1: the names used from it are the ones
//! docs/PORTING.md section 3 predicts (`GET_WORKFLOW_RUN_ROSTER_LIMITS` as a struct constant
//! with `max_phases` / `max_subagents` fields, `get_workflow_run_*_schema()` functions and the
//! inferred types), listed in lanes/o4/REQUESTS.md.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{Schema, array, enum_, literal, number, object, record, string};

use super::contract::True;
use super::json_schema::to_tool_json_schema;
use super::list_workflow_runs::{
    WorkflowRunLabelSource, WorkflowRunLifecycleStatus, WorkflowRunStopReason,
    workflow_run_summary_schema,
};
use crate::events::session_events::{js_number, js_number_opt};
use crate::model::index::JsonSchema;

// The roster names used below (`GET_WORKFLOW_RUN_ROSTER_LIMITS`, `GetWorkflowRunPhase`,
// `get_workflow_run_phase_schema`, ...) come in through this re-export.
pub use super::get_workflow_run_roster::*;

/// The tool name.
pub const GET_WORKFLOW_RUN_TOOL_NAME: &str = "GetWorkflowRun";

/// `GetWorkflowRunInputSchema`. snake_case follows TaskOutput's `task_id`: to the model the two
/// keys are run/task ids of one family, and diverging styles only make it guess.
pub fn get_workflow_run_input_schema() -> Schema {
    object([(
        "run_id",
        string().min(1).describe(
            "The workflow run ID to inspect (as returned by CreateWorkflow or ListWorkflowRuns)",
        ),
    )])
    .strict()
}

/// The GetWorkflowRun input (`GetWorkflowRunInput`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetWorkflowRunInput {
    /// The run.
    pub run_id: String,
}

/// `GetWorkflowRunInputJsonSchema`.
pub fn get_workflow_run_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&get_workflow_run_input_schema())
}

/// `GetWorkflowRunUsageSchema`: progress and usage of the run (an observation surface without
/// limits). `nodesObserved` is the **number of persisted node rows** (the sum of three states),
/// never a "total steps": a dynamic workflow has no static total, and `queued` exists only as an
/// event phase.
pub fn get_workflow_run_usage_schema() -> Schema {
    object([
        ("spentTokens", number()),
        ("nodesObserved", number()),
        ("nodesRunning", number()),
        ("nodesCompleted", number()),
        ("nodesFailed", number()),
    ])
    .strict()
}

/// `GetWorkflowRunUsage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunUsage {
    /// Tokens spent.
    #[serde(with = "js_number")]
    pub spent_tokens: f64,
    /// Persisted node rows.
    #[serde(with = "js_number")]
    pub nodes_observed: f64,
    /// Running nodes.
    #[serde(with = "js_number")]
    pub nodes_running: f64,
    /// Completed nodes.
    #[serde(with = "js_number")]
    pub nodes_completed: f64,
    /// Failed nodes.
    #[serde(with = "js_number")]
    pub nodes_failed: f64,
}

/// `GetWorkflowRunActorSchema`: one actor site instance. `persona` is deliberately left out (a
/// whole system prompt is an unbounded field).
pub fn get_workflow_run_actor_schema() -> Schema {
    object([
        ("siteId", string()),
        ("ordinal", number()),
        ("name", string().optional()),
    ])
    .strict()
}

/// `GetWorkflowRunActor`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunActor {
    /// The site.
    pub site_id: String,
    /// The ordinal.
    #[serde(with = "js_number")]
    pub ordinal: f64,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// `GetWorkflowRunLogEntrySchema`: one `log()` narration. `at` is when the event reached the
/// journal; old journals without the column leave it absent and the line has no age prefix
/// (never `Date.now()` at read time, which would mark a week-old narration "just now").
pub fn get_workflow_run_log_entry_schema() -> Schema {
    object([
        ("sequence", number()),
        ("message", string()),
        ("at", number().optional()),
    ])
    .strict()
}

/// `GetWorkflowRunLogEntry`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GetWorkflowRunLogEntry {
    /// The journal sequence.
    #[serde(with = "js_number")]
    pub sequence: f64,
    /// The message.
    pub message: String,
    /// When it was journaled (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub at: Option<f64>,
}

/// `GetWorkflowRunPendingQuestionSchema`: an escalated question waiting for the main agent. The
/// query fallback after a lost escalation notification and the model's only discovery surface.
pub fn get_workflow_run_pending_question_schema() -> Schema {
    object([
        ("qid", string()),
        // The asking actor, `site@ordinal`.
        ("actor", string()),
        // Its human-readable name; absent for anonymous actors.
        ("actorName", string().optional()),
        ("question", string()),
        ("context", string().optional()),
        // When it was asked (epoch ms).
        ("askedAt", number()),
    ])
    .strict()
}

/// `GetWorkflowRunPendingQuestion`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunPendingQuestion {
    /// The question.
    pub qid: String,
    /// The asking actor.
    pub actor: String,
    /// Its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_name: Option<String>,
    /// The question text.
    pub question: String,
    /// Context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// When it was asked.
    #[serde(with = "js_number")]
    pub asked_at: f64,
}

/// The bound of `holes`, the same as the display contract's.
pub const GET_WORKFLOW_RUN_MAX_HOLES: usize = 32;

/// `GetWorkflowRunHoleSchema`: one hole. `waiting` ones wait for the main agent's
/// FillWorkflowHole, `filled` ones were filled.
pub fn get_workflow_run_hole_schema() -> Schema {
    object([
        // The hole's site id (`hole#21b40fca`), the `hole_id` of FillWorkflowHole.
        ("siteId", string()),
        ("ordinal", number()),
        ("name", string()),
        ("type", string()),
        ("state", enum_(&["waiting", "filled"])),
        ("since", number().optional()),
        ("filledAt", number().optional()),
        ("filledBy", string().optional()),
    ])
    .strict()
}

/// The state of a hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GetWorkflowRunHoleState {
    /// Waiting for a body.
    #[serde(rename = "waiting")]
    Waiting,
    /// Filled.
    #[serde(rename = "filled")]
    Filled,
}

/// `GetWorkflowRunHole`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunHole {
    /// The site.
    pub site_id: String,
    /// The ordinal.
    #[serde(with = "js_number")]
    pub ordinal: f64,
    /// The name.
    pub name: String,
    /// The type argument.
    #[serde(rename = "type")]
    pub type_: String,
    /// The state.
    pub state: GetWorkflowRunHoleState,
    /// Arrival (epoch ms), when waiting.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub since: Option<f64>,
    /// Fill time (epoch ms), when filled.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub filled_at: Option<f64>,
    /// The session that filled it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filled_by: Option<String>,
}

/// `GetWorkflowRunArtifactSchema`: one **user-facing artifact** the script published through
/// `artifact.*` (not the run's `result`). Deliberately without `uri`; fields are the latest
/// version's.
pub fn get_workflow_run_artifact_schema() -> Schema {
    object([
        ("id", string()),
        (
            "kind",
            enum_(&["file", "markdown", "chart", "table", "metrics", "board"]),
        ),
        ("title", string().optional()),
        ("version", number()),
        ("contentType", string().optional()),
        ("bytes", number().optional()),
        ("sourcePath", string().optional()),
        ("itemCount", number()),
        ("primary", literal(true).optional()),
    ])
    .strict()
}

/// `GetWorkflowRunArtifact`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunArtifact {
    /// The artifact.
    pub id: String,
    /// Its kind.
    pub kind: crate::events::session_events::WorkflowArtifactKind,
    /// The card title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The latest version.
    #[serde(with = "js_number")]
    pub version: f64,
    /// The MIME type of a content artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// The size of the latest version.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub bytes: Option<f64>,
    /// Where the content came from in the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// Reports a preset board received; 0 for content artifacts.
    #[serde(with = "js_number")]
    pub item_count: f64,
    /// The run's deliverable (at most one), first in the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<True>,
}

/// `GetWorkflowRunErrorSchema`: a structured failure; `code` is the stable discriminator (the
/// model must tell "the process died" from "the script really failed").
pub fn get_workflow_run_error_schema() -> Schema {
    object([
        ("code", string()),
        ("message", string()),
        // Present only when `code === "ProviderStop"`.
        (
            "providerStop",
            object([
                (
                    "kind",
                    enum_(&[
                        "auth",
                        "not_configured",
                        "model_unavailable",
                        "invalid_request",
                        "quota",
                        "other",
                    ]),
                ),
                ("reason", string()),
                ("providerId", string().optional()),
                ("providerLabel", string().optional()),
                ("modelId", string().optional()),
                ("providerCode", string().optional()),
                ("subagent", string().optional()),
                ("subagentName", string().optional()),
                ("phase", string().optional()),
                ("rawMessage", string().optional()),
                ("resetAt", number().optional()),
            ])
            .strict()
            .optional(),
        ),
    ])
    .strict()
}

/// Why a provider stopped a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderStopKind {
    /// Authentication.
    #[serde(rename = "auth")]
    Auth,
    /// Not configured.
    #[serde(rename = "not_configured")]
    NotConfigured,
    /// The model is unavailable.
    #[serde(rename = "model_unavailable")]
    ModelUnavailable,
    /// An invalid request.
    #[serde(rename = "invalid_request")]
    InvalidRequest,
    /// Quota.
    #[serde(rename = "quota")]
    Quota,
    /// Other.
    #[serde(rename = "other")]
    Other,
}

/// The provider stop details of a run error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunProviderStop {
    /// Why.
    pub kind: ProviderStopKind,
    /// The reason text.
    pub reason: String,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    /// The provider's label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_label: Option<String>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// The provider's code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<String>,
    /// The subagent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent: Option<String>,
    /// The subagent's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_name: Option<String>,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// The raw message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_message: Option<String>,
    /// When the quota resets (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub reset_at: Option<f64>,
}

/// `GetWorkflowRunError`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunError {
    /// The stable code.
    pub code: String,
    /// The message.
    pub message: String,
    /// Provider stop details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_stop: Option<GetWorkflowRunProviderStop>,
}

/// The character bound of `summary`: one sentence; beyond it is another report, not a summary.
pub const GET_WORKFLOW_RUN_SUMMARY_MAX_CHARS: usize = 400;

/// `GetWorkflowRunOutputSchema`: the shared run summary extended with the detail.
pub fn get_workflow_run_output_schema() -> Schema {
    workflow_run_summary_schema()
        .extend([
            // One sentence of situation, built deterministically by the handler from the fields
            // below; whole sentences are dropped from the end beyond the bound.
            ("summary", string().max(GET_WORKFLOW_RUN_SUMMARY_MAX_CHARS)),
            // When this snapshot was read (epoch ms): every "how long ago" is computed against
            // it, so the formatter is a pure `(output) => text` function.
            ("generatedAt", number()),
            ("usage", get_workflow_run_usage_schema()),
            // The run's own concurrency cap, present only below the current ceiling.
            ("maxConcurrency", number().int().positive().optional()),
            // The subagent model, canonical, present only when set.
            ("subagentModel", string().optional()),
            // Models the script names: name as written -> canonical form.
            ("modelBindings", record(string(), string()).optional()),
            // The run's script file as the model should see it; the `path` of the next
            // AmendWorkflow.
            ("scriptPath", string().optional()),
            ("actors", array(get_workflow_run_actor_schema())),
            // The tail of `log()` events by sequence; an empty list without log events.
            ("logTail", array(get_workflow_run_log_entry_schema())),
            // The phase table; absent when the script declared no phase and entered none.
            (
                "phases",
                array(get_workflow_run_phase_schema())
                    .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_phases)
                    .optional(),
            ),
            // The subagent roster, always present (zero subagents is an answer).
            (
                "subagents",
                array(get_workflow_run_subagent_schema())
                    .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_subagents),
            ),
            // The roster was cut by the bound; absent otherwise.
            ("subagentsTruncated", literal(true).optional()),
            // Whether the run is still moving; always present.
            ("health", get_workflow_run_health_schema()),
            // The script's top-level return value as text; only on completed runs.
            ("result", string().optional()),
            // Always on errored; on stopped only for provider / interrupted.
            ("error", get_workflow_run_error_schema().optional()),
            // Open escalated questions in asking order; absent when none.
            (
                "pendingQuestions",
                array(get_workflow_run_pending_question_schema()).optional(),
            ),
            // The run's holes; absent when none, bounded at 32.
            (
                "holes",
                array(get_workflow_run_hole_schema())
                    .max(GET_WORKFLOW_RUN_MAX_HOLES)
                    .optional(),
            ),
            // Published user-facing artifacts in first-publication order; absent when none.
            (
                "artifacts",
                array(get_workflow_run_artifact_schema()).optional(),
            ),
        ])
        .strict()
}

/// The GetWorkflowRun output (`GetWorkflowRunOutput`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunOutput {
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
    /// The session cannot prove the run is alive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possibly_interrupted: Option<bool>,
    /// Creation time (epoch ms).
    #[serde(with = "js_number")]
    pub created_at: f64,
    /// Update time (epoch ms).
    #[serde(with = "js_number")]
    pub updated_at: f64,
    /// The situation sentence.
    pub summary: String,
    /// When the snapshot was read (epoch ms).
    #[serde(with = "js_number")]
    pub generated_at: f64,
    /// Progress and usage.
    pub usage: GetWorkflowRunUsage,
    /// The run's own concurrency cap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<i64>,
    /// The subagent model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<String>,
    /// Models the script names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_bindings: Option<Map<String, Value>>,
    /// The script file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    /// The actors.
    pub actors: Vec<GetWorkflowRunActor>,
    /// The log tail.
    pub log_tail: Vec<GetWorkflowRunLogEntry>,
    /// The phase table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<GetWorkflowRunPhase>>,
    /// The subagent roster.
    pub subagents: Vec<GetWorkflowRunSubagent>,
    /// The roster was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagents_truncated: Option<True>,
    /// The run's health.
    pub health: GetWorkflowRunHealth,
    /// The result text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<GetWorkflowRunError>,
    /// Open questions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_questions: Option<Vec<GetWorkflowRunPendingQuestion>>,
    /// The holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<GetWorkflowRunHole>>,
    /// The artifacts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts: Option<Vec<GetWorkflowRunArtifact>>,
}

/// `GetWorkflowRunOutputJsonSchema`.
pub fn get_workflow_run_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&get_workflow_run_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn input_requires_a_run_id() {
        let schema = get_workflow_run_input_schema();
        assert!(zc_schema::zod3::parse(&schema, &json!({"run_id": "r"})).is_ok());
        assert!(zc_schema::zod3::parse(&schema, &json!({"run_id": ""})).is_err());
        assert!(zc_schema::zod3::parse(&schema, &json!({"runId": "r"})).is_err());
    }

    #[test]
    fn error_round_trips_provider_stop() {
        let value = json!({
            "code": "ProviderStop",
            "message": "quota",
            "providerStop": {"kind": "quota", "reason": "out", "resetAt": 1700000000000_i64}
        });
        let parsed = zc_schema::zod3::parse(&get_workflow_run_error_schema(), &value).unwrap();
        let error: GetWorkflowRunError = serde_json::from_value(parsed).unwrap();
        assert_eq!(serde_json::to_value(&error).unwrap(), value);
    }
}
