//! Port of `packages/shared/src/zcode-protocol-v4/workflow-observation-display.ts`: the tool
//! card display payloads of the observing workflow tools (GetWorkflowRun, ListWorkflowRuns,
//! EvalWorkflowSnippet, ListSavedWorkflows, ListModels, ResumeWorkflowRun).
//!
//! A module of its own after the precedent of create-workflow-display (feature-level schemas do
//! not pile up in toolDisplay).
//!
//! Must stay in sync with the `toolResultDisplayPayloadSchema` members of
//! `apps/zcode-cli/packages/contracts/src/tools/workflow-observation-display.ts`: both sides are
//! strict, and when one side lacks something the whole row or display fails validation and the
//! tool card degrades to text (the create_workflow display notes record the same trap). The
//! bound constants match the CLI builder one to one; displays do not go through the result
//! budget.
//!
//! The nested object types (unnamed in the TypeScript) carry the `WorkflowObservation` prefix,
//! because `zcode_protocol_v4::index` glob re-exports this module. Plain `z.number()` fields are
//! `f64`; integer fields are `u64`.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, enum_, literal, number, object, string};

/// The reasons of `stopped`.
pub const WORKFLOW_RUN_STOP_REASONS: [&str; 5] =
    ["user", "model", "provider", "interrupted", "superseded"];

/// The observed run statuses.
pub const WORKFLOW_RUN_OBSERVATION_STATUSES: [&str; 5] =
    ["pending", "running", "completed", "errored", "stopped"];

/// One of [`WORKFLOW_RUN_STOP_REASONS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunStopReason {
    /// `"user"`
    User,
    /// `"model"`
    Model,
    /// `"provider"`
    Provider,
    /// `"interrupted"`
    Interrupted,
    /// `"superseded"`
    Superseded,
}

/// One of [`WORKFLOW_RUN_OBSERVATION_STATUSES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunObservationStatus {
    /// `"pending"`
    Pending,
    /// `"running"`
    Running,
    /// `"completed"`
    Completed,
    /// `"errored"`
    Errored,
    /// `"stopped"`
    Stopped,
}

fn usage_schema() -> Schema {
    object([
        ("spentTokens", number()),
        ("nodesObserved", number()),
        ("nodesRunning", number()),
        ("nodesCompleted", number()),
        ("nodesFailed", number()),
    ])
    .strict()
}

/// The type of `usageSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowObservationUsage {
    /// Tokens spent.
    pub spent_tokens: f64,
    /// Nodes observed.
    pub nodes_observed: f64,
    /// Nodes running.
    pub nodes_running: f64,
    /// Nodes completed.
    pub nodes_completed: f64,
    /// Nodes failed.
    pub nodes_failed: f64,
}

fn actor_schema() -> Schema {
    object([
        ("siteId", string()),
        ("ordinal", number()),
        ("name", string().optional()),
    ])
    .strict()
}

/// The type of `actorSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowObservationActor {
    /// The site id.
    pub site_id: String,
    /// The ordinal at the site.
    pub ordinal: f64,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

// The card payload of the situation section (phases, subagents, health). Synced **field by
// field** with the matching members of getWorkflowRunToolResultDisplayPayloadSchema on the CLI
// side, with closed enum sets of the same vocabulary: both sides are strict, and one missing
// field or one extra enum value fails the whole row or display and degrades the tool card to
// text. The numeric bounds match the CLI constants one to one (32 phases, 64 subagents, 240
// instruction head, 400 summary).
fn workflow_run_phase_view_schema() -> Schema {
    object([
        ("name", string().min(1).max(128)),
        ("state", enum_(&["done", "current", "ahead", "unfinished"])),
        ("rounds", number().int().nonnegative()),
        ("nodesSettled", number().int().nonnegative()),
        ("nodesRunning", number().int().nonnegative()),
        ("enteredAt", number().optional()),
        ("exitedAt", number().optional()),
    ])
    .strict()
}

/// The state of a phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowObservationPhaseState {
    /// `"done"`
    Done,
    /// `"current"`
    Current,
    /// `"ahead"`
    Ahead,
    /// `"unfinished"`
    Unfinished,
}

