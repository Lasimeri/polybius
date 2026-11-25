//! Port of `apps/zcode-cli/packages/contracts/src/tools/workflow-observation-display.ts`: the
//! result card display payloads of the observing workflow tools (GetWorkflowRun /
//! ListWorkflowRuns / EvalWorkflowSnippet / ListSavedWorkflows / ListModels / ResumeWorkflowRun).
//!
//! The bounds match the builder side (core's workflow-observation-display.ts) one for one: a
//! display does not pass the result budget, so text fields and array lengths are bounded before
//! they enter live events and persisted metadata, and the builder marks overflows `truncated`.
//!
//! The payload structs do not hold `kind`; it is the tag of
//! `crate::tools::tool_result_metadata::ToolResultDisplayPayload`. The schemas include it.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, enum_, literal, number, object, string};

use super::create_workflow::{
    CREATE_WORKFLOW_DISPLAY_MAX_DIAGNOSTICS, CreateWorkflowToolResultDisplayDiagnostic,
    create_workflow_tool_result_display_diagnostic_schema,
};
use super::get_workflow_run::{
    GET_WORKFLOW_RUN_ROSTER_LIMITS, GET_WORKFLOW_RUN_SUMMARY_MAX_CHARS, GetWorkflowRunActor,
    GetWorkflowRunHealth, GetWorkflowRunPhase, GetWorkflowRunSubagentLastTool, GetWorkflowRunUsage,
    get_workflow_run_actor_schema, get_workflow_run_health_schema, get_workflow_run_phase_schema,
    get_workflow_run_subagent_last_tool_schema, get_workflow_run_usage_schema,
};
use super::list_workflow_runs::{
    ListWorkflowRunsRun, WORKFLOW_RUN_LIFECYCLE_STATUSES, WORKFLOW_RUN_STOP_REASONS,
    WorkflowRunLifecycleStatus, WorkflowRunStopReason, list_workflow_runs_run_schema,
};
use crate::events::session_events::{js_number, js_number_opt};

/// Most log entries on a card.
pub const WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_ENTRIES: usize = 40;
/// The character bound of one log entry.
pub const WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_CHARS: usize = 1_024;
/// Most actors on a card.
pub const WORKFLOW_OBSERVATION_DISPLAY_MAX_ACTORS: usize = 32;
/// The character bound of a result.
pub const WORKFLOW_OBSERVATION_DISPLAY_MAX_RESULT_CHARS: usize = 4_000;
/// The character bound of free metadata text.
pub const WORKFLOW_OBSERVATION_DISPLAY_MAX_META_CHARS: usize = 2_048;
/// Most runs on a card.
pub const WORKFLOW_OBSERVATION_DISPLAY_MAX_RUNS: usize = 50;
/// Most argument names on a card.
pub const WORKFLOW_OBSERVATION_DISPLAY_MAX_ARGS: usize = 32;
/// Most model rows on the catalog card (the builder slices and marks `truncated`).
pub const WORKFLOW_OBSERVATION_DISPLAY_MAX_MODELS: usize = 100;
/// Most phases on a card, the same as the tool face.
pub const WORKFLOW_OBSERVATION_DISPLAY_MAX_PHASES: usize =
    GET_WORKFLOW_RUN_ROSTER_LIMITS.max_phases;
/// Most subagents on a card, the same as the tool face.
pub const WORKFLOW_OBSERVATION_DISPLAY_MAX_SUBAGENTS: usize =
    GET_WORKFLOW_RUN_ROSTER_LIMITS.max_subagents;

/// The state of a subagent on the card (the same closed set as the tool face; a consuming
/// bundle rejects unknown values, so the two always change together).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DisplaySubagentState {
    /// Idle.
    #[serde(rename = "idle")]
    Idle,
    /// Executing.
    #[serde(rename = "executing")]
    Executing,
    /// Waiting.
    #[serde(rename = "waiting")]
    Waiting,
    /// Parked.
    #[serde(rename = "parked")]
    Parked,
    /// Done.
    #[serde(rename = "done")]
    Done,
    /// Failed.
    #[serde(rename = "failed")]
    Failed,
    /// Unfinished.
    #[serde(rename = "unfinished")]
    Unfinished,
}

/// What a waiting subagent waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DisplayWaitCause {
    /// A slot.
    #[serde(rename = "slot")]
    Slot,
    /// A backoff.
    #[serde(rename = "backoff")]
    Backoff,
}

