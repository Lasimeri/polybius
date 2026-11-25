//! Port of `packages/shared/src/zcode-protocol-v4/delta.ts`: `ConversationDelta`, the snapshot
//! increments and the live-only notifications of plugin UIs. The operation set is closed
//! (10-protocol-spec section 4.5): no row.inserted (insertion in the middle), no row.moved, no
//! field-level JSON patch; any structural change this model cannot express makes the server send
//! a snapshot resync, deliberately shrinking the client error surface.
//!
//! The only exception is the last two `workflowRun.*`: `workflowRuns` is a high-frequency state
//! key, and key-level whole replacement makes every engine event resend the whole table (O(N)
//! bytes per event, O(N^2) per run). They open an increment door **only** for that one key, by
//! (runId, siteId, ordinal), and the semantics stay "whole replacement inside the key, just two
//! levels deeper": header keys are replaced whole, entries are replaced whole, there is no
//! field-level deep merge anywhere. The rules are in workflow-runs-delta.ts.
//!
//! Differences from the TypeScript:
//! - Each delta member is a struct carrying its literal `op` (`RowAppendedDelta`, ...,
//!   `WorkflowRunUpdatedDelta`, `WorkflowRunRemovedDelta`), and [`ConversationDelta`] dispatches
//!   on `op` (every member boxed). The `Extract<...>` unions are [`PluginUiResourceDelta`] and
//!   [`PluginUiInstanceDelta`]; `PluginUiAppToolCallDelta` and the two workflow deltas are the
//!   structs themselves.
//! - `WorkflowRunHeader` (`workflowRunSchema.omit({ actors, nodes })`) and its `.partial()`
//!   patch are written-out structs; `WorkflowRunHeaderKey` is an enum of the header keys in shape
//!   order.
//! - `x.nullable().optional()` keys of the state patch are `zc_json::Maybe`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::maybe::Maybe;
use zc_schema::schema::{Schema, array, boolean, literal, number, object, record, string, unknown};

use crate::mcp_apps::instance::{McpAppInstance, mcp_app_instance_schema};
use crate::zcode_protocol_v4::core::{StreamablePath, streamable_path_schema};
use crate::zcode_protocol_v4::rows::{ConversationRow, conversation_row_schema};
use crate::zcode_protocol_v4::snapshot::{
    BackgroundWorkSummary, CommandStateSummary, GoalState, InputRouting, PendingInteraction,
    PlanState, QueueState, RuntimeInitialization, SessionActionAvailability, SessionConfigState,
    SessionControl, SessionMetaState, SessionModelTransition, SessionUsageState,
    SharedContextImportState, SubagentProjectionState, WorkspaceHookAdmissionSnapshotState,
    background_work_summary_schema, command_state_summary_schema, goal_state_schema,
    input_routing_schema, pending_interaction_schema, plan_state_schema, queue_state_schema,
    runtime_initialization_schema, session_action_availability_schema, session_config_state_schema,
    session_control_schema, session_meta_state_schema, session_model_transition_schema,
    session_usage_state_schema, shared_context_import_state_schema,
    subagent_projection_state_schema, workspace_hook_admission_state_schema,
};
use crate::zcode_protocol_v4::workflow_artifacts::WorkflowRunArtifactSummary;
use crate::zcode_protocol_v4::workflow_runs::{
    WORKFLOW_RUNS_LIMITS, WorkflowRunActor, WorkflowRunConcurrency, WorkflowRunHole,
    WorkflowRunNode, WorkflowRunPendingQuestion, WorkflowRunPhase, WorkflowRunReport,
    WorkflowRunStatus, WorkflowRunStopReason, WorkflowRunUnlistedPhase, WorkflowRunUsage,
    WorkflowRunsState, workflow_run_actor_schema, workflow_run_node_schema, workflow_run_schema,
    workflow_runs_state_schema,
};
use crate::zcode_task_types_core::{literal_tag, tagged_union};