/// The type of `workflowRunPhaseViewSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowObservationPhaseView {
    /// The phase name.
    pub name: String,
    /// The phase state.
    pub state: WorkflowObservationPhaseState,
    /// Rounds through the phase.
    pub rounds: u64,
    /// Nodes settled.
    pub nodes_settled: u64,
    /// Nodes running.
    pub nodes_running: u64,
    /// When the phase was entered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entered_at: Option<f64>,
    /// When the phase was left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exited_at: Option<f64>,
}

fn workflow_run_last_tool_schema() -> Schema {
    object([
        ("name", string().min(1).max(64)),
        ("target", string().max(120).optional()),
        ("at", number().optional()),
    ])
    .strict()
}

/// The type of `workflowRunLastToolSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowObservationLastTool {
    /// The tool name.
    pub name: String,
    /// The tool target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// When it was called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
}

fn workflow_run_subagent_view_schema() -> Schema {
    object([
        ("siteId", string().min(1)),
        ("ordinal", number().int().nonnegative()),
        ("name", string().max(128).optional()),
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
        ("phaseName", string().max(128).optional()),
        ("instructionsHead", string().max(240).optional()),
        ("startedAt", number().optional()),
        ("turn", number().int().nonnegative().optional()),
        ("toolCalls", number().int().nonnegative().optional()),
        ("lastTool", workflow_run_last_tool_schema().optional()),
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

/// The state of a subagent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowObservationSubagentState {
    /// `"idle"`
    Idle,
    /// `"executing"`
    Executing,
    /// `"waiting"`
    Waiting,
    /// `"parked"`
    Parked,
    /// `"done"`
    Done,
    /// `"failed"`
    Failed,
    /// `"unfinished"`
    Unfinished,
}

/// Why a subagent waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowObservationWaitCause {
    /// `"slot"`
    Slot,
    /// `"backoff"`
    Backoff,
}

/// The type of `workflowRunSubagentViewSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowObservationSubagentView {
    /// The site id.
    pub site_id: String,
    /// The ordinal at the site.
    pub ordinal: u64,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The state.
    pub state: WorkflowObservationSubagentState,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_name: Option<String>,
    /// The head of its instructions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions_head: Option<String>,
    /// When it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<f64>,
    /// The current turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<u64>,
    /// Tool calls so far.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<u64>,
    /// The last tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tool: Option<WorkflowObservationLastTool>,
    /// Why it waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_cause: Option<WorkflowObservationWaitCause>,
    /// The backoff before the retry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<f64>,
    /// Since when it waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_since: Option<f64>,
    /// What it is parked on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parked_on: Option<String>,
    /// Steps settled.
    pub steps_settled: u64,
    /// Steps failed.
    pub steps_failed: u64,
    /// Tokens spent.
    pub tokens: u64,
    /// The last progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_progress_at: Option<f64>,
}

fn workflow_run_health_schema() -> Schema {
    object([
        ("lastProgressAt", number().optional()),
        ("stalledSince", number().optional()),
        (
            "concurrency",
            object([
                ("effective", number().int().nonnegative()),
                ("cap", number().int().positive()),
                ("reason", string().max(240).optional()),
                ("since", number().optional()),
            ])
            .strict()
            .optional(),
        ),
        ("consecutiveFailures", number().int().nonnegative()),
        ("cachedSteps", number().int().nonnegative()),
        ("leftoverRunning", number().int().positive().optional()),
        ("pendingQuestionsKnown", boolean()),
    ])
    .strict()
}

/// The concurrency of a run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowObservationConcurrency {
    /// The effective concurrency.
    pub effective: u64,
    /// The cap.
    pub cap: u64,
    /// Why it is limited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Since when.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<f64>,
}

/// The type of `workflowRunHealthSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowObservationHealth {
    /// The last progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_progress_at: Option<f64>,
    /// Since when the run is stalled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stalled_since: Option<f64>,
    /// The concurrency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<WorkflowObservationConcurrency>,
    /// Consecutive failures.
    pub consecutive_failures: u64,
    /// Cached steps.
    pub cached_steps: u64,
    /// Steps left running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leftover_running: Option<u64>,
    /// Whether pending questions are known.
    pub pending_questions_known: bool,
}