/// `getWorkflowRunToolResultDisplaySubagentSchema`: one subagent of the card, deliberately a
/// **flat row** (what the current ask does, which turn, the last tool touched).
pub fn get_workflow_run_tool_result_display_subagent_schema() -> Schema {
    object([
        ("siteId", string().min(1)),
        ("ordinal", number().int().nonnegative()),
        (
            "name",
            string()
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_actor_name_length)
                .optional(),
        ),
        (
            "state",
            enum_(&[
                "idle",
                "executing",
                "waiting",
                "parked",
                "done",
                "failed",
                "unfinished",
            ]),
        ),
        (
            "phaseName",
            string()
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_phase_name_length)
                .optional(),
        ),
        // The task summary of the current ask (absent = unknown, never 0).
        (
            "instructionsHead",
            string()
                .max(GET_WORKFLOW_RUN_ROSTER_LIMITS.max_instructions_head_length)
                .optional(),
        ),
        ("startedAt", number().optional()),
        ("turn", number().int().nonnegative().optional()),
        ("toolCalls", number().int().nonnegative().optional()),
        (
            "lastTool",
            get_workflow_run_subagent_last_tool_schema().optional(),
        ),
        // What it waits for (the reason text is not on the card).
        ("waitCause", enum_(&["slot", "backoff"]).optional()),
        ("retryAfterMs", number().nonnegative().optional()),
        ("waitSince", number().optional()),
        ("parkedOn", string().optional()),
        ("stepsSettled", number().int().nonnegative()),
        ("stepsFailed", number().int().nonnegative()),
        ("tokens", number().int().nonnegative()),
        ("lastProgressAt", number().optional()),
    ])
    .strict()
}

/// A subagent row of the GetWorkflowRun card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunToolResultDisplaySubagent {
    /// The site.
    pub site_id: String,
    /// The ordinal.
    pub ordinal: i64,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The state.
    pub state: DisplaySubagentState,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_name: Option<String>,
    /// The current ask's task summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions_head: Option<String>,
    /// When the ask started (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub started_at: Option<f64>,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<i64>,
    /// Tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<i64>,
    /// The last tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tool: Option<GetWorkflowRunSubagentLastTool>,
    /// What it waits for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_cause: Option<DisplayWaitCause>,
    /// How long the backoff still lasts.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub retry_after_ms: Option<f64>,
    /// Waiting since (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub wait_since: Option<f64>,
    /// What it is parked on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parked_on: Option<String>,
    /// Settled steps.
    pub steps_settled: i64,
    /// Failed steps.
    pub steps_failed: i64,
    /// Tokens.
    pub tokens: i64,
    /// The last progress (epoch ms).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub last_progress_at: Option<f64>,
}

/// `getWorkflowRunToolResultDisplayLogEntrySchema`.
pub fn get_workflow_run_tool_result_display_log_entry_schema() -> Schema {
    object([
        ("sequence", number()),
        (
            "message",
            string().max(WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_CHARS),
        ),
        // When the event reached the journal (epoch ms); ages are computed against
        // `generatedAt`. Optional for payloads older than the situation cross-section.
        ("at", number().optional()),
    ])
    .strict()
}

/// A log row of the GetWorkflowRun card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GetWorkflowRunToolResultDisplayLogEntry {
    /// The journal sequence.
    #[serde(with = "js_number")]
    pub sequence: f64,
    /// The message.
    pub message: String,
    /// When it was journaled.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub at: Option<f64>,
}

/// `getWorkflowRunToolResultDisplayErrorSchema`: a structured failure on the card, **only code
/// and message**. The renderer strictly validates every frame against shared's mirror schema;
/// reusing the output's error (with `providerStop`) would make display grow with output and get
/// whole rows rejected.
pub fn get_workflow_run_tool_result_display_error_schema() -> Schema {
    object([("code", string()), ("message", string())]).strict()
}

/// The error of the GetWorkflowRun card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetWorkflowRunToolResultDisplayError {
    /// The code.
    pub code: String,
    /// The message.
    pub message: String,
}