/// The state patch (`statePatchSchema`): key-level whole replacement (Object.assign) over a
/// closed key set. Never a deep merge inside a key.
pub fn state_patch_schema() -> Schema {
    object([
        (
            "runtimeInitialization",
            runtime_initialization_schema().optional(),
        ),
        ("revision", number().optional()),
        ("control", session_control_schema().optional()),
        (
            "sharedContextImport",
            shared_context_import_state_schema().optional(),
        ),
        (
            "availability",
            session_action_availability_schema().optional(),
        ),
        ("inputRouting", input_routing_schema().optional()),
        ("meta", session_meta_state_schema().optional()),
        ("config", session_config_state_schema().optional()),
        (
            "modelTransition",
            session_model_transition_schema().nullable().optional(),
        ),
        ("usage", session_usage_state_schema().optional()),
        ("queue", queue_state_schema().optional()),
        (
            "pendingInteractions",
            array(pending_interaction_schema()).optional(),
        ),
        (
            "pendingCommands",
            array(command_state_summary_schema()).optional(),
        ),
        (
            "backgroundWorks",
            array(background_work_summary_schema()).optional(),
        ),
        ("subagents", subagent_projection_state_schema().optional()),
        // The live run state of workflow runs. The container itself is not strict, so an old
        // desktop receiving this new key just **strips one key** and keeps every other key of
        // the patch; that is why it needs no version skew defence.
        ("workflowRuns", workflow_runs_state_schema().optional()),
        ("goal", goal_state_schema().nullable().optional()),
        ("plan", plan_state_schema().nullable().optional()),
        // Soft gate: null = pending cleared (the hint bar disappears); an object = an update of
        // the awaiting-review state.
        (
            "workspaceHookAdmission",
            workspace_hook_admission_state_schema()
                .nullable()
                .optional(),
        ),
    ])
}

/// The type inferred from [`state_patch_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatePatch {
    /// The runtime initialization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_initialization: Option<RuntimeInitialization>,
    /// The revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    /// The session control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control: Option<SessionControl>,
    /// The shared import marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_context_import: Option<SharedContextImportState>,
    /// The action availability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability: Option<SessionActionAvailability>,
    /// The input routing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_routing: Option<InputRouting>,
    /// The session meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<SessionMetaState>,
    /// The session configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<SessionConfigState>,
    /// The model transition.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub model_transition: Maybe<SessionModelTransition>,
    /// The usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<SessionUsageState>,
    /// The queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue: Option<QueueState>,
    /// The pending interactions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_interactions: Option<Vec<PendingInteraction>>,
    /// The pending commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_commands: Option<Vec<CommandStateSummary>>,
    /// The background works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_works: Option<Vec<BackgroundWorkSummary>>,
    /// The subagent projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagents: Option<SubagentProjectionState>,
    /// The workflow runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_runs: Option<WorkflowRunsState>,
    /// The goal.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub goal: Maybe<GoalState>,
    /// The plan.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub plan: Maybe<PlanState>,
    /// The soft gate state.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub workspace_hook_admission: Maybe<WorkspaceHookAdmissionSnapshotState>,
}

/// A subscriber of a plugin UI resource (`pluginUiResourceSubscriberSchema`).
pub fn plugin_ui_resource_subscriber_schema() -> Schema {
    object([
        ("scopeId", string()),
        ("generation", number().int().nonnegative()),
        ("instance", mcp_app_instance_schema()),
    ])
    .strict()
}

/// The type inferred from [`plugin_ui_resource_subscriber_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiResourceSubscriber {
    /// The scope.
    pub scope_id: String,
    /// The generation.
    pub generation: u64,
    /// The sandbox instance.
    pub instance: McpAppInstance,
}