fn diagnostic_schema() -> Schema {
    object([
        ("line", number().int().nonnegative()),
        ("column", number().int().nonnegative()),
        ("code", number().int().nonnegative()),
        ("message", string().min(1).max(2_048)),
    ])
    .strict()
}

/// The type of `diagnosticSchema`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowObservationDiagnostic {
    /// The line.
    pub line: u64,
    /// The column.
    pub column: u64,
    /// The diagnostic code.
    pub code: u64,
    /// The message.
    pub message: String,
}

fn workflow_run_summary_row_schema() -> Schema {
    object([
        ("runId", string().min(1)),
        ("label", string()),
        ("labelSource", enum_(&["name", "script"])),
        ("status", enum_(&WORKFLOW_RUN_OBSERVATION_STATUSES)),
        ("stopReason", enum_(&WORKFLOW_RUN_STOP_REASONS).optional()),
        ("ownedByThisSession", boolean()),
        ("possiblyInterrupted", boolean().optional()),
        ("createdAt", number()),
        ("updatedAt", number()),
        ("spentTokens", number()),
    ])
    .strict()
}

/// Where the label of a run comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowObservationLabelSource {
    /// `"name"`
    Name,
    /// `"script"`
    Script,
}

/// The type of `workflowRunSummaryRowSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowObservationSummaryRow {
    /// The run.
    pub run_id: String,
    /// The label.
    pub label: String,
    /// Where the label comes from.
    pub label_source: WorkflowObservationLabelSource,
    /// The status.
    pub status: WorkflowRunObservationStatus,
    /// Why the run stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// Whether this session owns the run.
    pub owned_by_this_session: bool,
    /// Whether the run was possibly interrupted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possibly_interrupted: Option<bool>,
    /// When the run was created.
    pub created_at: f64,
    /// When the run was updated.
    pub updated_at: f64,
    /// Tokens spent.
    pub spent_tokens: f64,
}