/// `getWorkflowRunToolResultDisplayPayloadSchema`.
pub fn get_workflow_run_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("get_workflow_run")),
        ("runId", string().min(1)),
        ("label", string()),
        ("status", enum_(&WORKFLOW_RUN_LIFECYCLE_STATUSES)),
        ("stopReason", enum_(&WORKFLOW_RUN_STOP_REASONS).optional()),
        ("possiblyInterrupted", boolean().optional()),
        // The situation cross-section, all optional although the builder always fills it:
        // transcripts persisted before it lack the keys, and a strict schema would fail them.
        (
            "summary",
            string().max(GET_WORKFLOW_RUN_SUMMARY_MAX_CHARS).optional(),
        ),
        ("generatedAt", number().optional()),
        ("usage", get_workflow_run_usage_schema()),
        (
            "phases",
            array(get_workflow_run_phase_schema())
                .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_PHASES)
                .optional(),
        ),
        (
            "subagents",
            array(get_workflow_run_tool_result_display_subagent_schema())
                .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_SUBAGENTS)
                .optional(),
        ),
        ("health", get_workflow_run_health_schema().optional()),
        (
            "actors",
            array(get_workflow_run_actor_schema()).max(WORKFLOW_OBSERVATION_DISPLAY_MAX_ACTORS),
        ),
        (
            "logTail",
            array(get_workflow_run_tool_result_display_log_entry_schema())
                .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_ENTRIES),
        ),
        (
            "result",
            string()
                .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_RESULT_CHARS)
                .optional(),
        ),
        (
            "error",
            get_workflow_run_tool_result_display_error_schema().optional(),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The GetWorkflowRun card (`GetWorkflowRunToolResultDisplayPayload`, without `kind`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWorkflowRunToolResultDisplayPayload {
    /// The run.
    pub run_id: String,
    /// The label.
    pub label: String,
    /// The state.
    pub status: WorkflowRunLifecycleStatus,
    /// Why it stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// The session cannot prove the run is alive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possibly_interrupted: Option<bool>,
    /// The situation sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// The snapshot time, the base of every age on the card.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub generated_at: Option<f64>,
    /// Usage.
    pub usage: GetWorkflowRunUsage,
    /// Phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<GetWorkflowRunPhase>>,
    /// Subagents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagents: Option<Vec<GetWorkflowRunToolResultDisplaySubagent>>,
    /// Health.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<GetWorkflowRunHealth>,
    /// Actors.
    pub actors: Vec<GetWorkflowRunActor>,
    /// The log tail.
    pub log_tail: Vec<GetWorkflowRunToolResultDisplayLogEntry>,
    /// The result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<GetWorkflowRunToolResultDisplayError>,
    /// Whether something was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `listWorkflowRunsToolResultDisplayPayloadSchema`: run rows reuse the output schema (limit
/// already capped at 50).
pub fn list_workflow_runs_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("list_workflow_runs")),
        (
            "runs",
            array(list_workflow_runs_run_schema()).max(WORKFLOW_OBSERVATION_DISPLAY_MAX_RUNS),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The ListWorkflowRuns card (without `kind`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListWorkflowRunsToolResultDisplayPayload {
    /// The runs.
    pub runs: Vec<ListWorkflowRunsRun>,
    /// Whether something was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `evalWorkflowSnippetToolResultDisplayPayloadSchema`: diagnostics reuse the create_workflow
/// display diagnostic; logs keep the tail; the response is bounded on its own.
pub fn eval_workflow_snippet_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("eval_workflow_snippet")),
        ("ok", boolean()),
        (
            "diagnostics",
            array(create_workflow_tool_result_display_diagnostic_schema())
                .max(CREATE_WORKFLOW_DISPLAY_MAX_DIAGNOSTICS),
        ),
        (
            "logs",
            array(string().max(WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_CHARS))
                .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_ENTRIES),
        ),
        (
            "response",
            string().max(WORKFLOW_OBSERVATION_DISPLAY_MAX_RESULT_CHARS),
        ),
        ("durationMs", number().int().nonnegative()),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The EvalWorkflowSnippet card (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalWorkflowSnippetToolResultDisplayPayload {
    /// Whether it typechecked and ran.
    pub ok: bool,
    /// Diagnostics.
    pub diagnostics: Vec<CreateWorkflowToolResultDisplayDiagnostic>,
    /// The log tail.
    pub logs: Vec<String>,
    /// The response.
    pub response: String,
    /// The duration.
    pub duration_ms: i64,
    /// Whether something was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `savedWorkflowListToolResultDisplayPayloadSchema`: on the v4 wire output.text is an XML-style
/// projection the UI's JSON probe never hits, so the structured list must use this display
/// channel; argument declarations keep only their names.
pub fn saved_workflow_list_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("saved_workflow_list")),
        (
            "workflows",
            array(
                object([
                    ("name", string().min(1)),
                    (
                        "description",
                        string()
                            .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_META_CHARS)
                            .optional(),
                    ),
                    (
                        "whenToUse",
                        string()
                            .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_META_CHARS)
                            .optional(),
                    ),
                    ("scope", string()),
                    ("path", string().min(1)),
                    (
                        "argNames",
                        array(string()).max(WORKFLOW_OBSERVATION_DISPLAY_MAX_ARGS),
                    ),
                ])
                .strict(),
            )
            .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_RUNS),
        ),
        (
            "invalid",
            array(
                object([
                    ("path", string().min(1)),
                    (
                        "reason",
                        string()
                            .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_CHARS)
                            .optional(),
                    ),
                ])
                .strict(),
            )
            .optional(),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// One saved workflow on the card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedWorkflowListDisplayEntry {
    /// The name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// When to use it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    /// The scope.
    pub scope: String,
    /// The file.
    pub path: String,
    /// Declared argument names.
    pub arg_names: Vec<String>,
}