/// The **header** of a run (`workflowRunHeaderSchema`) = `workflowRunSchema` minus the two
/// tables actors / nodes that sync by instance increments.
///
/// Derived with `.omit` instead of copying a field list by hand: the permanent subscription
/// failure of 2026-09-04 was the result of "two places each writing a run vocabulary". Small
/// collections (reports / artifacts / phases / pendingQuestions ...) stay in the header and are
/// replaced whole; their bounds are all a few dozen entries, and another increment syntax for
/// them would only be one more thing to get wrong.
pub fn workflow_run_header_schema() -> Schema {
    workflow_run_schema().omit(&["actors", "nodes"])
}

/// The type inferred from [`workflow_run_header_schema`]: [`WorkflowRunState`] without
/// `actors` / `nodes` (field meanings are documented there).
///
/// [`WorkflowRunState`]: crate::zcode_protocol_v4::workflow_runs::WorkflowRunState
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunHeader {
    /// The run id.
    pub run_id: String,
    /// The starting tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The status.
    pub status: WorkflowRunStatus,
    /// The stop reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// The run this run revises.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<String>,
    /// The revision that replaced this run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    /// The usage.
    pub usage: WorkflowRunUsage,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Resumable (only `true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumable: Option<bool>,
    /// The result preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_preview: Option<String>,
    /// The reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reports: Option<Vec<WorkflowRunReport>>,
    /// The pending questions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_questions: Option<Vec<WorkflowRunPendingQuestion>>,
    /// The concurrency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<WorkflowRunConcurrency>,
    /// The default concurrency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency_ceiling: Option<u64>,
    /// The subagent model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<String>,
    /// The artifacts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts: Option<Vec<WorkflowRunArtifactSummary>>,
    /// The entered phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<WorkflowRunPhase>>,
    /// The current phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_phase: Option<String>,
    /// The declared phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_names: Option<Vec<String>>,
    /// The "running at the same time" table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_alongside: Option<Vec<Vec<u64>>>,
    /// The open holes among the declared phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_holes: Option<Vec<u64>>,
    /// The holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<WorkflowRunHole>>,
    /// The off-table counts per birth phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlisted_by_phase: Option<Vec<WorkflowRunUnlistedPhase>>,
    /// Bounds were hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// The last reduced journal sequence.
    pub last_event_sequence: u64,
}

/// A partial update of the header (`workflowRunHeaderPatchSchema`): present keys are replaced
/// whole, absent keys stay as they are (never a deep merge).
pub fn workflow_run_header_patch_schema() -> Schema {
    workflow_run_header_schema().partial()
}

/// The type inferred from [`workflow_run_header_patch_schema`]: every header key optional.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunHeaderPatch {
    /// The run id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// The starting tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<WorkflowRunStatus>,
    /// The stop reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// The run this run revises.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<String>,
    /// The revision that replaced this run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    /// The usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<WorkflowRunUsage>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Resumable (only `true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumable: Option<bool>,
    /// The result preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_preview: Option<String>,
    /// The reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reports: Option<Vec<WorkflowRunReport>>,
    /// The pending questions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_questions: Option<Vec<WorkflowRunPendingQuestion>>,
    /// The concurrency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<WorkflowRunConcurrency>,
    /// The default concurrency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency_ceiling: Option<u64>,
    /// The subagent model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<String>,
    /// The artifacts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts: Option<Vec<WorkflowRunArtifactSummary>>,
    /// The entered phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<WorkflowRunPhase>>,
    /// The current phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_phase: Option<String>,
    /// The declared phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_names: Option<Vec<String>>,
    /// The "running at the same time" table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_alongside: Option<Vec<Vec<u64>>>,
    /// The open holes among the declared phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_holes: Option<Vec<u64>>,
    /// The holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<WorkflowRunHole>>,
    /// The off-table counts per birth phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlisted_by_phase: Option<Vec<WorkflowRunUnlistedPhase>>,
    /// Bounds were hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// The last reduced journal sequence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_event_sequence: Option<u64>,
}

/// A header key that became **absent** (`workflowRunHeaderKeySchema`). "Zero entries means the
/// key is absent" is the protocol convention of reports / pendingQuestions and others, so an
/// increment must be able to say it.
pub fn workflow_run_header_key_schema() -> Schema {
    workflow_run_header_schema().keyof()
}

/// The type inferred from [`workflow_run_header_key_schema`], in shape order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowRunHeaderKey {
    /// `runId`.
    RunId,
    /// `toolCallId`.
    ToolCallId,
    /// `status`.
    Status,
    /// `stopReason`.
    StopReason,
    /// `resumedFrom`.
    ResumedFrom,
    /// `supersededBy`.
    SupersededBy,
    /// `usage`.
    Usage,
    /// `error`.
    Error,
    /// `resumable`.
    Resumable,
    /// `resultPreview`.
    ResultPreview,
    /// `reports`.
    Reports,
    /// `pendingQuestions`.
    PendingQuestions,
    /// `concurrency`.
    Concurrency,
    /// `concurrencyCeiling`.
    ConcurrencyCeiling,
    /// `subagentModel`.
    SubagentModel,
    /// `artifacts`.
    Artifacts,
    /// `phases`.
    Phases,
    /// `currentPhase`.
    CurrentPhase,
    /// `phaseNames`.
    PhaseNames,
    /// `phaseAlongside`.
    PhaseAlongside,
    /// `phaseHoles`.
    PhaseHoles,
    /// `holes`.
    Holes,
    /// `unlistedByPhase`.
    UnlistedByPhase,
    /// `truncated`.
    Truncated,
    /// `lastEventSequence`.
    LastEventSequence,
}