/// The display of GetWorkflowRun.
pub fn tool_call_get_workflow_run_display_schema() -> Schema {
    object([
        ("kind", literal("get_workflow_run")),
        ("runId", string().min(1)),
        ("label", string()),
        ("status", enum_(&WORKFLOW_RUN_OBSERVATION_STATUSES)),
        ("stopReason", enum_(&WORKFLOW_RUN_STOP_REASONS).optional()),
        ("possiblyInterrupted", boolean().optional()),
        // All five parts of the situation section are optional: transcript payloads persisted
        // before the section shipped lack these keys, and this schema is strict; making them
        // required would strip this card from every historical session opened after the
        // upgrade and degrade it to plain text. The builder still fills all of them every time
        // (the same note on the CLI side).
        ("summary", string().max(400).optional()),
        ("generatedAt", number().optional()),
        ("usage", usage_schema()),
        (
            "phases",
            array(workflow_run_phase_view_schema()).max(32).optional(),
        ),
        (
            "subagents",
            array(workflow_run_subagent_view_schema())
                .max(64)
                .optional(),
        ),
        ("health", workflow_run_health_schema().optional()),
        ("actors", array(actor_schema()).max(32)),
        (
            "logTail",
            array(
                object([
                    ("sequence", number()),
                    ("message", string().max(1_024)),
                    // When the event reached the journal (epoch ms); the card's "how long ago"
                    // is computed against generatedAt. Optional: the column does not exist on
                    // payloads from before the situation section, and an old row is read with it
                    // absent instead of being rejected.
                    ("at", number().optional()),
                ])
                .strict(),
            )
            .max(40),
        ),
        ("result", string().max(4_000).optional()),
        (
            "error",
            object([("code", string()), ("message", string())])
                .strict()
                .optional(),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The literal `kind` of [`ToolCallGetWorkflowRunDisplay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCallGetWorkflowRunDisplayKind {
    /// `"get_workflow_run"`
    #[default]
    #[serde(rename = "get_workflow_run")]
    GetWorkflowRun,
}

/// One journal entry of the log tail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowObservationLogEntry {
    /// The journal sequence.
    pub sequence: f64,
    /// The message.
    pub message: String,
    /// When the event reached the journal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
}

/// The error of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowObservationError {
    /// The error code.
    pub code: String,
    /// The message.
    pub message: String,
}

/// The type inferred from [`tool_call_get_workflow_run_display_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallGetWorkflowRunDisplay {
    /// Always `"get_workflow_run"`.
    pub kind: ToolCallGetWorkflowRunDisplayKind,
    /// The run.
    pub run_id: String,
    /// The label.
    pub label: String,
    /// The status.
    pub status: WorkflowRunObservationStatus,
    /// Why the run stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// Whether the run was possibly interrupted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possibly_interrupted: Option<bool>,
    /// The situation summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// When the display was generated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_at: Option<f64>,
    /// The usage.
    pub usage: WorkflowObservationUsage,
    /// The phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<WorkflowObservationPhaseView>>,
    /// The subagents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagents: Option<Vec<WorkflowObservationSubagentView>>,
    /// The health.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<WorkflowObservationHealth>,
    /// The actors.
    pub actors: Vec<WorkflowObservationActor>,
    /// The tail of the journal.
    pub log_tail: Vec<WorkflowObservationLogEntry>,
    /// The result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<WorkflowObservationError>,
    /// Whether the display was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// The display of ListWorkflowRuns.
pub fn tool_call_list_workflow_runs_display_schema() -> Schema {
    object([
        ("kind", literal("list_workflow_runs")),
        ("runs", array(workflow_run_summary_row_schema()).max(50)),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The literal `kind` of [`ToolCallListWorkflowRunsDisplay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCallListWorkflowRunsDisplayKind {
    /// `"list_workflow_runs"`
    #[default]
    #[serde(rename = "list_workflow_runs")]
    ListWorkflowRuns,
}

/// The type inferred from [`tool_call_list_workflow_runs_display_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallListWorkflowRunsDisplay {
    /// Always `"list_workflow_runs"`.
    pub kind: ToolCallListWorkflowRunsDisplayKind,
    /// The runs.
    pub runs: Vec<WorkflowObservationSummaryRow>,
    /// Whether the list was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// The display of EvalWorkflowSnippet.
pub fn tool_call_eval_workflow_snippet_display_schema() -> Schema {
    object([
        ("kind", literal("eval_workflow_snippet")),
        ("ok", boolean()),
        ("diagnostics", array(diagnostic_schema()).max(100)),
        ("logs", array(string().max(1_024)).max(40)),
        ("response", string().max(4_000)),
        ("durationMs", number().int().nonnegative()),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The literal `kind` of [`ToolCallEvalWorkflowSnippetDisplay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCallEvalWorkflowSnippetDisplayKind {
    /// `"eval_workflow_snippet"`
    #[default]
    #[serde(rename = "eval_workflow_snippet")]
    EvalWorkflowSnippet,
}

/// The type inferred from [`tool_call_eval_workflow_snippet_display_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallEvalWorkflowSnippetDisplay {
    /// Always `"eval_workflow_snippet"`.
    pub kind: ToolCallEvalWorkflowSnippetDisplayKind,
    /// Whether the snippet ran.
    pub ok: bool,
    /// The diagnostics.
    pub diagnostics: Vec<WorkflowObservationDiagnostic>,
    /// The logs.
    pub logs: Vec<String>,
    /// The response.
    pub response: String,
    /// How long it ran.
    pub duration_ms: u64,
    /// Whether the display was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// The display of ListSavedWorkflows.
pub fn tool_call_saved_workflow_list_display_schema() -> Schema {
    object([
        ("kind", literal("saved_workflow_list")),
        (
            "workflows",
            array(
                object([
                    ("name", string().min(1)),
                    ("description", string().max(2_048).optional()),
                    ("whenToUse", string().max(2_048).optional()),
                    ("scope", string()),
                    ("path", string().min(1)),
                    ("argNames", array(string()).max(32)),
                ])
                .strict(),
            )
            .max(50),
        ),
        (
            "invalid",
            array(
                object([
                    ("path", string().min(1)),
                    ("reason", string().max(1_024).optional()),
                ])
                .strict(),
            )
            .optional(),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The literal `kind` of [`ToolCallSavedWorkflowListDisplay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCallSavedWorkflowListDisplayKind {
    /// `"saved_workflow_list"`
    #[default]
    #[serde(rename = "saved_workflow_list")]
    SavedWorkflowList,
}

/// One saved workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowObservationSavedWorkflow {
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
    /// The file path.
    pub path: String,
    /// The argument names.
    pub arg_names: Vec<String>,
}

/// A saved workflow file that could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowObservationInvalidWorkflow {
    /// The file path.
    pub path: String,
    /// Why it is invalid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The type inferred from [`tool_call_saved_workflow_list_display_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallSavedWorkflowListDisplay {
    /// Always `"saved_workflow_list"`.
    pub kind: ToolCallSavedWorkflowListDisplayKind,
    /// The workflows.
    pub workflows: Vec<WorkflowObservationSavedWorkflow>,
    /// The invalid files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid: Option<Vec<WorkflowObservationInvalidWorkflow>>,
    /// Whether the list was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

// The catalogue card payload of ListModels. Synced with the members of
// listModelsToolResultDisplayPayloadSchema on the contracts side: both are strict, and a missing
// member strips the whole block and degrades the tool card to `<models>` text. The bounds match
// the CLI constants one to one (100 rows, 2048 characters).
/// The display of ListModels.
pub fn tool_call_list_models_display_schema() -> Schema {
    object([
        ("kind", literal("list_models")),
        ("current", string().optional()),
        (
            "models",
            array(
                object([
                    ("id", string().min(1)),
                    ("providerId", string().min(1)),
                    ("modelId", string().min(1)),
                    ("providerLabel", string().max(2_048).optional()),
                    ("reasoningLevels", array(string())),
                    ("defaultReasoningLevel", string().optional()),
                    ("contextWindow", number().optional()),
                    ("disabledReason", string().max(2_048).optional()),
                ])
                .strict(),
            )
            .max(100),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The literal `kind` of [`ToolCallListModelsDisplay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCallListModelsDisplayKind {
    /// `"list_models"`
    #[default]
    #[serde(rename = "list_models")]
    ListModels,
}

/// One model of the catalogue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowObservationModel {
    /// The picker id.
    pub id: String,
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model_id: String,
    /// The provider label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_label: Option<String>,
    /// The reasoning levels.
    pub reasoning_levels: Vec<String>,
    /// The default reasoning level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_reasoning_level: Option<String>,
    /// The context window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<f64>,
    /// Why the model is disabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
}

/// The type inferred from [`tool_call_list_models_display_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallListModelsDisplay {
    /// Always `"list_models"`.
    pub kind: ToolCallListModelsDisplayKind,
    /// The current model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// The models.
    pub models: Vec<WorkflowObservationModel>,
    /// Whether the list was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

// The result card payload of ResumeWorkflowRun. Synced with the members of
// resumeWorkflowRunToolResultDisplayPayloadSchema on the contracts side: both are strict, and a
// missing member strips the whole block and degrades the tool card to text. The payload is
// deliberately minimal, {runId} (the reasons are in the contracts notes).
/// The display of ResumeWorkflowRun.
pub fn tool_call_resume_workflow_run_display_schema() -> Schema {
    object([
        ("kind", literal("resume_workflow_run")),
        ("runId", string().min(1)),
    ])
    .strict()
}

/// The literal `kind` of [`ToolCallResumeWorkflowRunDisplay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCallResumeWorkflowRunDisplayKind {
    /// `"resume_workflow_run"`
    #[default]
    #[serde(rename = "resume_workflow_run")]
    ResumeWorkflowRun,
}

/// The type inferred from [`tool_call_resume_workflow_run_display_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallResumeWorkflowRunDisplay {
    /// Always `"resume_workflow_run"`.
    pub kind: ToolCallResumeWorkflowRunDisplayKind,
    /// The run.
    pub run_id: String,
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    use super::*;

    fn round_trip<T: Serialize + DeserializeOwned>(schema: &Schema, value: &Value) {
        let parsed = schema.parse(value).expect("valid display");
        let typed: T = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
        assert_eq!(
            zc_json::stringify::to_string(&parsed),
            zc_json::stringify::to_string(value)
        );
    }

    #[test]
    fn every_display_round_trips() {
        round_trip::<ToolCallGetWorkflowRunDisplay>(
            &tool_call_get_workflow_run_display_schema(),
            &json!({
                "kind": "get_workflow_run",
                "runId": "r",
                "label": "L",
                "status": "stopped",
                "stopReason": "superseded",
                "summary": "s",
                "generatedAt": 10,
                "usage": {
                    "spentTokens": 5, "nodesObserved": 1, "nodesRunning": 0,
                    "nodesCompleted": 1, "nodesFailed": 0
                },
                "phases": [{
                    "name": "p", "state": "current", "rounds": 1, "nodesSettled": 0,
                    "nodesRunning": 1, "enteredAt": 2.5
                }],
                "subagents": [{
                    "siteId": "s", "ordinal": 0, "state": "waiting",
                    "lastTool": {"name": "Read", "target": "a.ts", "at": 3},
                    "waitCause": "backoff", "retryAfterMs": 100,
                    "stepsSettled": 0, "stepsFailed": 0, "tokens": 9
                }],
                "health": {
                    "concurrency": {"effective": 2, "cap": 4, "reason": "slots"},
                    "consecutiveFailures": 0, "cachedSteps": 1, "pendingQuestionsKnown": true
                },
                "actors": [{"siteId": "s", "ordinal": 0, "name": "n"}],
                "logTail": [{"sequence": 1, "message": "m", "at": 4}],
                "error": {"code": "E", "message": "boom"}
            }),
        );
        round_trip::<ToolCallListWorkflowRunsDisplay>(
            &tool_call_list_workflow_runs_display_schema(),
            &json!({
                "kind": "list_workflow_runs",
                "runs": [{
                    "runId": "r", "label": "L", "labelSource": "script", "status": "running",
                    "ownedByThisSession": false, "createdAt": 1, "updatedAt": 2,
                    "spentTokens": 3
                }],
                "truncated": true
            }),
        );
        round_trip::<ToolCallEvalWorkflowSnippetDisplay>(
            &tool_call_eval_workflow_snippet_display_schema(),
            &json!({
                "kind": "eval_workflow_snippet", "ok": false,
                "diagnostics": [{"line": 1, "column": 2, "code": 3, "message": "m"}],
                "logs": ["a"], "response": "", "durationMs": 7
            }),
        );
        round_trip::<ToolCallSavedWorkflowListDisplay>(
            &tool_call_saved_workflow_list_display_schema(),
            &json!({
                "kind": "saved_workflow_list",
                "workflows": [{
                    "name": "w", "whenToUse": "x", "scope": "project", "path": "/w.ts",
                    "argNames": ["a"]
                }],
                "invalid": [{"path": "/bad.ts", "reason": "syntax"}]
            }),
        );
        round_trip::<ToolCallListModelsDisplay>(
            &tool_call_list_models_display_schema(),
            &json!({
                "kind": "list_models", "current": "p/m",
                "models": [{
                    "id": "p/m", "providerId": "p", "modelId": "m",
                    "reasoningLevels": ["low", "high"], "contextWindow": 200000
                }]
            }),
        );
        round_trip::<ToolCallResumeWorkflowRunDisplay>(
            &tool_call_resume_workflow_run_display_schema(),
            &json!({"kind": "resume_workflow_run", "runId": "r"}),
        );
    }

    #[test]
    fn rejects_unknown_enum_values_and_extra_keys() {
        let schema = tool_call_list_workflow_runs_display_schema();
        let row = |status: &str| {
            json!({
                "kind": "list_workflow_runs",
                "runs": [{
                    "runId": "r", "label": "L", "labelSource": "name", "status": status,
                    "ownedByThisSession": true, "createdAt": 1, "updatedAt": 2, "spentTokens": 3
                }]
            })
        };
        assert!(schema.safe_parse(&row("errored")).success);
        assert!(!schema.safe_parse(&row("paused")).success);
        assert!(
            !tool_call_resume_workflow_run_display_schema()
                .safe_parse(&json!({"kind": "resume_workflow_run", "runId": "r", "x": 1}))
                .success
        );
    }
}