/// An invalid saved workflow on the card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWorkflowListDisplayInvalid {
    /// The file.
    pub path: String,
    /// Why it is invalid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The ListSavedWorkflows card (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWorkflowListToolResultDisplayPayload {
    /// The workflows.
    pub workflows: Vec<SavedWorkflowListDisplayEntry>,
    /// Invalid files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid: Option<Vec<SavedWorkflowListDisplayInvalid>>,
    /// Whether something was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `listModelsToolResultDisplayPayloadSchema`: the tool output plus `truncated`;
/// providerLabel / disabledReason are free registry text and bounded here.
pub fn list_models_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("list_models")),
        // The session's model (canonical); absent when no catalog row matches.
        ("current", string().optional()),
        (
            "models",
            array(
                object([
                    ("id", string().min(1)),
                    ("providerId", string().min(1)),
                    ("modelId", string().min(1)),
                    (
                        "providerLabel",
                        string()
                            .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_META_CHARS)
                            .optional(),
                    ),
                    ("reasoningLevels", array(string())),
                    ("defaultReasoningLevel", string().optional()),
                    ("contextWindow", number().optional()),
                    (
                        "disabledReason",
                        string()
                            .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_META_CHARS)
                            .optional(),
                    ),
                ])
                .strict(),
            )
            .max(WORKFLOW_OBSERVATION_DISPLAY_MAX_MODELS),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// One model row of the catalog card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListModelsDisplayModel {
    /// The canonical id.
    pub id: String,
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model_id: String,
    /// The provider's label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_label: Option<String>,
    /// Reasoning levels.
    pub reasoning_levels: Vec<String>,
    /// The default reasoning level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_reasoning_level: Option<String>,
    /// The context window.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub context_window: Option<f64>,
    /// Why it is disabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
}

/// The ListModels card (without `kind`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListModelsToolResultDisplayPayload {
    /// The session's model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// The models.
    pub models: Vec<ListModelsDisplayModel>,
    /// Whether something was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// `resumeWorkflowRunToolResultDisplayPayloadSchema`: deliberately minimal `{runId}`; the card
/// says only which run continues in the background.
pub fn resume_workflow_run_tool_result_display_payload_schema() -> Schema {
    object([
        ("kind", literal("resume_workflow_run")),
        ("runId", string().min(1)),
    ])
    .strict()
}

/// The ResumeWorkflowRun card (without `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeWorkflowRunToolResultDisplayPayload {
    /// The run.
    pub run_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn eval_snippet_card_is_bounded_and_strict() {
        let schema = eval_workflow_snippet_tool_result_display_payload_schema();
        let ok = json!({
            "kind": "eval_workflow_snippet", "ok": true, "diagnostics": [],
            "logs": ["a"], "response": "done", "durationMs": 3
        });
        assert!(zc_schema::zod3::parse(&schema, &ok).is_ok());
        let mut long = ok.clone();
        long["logs"] = json!(vec!["x"; WORKFLOW_OBSERVATION_DISPLAY_MAX_LOG_ENTRIES + 1]);
        assert!(zc_schema::zod3::parse(&schema, &long).is_err());
        let mut extra = ok.clone();
        extra["extra"] = json!(1);
        assert!(zc_schema::zod3::parse(&schema, &extra).is_err());
    }

    #[test]
    fn list_models_card_round_trips() {
        let value = json!({
            "current": "p/m",
            "models": [{
                "id": "p/m", "providerId": "p", "modelId": "m",
                "reasoningLevels": ["low", "high"], "contextWindow": 200000
            }],
            "truncated": true
        });
        let card: ListModelsToolResultDisplayPayload =
            serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&card).unwrap(), value);
    }
}