impl WorkflowRunHeaderKey {
    /// Every header key, in shape order (`workflowRunHeaderKeySchema.options`).
    pub const ALL: [WorkflowRunHeaderKey; 25] = [
        WorkflowRunHeaderKey::RunId,
        WorkflowRunHeaderKey::ToolCallId,
        WorkflowRunHeaderKey::Status,
        WorkflowRunHeaderKey::StopReason,
        WorkflowRunHeaderKey::ResumedFrom,
        WorkflowRunHeaderKey::SupersededBy,
        WorkflowRunHeaderKey::Usage,
        WorkflowRunHeaderKey::Error,
        WorkflowRunHeaderKey::Resumable,
        WorkflowRunHeaderKey::ResultPreview,
        WorkflowRunHeaderKey::Reports,
        WorkflowRunHeaderKey::PendingQuestions,
        WorkflowRunHeaderKey::Concurrency,
        WorkflowRunHeaderKey::ConcurrencyCeiling,
        WorkflowRunHeaderKey::SubagentModel,
        WorkflowRunHeaderKey::Artifacts,
        WorkflowRunHeaderKey::Phases,
        WorkflowRunHeaderKey::CurrentPhase,
        WorkflowRunHeaderKey::PhaseNames,
        WorkflowRunHeaderKey::PhaseAlongside,
        WorkflowRunHeaderKey::PhaseHoles,
        WorkflowRunHeaderKey::Holes,
        WorkflowRunHeaderKey::UnlistedByPhase,
        WorkflowRunHeaderKey::Truncated,
        WorkflowRunHeaderKey::LastEventSequence,
    ];
}

/// The **identity** of an evicted entry (the dedupe key both tables share,
/// `workflowRunEntryRefSchema`). `.pick`ed from the actor schema rather than written by hand:
/// the bounds of these two fields must be defined in one place only, for exactly the same reason
/// as the `.omit` of `workflowRunHeaderSchema`.
///
/// Deliberately **identity only**: all an eviction has to say is "this one left"; carrying the
/// entry would only make consumers take it for an upsert.
pub fn workflow_run_entry_ref_schema() -> Schema {
    workflow_run_actor_schema().pick(&["siteId", "ordinal"])
}

/// The type inferred from [`workflow_run_entry_ref_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunEntryRef {
    /// The site id.
    pub site_id: String,
    /// The ordinal.
    pub ordinal: u64,
}

fn shape_field(schema: &Schema, key: &str) -> Schema {
    schema
        .shape()
        .and_then(|shape| shape.iter().find(|(name, _)| name == key))
        .map(|(_, field)| field.clone())
        .expect("the workflow run schemas are objects with this field")
}

fn subscribers() -> Schema {
    array(plugin_ui_resource_subscriber_schema())
}

/// The conversation delta (`conversationDeltaSchema`).
pub fn conversation_delta_schema() -> Schema {
    let run_id = shape_field(&workflow_run_schema(), "runId");
    let revision = shape_field(&workflow_runs_state_schema(), "revision");
    zc_schema::discriminated_union(
        "op",
        vec![
            // Append at the tail (99%).
            object([
                ("op", literal("row.appended")),
                ("row", conversation_row_schema()),
            ]),
            // Replace a whole row by rowId (state machine transitions).
            object([
                ("op", literal("row.upserted")),
                ("row", conversation_row_schema()),
            ]),
            // Remove this row and everything after it (edit / retry branches). Acts on every
            // row of the client's loaded set with rowId >= fromRowId.
            object([("op", literal("row.removed")), ("fromRowId", number())]),
            // Streaming text append. Only allowed on rows in a streaming state (the server
            // guarantees it, the client may assert it).
            object([
                ("op", literal("row.delta")),
                ("rowId", number()),
                ("path", streamable_path_schema()),
                ("append", string()),
            ]),
            object([
                ("op", literal("state.updated")),
                ("patch", state_patch_schema()),
            ]),
            // MCP resource notifications plugin UIs subscribed to. Live-only: they do not change
            // the snapshot (apply is a no-op) and never enter cold restore; the renderer
            // dispatches them to the sandbox instances by subscribers.
            object([
                ("op", literal("pluginUi.resourceUpdated")),
                ("pluginId", string()),
                ("serverName", string()),
                ("uri", string()),
                ("subscribers", subscribers()),
            ]),
            object([
                ("op", literal("pluginUi.resourceListChanged")),
                ("pluginId", string()),
                ("serverName", string()),
                ("subscribers", subscribers()),
            ]),
            object([
                ("op", literal("pluginUi.instanceClosed")),
                ("pluginId", string()),
                ("serverName", string()),
                ("subscribers", subscribers()),
            ]),
            // The "instance mailbox" of App-Provided Tools: a page tool call started by the
            // model, delivered live-only to the single instance (exactly one subscriber); after
            // the renderer claims it the page runs tools/call and the result returns through
            // mcp/uiResolveAppToolCall. Does not change the snapshot, never enters cold restore.
            object([
                ("op", literal("pluginUi.appToolCall")),
                ("activity", boolean().optional()),
                ("cancelled", boolean().optional()),
                ("pluginId", string()),
                ("serverName", string()),
                ("subscribers", subscribers()),
                ("callId", string()),
                ("toolName", string()),
                ("arguments", record(string(), unknown())),
            ]),
            // A key-level increment of one dwf run. `revision` is the `workflowRuns.revision`
            // **after** this change (absolute); one engine event produces at most one such op
            // (node phases, derived actor statuses, usage and water mark land together,
            // atomically).
            //
            // The six payloads each have their meaning: `run` replaces keys whole, `cleared` says
            // which keys became absent, `removedActors` / `removedNodes` delete entries by
            // (siteId, ordinal), `actors` / `nodes` upsert whole entries by the same key. The
            // bounds of the four tables equal the state key's: an increment must not be able to
            // assemble an illegal state.
            //
            // **The apply order is header -> deletions -> upserts**, written here and in the field
            // order: one key deleted and added again in one op (an overflowed run clearing its
            // tables on resume, or an evicted entry coming back) must land at the table tail to
            // match applying two ops in sequence.
            object([
                ("op", literal("workflowRun.updated")),
                ("runId", run_id.clone()),
                ("revision", revision.clone()),
                ("run", workflow_run_header_patch_schema().optional()),
                (
                    "cleared",
                    array(workflow_run_header_key_schema())
                        .max(WorkflowRunHeaderKey::ALL.len())
                        .optional(),
                ),
                (
                    "removedActors",
                    array(workflow_run_entry_ref_schema())
                        .max(WORKFLOW_RUNS_LIMITS.max_actors)
                        .optional(),
                ),
                (
                    "removedNodes",
                    array(workflow_run_entry_ref_schema())
                        .max(WORKFLOW_RUNS_LIMITS.max_nodes)
                        .optional(),
                ),
                (
                    "actors",
                    array(workflow_run_actor_schema())
                        .max(WORKFLOW_RUNS_LIMITS.max_actors)
                        .optional(),
                ),
                (
                    "nodes",
                    array(workflow_run_node_schema())
                        .max(WORKFLOW_RUNS_LIMITS.max_nodes)
                        .optional(),
                ),
            ]),
            // This run was evicted by the producer (only the producer evicts, and it must say
            // so: the client never applies a bound on its own).
            object([
                ("op", literal("workflowRun.removed")),
                ("runId", run_id),
                ("revision", revision),
            ]),
        ],
    )
}

literal_tag!(
    /// `op: "row.appended"`.
    RowAppendedOp => "row.appended"
);
literal_tag!(
    /// `op: "row.upserted"`.
    RowUpsertedOp => "row.upserted"
);
literal_tag!(
    /// `op: "row.removed"`.
    RowRemovedOp => "row.removed"
);
literal_tag!(
    /// `op: "row.delta"`.
    RowDeltaOp => "row.delta"
);
literal_tag!(
    /// `op: "state.updated"`.
    StateUpdatedOp => "state.updated"
);
literal_tag!(
    /// `op: "pluginUi.resourceUpdated"`.
    PluginUiResourceUpdatedOp => "pluginUi.resourceUpdated"
);
literal_tag!(
    /// `op: "pluginUi.resourceListChanged"`.
    PluginUiResourceListChangedOp => "pluginUi.resourceListChanged"
);
literal_tag!(
    /// `op: "pluginUi.instanceClosed"`.
    PluginUiInstanceClosedOp => "pluginUi.instanceClosed"
);
literal_tag!(
    /// `op: "pluginUi.appToolCall"`.
    PluginUiAppToolCallOp => "pluginUi.appToolCall"
);
literal_tag!(
    /// `op: "workflowRun.updated"`.
    WorkflowRunUpdatedOp => "workflowRun.updated"
);
literal_tag!(
    /// `op: "workflowRun.removed"`.
    WorkflowRunRemovedOp => "workflowRun.removed"
);

/// `row.appended`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RowAppendedDelta {
    /// The op.
    pub op: RowAppendedOp,
    /// The row.
    pub row: ConversationRow,
}

/// `row.upserted`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RowUpsertedDelta {
    /// The op.
    pub op: RowUpsertedOp,
    /// The row.
    pub row: ConversationRow,
}

/// `row.removed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowRemovedDelta {
    /// The op.
    pub op: RowRemovedOp,
    /// The first removed row.
    pub from_row_id: u64,
}

/// `row.delta`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowDeltaDelta {
    /// The op.
    pub op: RowDeltaOp,
    /// The row.
    pub row_id: u64,
    /// The streamable field.
    pub path: StreamablePath,
    /// The appended text.
    pub append: String,
}

/// `state.updated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateUpdatedDelta {
    /// The op.
    pub op: StateUpdatedOp,
    /// The patch.
    pub patch: StatePatch,
}

/// `pluginUi.resourceUpdated`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiResourceUpdatedDelta {
    /// The op.
    pub op: PluginUiResourceUpdatedOp,
    /// The plugin.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The resource.
    pub uri: String,
    /// The subscribers.
    pub subscribers: Vec<PluginUiResourceSubscriber>,
}

/// `pluginUi.resourceListChanged`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiResourceListChangedDelta {
    /// The op.
    pub op: PluginUiResourceListChangedOp,
    /// The plugin.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The subscribers.
    pub subscribers: Vec<PluginUiResourceSubscriber>,
}

/// `pluginUi.instanceClosed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiInstanceClosedDelta {
    /// The op.
    pub op: PluginUiInstanceClosedOp,
    /// The plugin.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The subscribers.
    pub subscribers: Vec<PluginUiResourceSubscriber>,
}

/// `pluginUi.appToolCall` (`PluginUiAppToolCallDelta`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiAppToolCallDelta {
    /// The op.
    pub op: PluginUiAppToolCallOp,
    /// An activity signal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<bool>,
    /// The call was cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<bool>,
    /// The plugin.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The subscribers (exactly one).
    pub subscribers: Vec<PluginUiResourceSubscriber>,
    /// The call.
    pub call_id: String,
    /// The tool.
    pub tool_name: String,
    /// The arguments.
    pub arguments: Map<String, Value>,
}

/// `workflowRun.updated` (`WorkflowRunUpdatedDelta`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunUpdatedDelta {
    /// The op.
    pub op: WorkflowRunUpdatedOp,
    /// The run.
    pub run_id: String,
    /// `workflowRuns.revision` after this change.
    pub revision: u64,
    /// Header keys replaced whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<WorkflowRunHeaderPatch>,
    /// Header keys that became absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleared: Option<Vec<WorkflowRunHeaderKey>>,
    /// Actors removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_actors: Option<Vec<WorkflowRunEntryRef>>,
    /// Nodes removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_nodes: Option<Vec<WorkflowRunEntryRef>>,
    /// Actors upserted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actors: Option<Vec<WorkflowRunActor>>,
    /// Nodes upserted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodes: Option<Vec<WorkflowRunNode>>,
}

/// `workflowRun.removed` (`WorkflowRunRemovedDelta`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunRemovedDelta {
    /// The op.
    pub op: WorkflowRunRemovedOp,
    /// The run.
    pub run_id: String,
    /// `workflowRuns.revision` after this change.
    pub revision: u64,
}

tagged_union! {
    /// The type inferred from [`conversation_delta_schema`] (`ConversationDelta`).
    pub enum ConversationDelta("op") {
        /// `row.appended`.
        RowAppended(Box<RowAppendedDelta>) = "row.appended",
        /// `row.upserted`.
        RowUpserted(Box<RowUpsertedDelta>) = "row.upserted",
        /// `row.removed`.
        RowRemoved(Box<RowRemovedDelta>) = "row.removed",
        /// `row.delta`.
        RowDelta(Box<RowDeltaDelta>) = "row.delta",
        /// `state.updated`.
        StateUpdated(Box<StateUpdatedDelta>) = "state.updated",
        /// `pluginUi.resourceUpdated`.
        PluginUiResourceUpdated(Box<PluginUiResourceUpdatedDelta>) = "pluginUi.resourceUpdated",
        /// `pluginUi.resourceListChanged`.
        PluginUiResourceListChanged(Box<PluginUiResourceListChangedDelta>) =
            "pluginUi.resourceListChanged",
        /// `pluginUi.instanceClosed`.
        PluginUiInstanceClosed(Box<PluginUiInstanceClosedDelta>) = "pluginUi.instanceClosed",
        /// `pluginUi.appToolCall`.
        PluginUiAppToolCall(Box<PluginUiAppToolCallDelta>) = "pluginUi.appToolCall",
        /// `workflowRun.updated`.
        WorkflowRunUpdated(Box<WorkflowRunUpdatedDelta>) = "workflowRun.updated",
        /// `workflowRun.removed`.
        WorkflowRunRemoved(Box<WorkflowRunRemovedDelta>) = "workflowRun.removed",
    }
}

tagged_union! {
    /// The resource notifications of plugin UIs (`PluginUiResourceDelta`).
    pub enum PluginUiResourceDelta("op") {
        /// `pluginUi.resourceUpdated`.
        ResourceUpdated(PluginUiResourceUpdatedDelta) = "pluginUi.resourceUpdated",
        /// `pluginUi.resourceListChanged`.
        ResourceListChanged(PluginUiResourceListChangedDelta) = "pluginUi.resourceListChanged",
    }
}

tagged_union! {
    /// Every live-only delta delivered per sandbox instance (`PluginUiInstanceDelta`).
    pub enum PluginUiInstanceDelta("op") {
        /// `pluginUi.instanceClosed`.
        InstanceClosed(PluginUiInstanceClosedDelta) = "pluginUi.instanceClosed",
        /// `pluginUi.resourceUpdated`.
        ResourceUpdated(PluginUiResourceUpdatedDelta) = "pluginUi.resourceUpdated",
        /// `pluginUi.resourceListChanged`.
        ResourceListChanged(PluginUiResourceListChangedDelta) = "pluginUi.resourceListChanged",
        /// `pluginUi.appToolCall`.
        AppToolCall(Box<PluginUiAppToolCallDelta>) = "pluginUi.appToolCall",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn round_trip(sample: Value) -> ConversationDelta {
        let parsed = conversation_delta_schema()
            .parse(&sample)
            .expect("the delta is valid");
        assert_eq!(parsed, sample);
        let typed: ConversationDelta =
            zc_schema::typed::from_value(parsed).expect("the delta deserializes");
        assert_eq!(serde_json::to_value(&typed).ok(), Some(sample));
        typed
    }

    #[test]
    fn workflow_run_deltas_round_trip() {
        let updated = json!({
            "op": "workflowRun.updated", "runId": "r", "revision": 4,
            "run": {"status": "completed", "lastEventSequence": 9},
            "cleared": ["pendingQuestions", "holes"],
            "removedNodes": [{"siteId": "agent#1", "ordinal": 0}],
            "actors": [{"siteId": "agent#1", "ordinal": 1, "status": "running"}]
        });
        assert!(matches!(
            round_trip(updated),
            ConversationDelta::WorkflowRunUpdated(_)
        ));
        round_trip(json!({"op": "workflowRun.removed", "runId": "r", "revision": 5}));
        let bad_key = json!({"op": "workflowRun.updated", "runId": "r", "revision": 1, "cleared": ["actors"]});
        assert!(conversation_delta_schema().parse(&bad_key).is_err());
    }

    #[test]
    fn header_keys_follow_the_shape() {
        let options = workflow_run_header_key_schema()
            .enum_values()
            .map(<[String]>::to_vec);
        let expected: Vec<String> = WorkflowRunHeaderKey::ALL
            .iter()
            .map(|key| {
                serde_json::to_value(key)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_string))
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(options, Some(expected));
    }

    #[test]
    fn state_patches_keep_null_apart_from_absent() {
        let delta =
            json!({"op": "state.updated", "patch": {"revision": 3, "goal": null, "plan": null}});
        let ConversationDelta::StateUpdated(update) = round_trip(delta) else {
            panic!("a state update");
        };
        assert_eq!(update.patch.goal, Maybe::Null);
        assert_eq!(update.patch.workspace_hook_admission, Maybe::Absent);
    }

    #[test]
    fn row_removed_and_plugin_deltas() {
        round_trip(json!({"op": "row.removed", "fromRowId": 7}));
        let closed = json!({
            "op": "pluginUi.instanceClosed", "pluginId": "p", "serverName": "s", "subscribers": []
        });
        let typed: PluginUiInstanceDelta =
            serde_json::from_value(closed.clone()).expect("an instance delta");
        assert!(matches!(typed, PluginUiInstanceDelta::InstanceClosed(_)));
        round_trip(closed);
    }
}
