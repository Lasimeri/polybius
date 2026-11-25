//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs.ts`: the schema of the live run
//! state of dwf engine runs (the `workflowRuns` key of `snapshot.ts`).
//!
//! Split out of `snapshot.ts`: this vocabulary (run / actor / node / usage / limits) stands on
//! its own, and splitting it brings `snapshot.ts` back under the max-lines limit (the same
//! precedent as `workspace-hook-review.ts`).
//!
//! Differences from the TypeScript:
//! - `WORKFLOW_RUNS_LIMITS` and `WORKFLOW_RUNS_LEGACY_LIMITS` are constants of the structs
//!   `WorkflowRunsLimits` and `WorkflowRunsLegacyLimits` (fields in snake_case, `usize`).
//! - The inline `z.enum([...])` fields get named enums: `WorkflowRunActorStatus`,
//!   `WorkflowRunNodeKind`, `WorkflowRunNodePhase`, `WorkflowRunNodeOutcome`,
//!   `WorkflowRunHoleState`, `WorkflowRunStatus`, `WorkflowRunStopReason`.
//! - `z.literal(true).optional()` is `Option<bool>`; the schema still rejects `false`.

use serde::{Deserialize, Serialize};
use zc_schema::schema::{Schema, array, boolean, enum_, literal, number, object, string};

use super::workflow_artifacts::{WorkflowRunArtifactSummary, workflow_run_artifact_summary_schema};

/// The bounds of the `workflowRuns` state key (`WORKFLOW_RUNS_LIMITS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowRunsLimits {
    /// The most recent runs kept; beyond this the oldest are evicted.
    pub max_runs: usize,
    /// Actors and nodes share **one** bound. Every node belongs to some actor, so the bound on
    /// nodes already implies the order of magnitude of actors; pressing actors lower (it was
    /// 32) only makes an ordinary 50-way fan-out silently lose 18 subagents in the inspector,
    /// while the node table, the engine and the graph can all hold them.
    ///
    /// Raised from 256 to 1024 on 2026-09-20: the reason for the old bound was "the state key
    /// is re-sent whole per event, unbounded means O(N^2) bytes", and once key-level deltas
    /// (`workflow-runs-delta.ts`) landed each event only carries what changed, so that reason
    /// is gone. The two remaining reasons still hold, and neither needs 256: stopping "a
    /// runaway script calling `agent()` in a loop", and giving the bytes of one run an upper
    /// bound. The total **across runs** is governed by `max_total_entries`. It is still not a
    /// product-level limit on subagents.
    pub max_actors: usize,
    /// The bound on nodes (equal to `max_actors`).
    pub max_nodes: usize,
    /// The entry budget of the whole state key: the sum of `nodes.length + actors.length` over
    /// all runs.
    ///
    /// The per-run bound times `max_runs` is 16384 entries, about 2.5 MB at about 150 bytes
    /// each, not far from the 16 MiB snapshot limit, and the snapshot is serialized whole. The
    /// budget presses the worst case back to about 1 MB, at the cost of the **oldest terminal
    /// run** leaving early (its full facts are still in the journal, the detail page still
    /// finds them). Over budget the reduction evicts terminal runs only, never a running run,
    /// and never the run the event belongs to.
    pub max_total_entries: usize,
    /// The **display** budget of the Results area of the detail page, deliberately far below
    /// the engine's per-run report cap (`REPORT_CAPS.maxItemsPerRun`): the bound on the
    /// protocol wire is a display budget, the engine's bound is the contract, and the two need
    /// not be equal. Entries beyond this bound are still in the journal
    /// (`dwf_node.kind = "report"`), they just do not enter this high-frequency state key.
    pub max_reports: usize,
    /// The bound on a report preview.
    pub max_report_preview_length: usize,
    /// The bound on a result preview.
    pub max_result_preview_length: usize,
    /// The bound on an error text.
    pub max_error_length: usize,
    /// The number of escalated questions parked at the same time. The real upper bound on the
    /// engine side is 3 per ask times the asks in flight (maxConcurrency), so 32 is enough
    /// under any realistic caps; it is also a defence: a runaway script must not be able to
    /// blow up a high-frequency state key.
    pub max_pending_questions: usize,
    /// The display bound of questions and their context. Equal to the string bound of the
    /// event payload (2048), so the normal path never truncates.
    pub max_question_length: usize,
    /// The bound on the provider key of a concurrency bucket (`${providerId}/${modelId}`).
    pub max_concurrency_key_length: usize,
    /// The wire bound on a subagent model string (`providerId/modelId`, optionally with a
    /// `$reasoningLevel` suffix). Equal to the provider key of the concurrency bucket: both are
    /// the same family of identifier strings, this one may carry one more reasoning suffix.
    pub max_subagent_model_length: usize,
    /// The wire bound on an actor `sessionId`. A session id is a minted or read identifier,
    /// not display text: a value over the bound is dropped whole instead of truncated, since
    /// a shortened session id points at another (or a non-existent) session.
    pub max_session_id_length: usize,
    /// The bound on `run.concurrencyCeiling` (the default concurrency D). D is derived as
    /// `max(4, min(16, cores - 2))`; this bound only stops bad payloads (the reducer treats a
    /// value outside it as unreadable and keeps the known value).
    pub max_concurrency_ceiling: usize,
    /// The wire bound on a subagent display name (`actor.name` and
    /// `pendingQuestion.actorName` alike). Names are arbitrary strings written by the script
    /// author (`agent("reader-" + paths.join("+"))`), and the reducer must clip them to this
    /// bound before they go on the wire: a 131-character name once made the renderer reject
    /// every later frame of the parent session, and the subscription died for good.
    pub max_actor_name_length: usize,
    /// The number of user-facing artifacts. **Equal** to the engine's
    /// `ARTIFACT_CAPS.maxArtifactsPerRun`, for the opposite reason of `max_reports`'s "display
    /// budget below the engine contract": the engine cap on artifacts is already 32, and a
    /// lower display bound would only make a script running at the cap silently lose cards in
    /// the side panel, and those cards are the whole reason this feature exists.
    pub max_artifacts: usize,
    /// The number of entered phases. Equal to `CREATE_WORKFLOW_GRAPH_MAX_PHASES` of the
    /// display payload: a phase the timeline cannot draw need not be kept in the projection.
    pub max_phases: usize,
    /// The wire bound on a phase name, equal to `CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS` of the
    /// display (the UI joins the two sides by name).
    pub max_phase_name_length: usize,
    /// The number of holes a run remembers (docs/dynamic-workflow/presentation.md "Holes on
    /// the timeline"). Same bound as `holes` of the display payload: a hole the timeline
    /// cannot draw need not be kept in the projection. A hole is a phase, so it naturally
    /// never exceeds `max_phases`.
    pub max_holes: usize,
    /// The wire bound on the raw hole type text (`Plan`), equal to the display field of the
    /// same name.
    pub max_hole_type_length: usize,
    /// The bound on a hole prompt in the run state (the side panel's waiting body draws it);
    /// longer prompts are cut to 499 characters plus `...` (U+2026).
    pub max_hole_prompt_length: usize,
    /// The bound on the **task summary** of one ask (`instructionsHead` of `node-queued`).
    /// Equal to the engine's `INSTRUCTIONS_HEAD_MAX_CHARS`: that end already cuts at this
    /// bound, this is the second gate on the wire. 240 is the length needed to see "what this
    /// subagent was sent to do" at a glance; longer would be carrying the full instructions
    /// over the protocol wire, and those have the journal and the subagent transcript.
    pub max_instructions_head_length: usize,
    /// The bound on the tool name of the most recent tool call (same order as the siteId of an
    /// actor or node: a tool name is an identifier, not text).
    pub max_last_tool_name_length: usize,
    /// The bound on the **target** of the most recent tool call (a file path, a command head).
    /// Equal to the engine's `LAST_TOOL_TARGET_MAX_CHARS`. This bound is also a safety bound:
    /// it only fits one path or command head, not full arguments or file contents, which must
    /// never appear on this high-frequency state key.
    pub max_last_tool_target_length: usize,
}

/// The bounds of the `workflowRuns` state key. In the same pattern as subagents: the run
/// state belongs to the authoritative conversation projection, not to a renderer query cache.
/// One engine RunEvent becomes one session event becomes one key-level replacement here, so
/// there is no "event + a separate RPC" double clock.
pub const WORKFLOW_RUNS_LIMITS: WorkflowRunsLimits = WorkflowRunsLimits {
    max_runs: 8,
    max_actors: 1_024,
    max_nodes: 1_024,
    max_total_entries: 6_144,
    max_reports: 64,
    max_report_preview_length: 2_048,
    max_result_preview_length: 2_048,
    max_error_length: 2_048,
    max_pending_questions: 32,
    max_question_length: 2_048,
    max_concurrency_key_length: 256,
    max_subagent_model_length: 256,
    max_session_id_length: 256,
    max_concurrency_ceiling: 1_024,
    max_actor_name_length: 128,
    max_artifacts: 32,
    max_phases: 32,
    max_phase_name_length: 128,
    max_holes: 32,
    max_hole_type_length: 128,
    max_hole_prompt_length: 500,
    max_instructions_head_length: 240,
    max_last_tool_name_length: 64,
    max_last_tool_target_length: 120,
};

/// The actors / nodes bounds compiled into **old consumers** (`WORKFLOW_RUNS_LEGACY_LIMITS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowRunsLegacyLimits {
    /// The legacy bound on actors.
    pub max_actors: usize,
    /// The legacy bound on nodes.
    pub max_nodes: usize,
}

/// The actors / nodes bounds compiled into **old consumers** (the generation without the
/// `workflowRunDeltas` capability).
///
/// These two numbers **can never change**: they are not our bounds, they are the validation
/// bounds inside other people's binaries. A payload over the bound does not get one key
/// stripped: it makes the whole `state.updated` patch fail to parse, the whole frame is
/// dropped, and that subscription goes silent from then on (the
/// `fault.subscription.recoveryFailed` of 2026-09-04 had exactly this shape). So frames for
/// such subscribers must pass `clampWorkflowRunsForLegacy` first.
///
/// "The first 256" was not picked at random: the old reduction **rejected new entries** at
/// the bound, so what it produced was exactly the earliest 256.
pub const WORKFLOW_RUNS_LEGACY_LIMITS: WorkflowRunsLegacyLimits = WorkflowRunsLegacyLimits {
    max_actors: 256,
    max_nodes: 256,
};

/// A phase entered by control flow (a `phase("...")` marker; docs/dynamic-workflow/
/// presentation.md 2026-09-05). `name` is the author's own word (the timeline joins it with
/// `phases[].name` of the display); `rounds` is the number of entries, monotonic (the reducer
/// takes the max), so the prefix replayed by a resume does not double it.
pub fn workflow_run_phase_schema() -> Schema {
    object([
        (
            "name",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_phase_name_length),
        ),
        ("rounds", number().int().positive()),
    ])
}

/// The type inferred from [`workflow_run_phase_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunPhase {
    /// The author's phase name.
    pub name: String,
    /// How many times control flow entered the phase.
    pub rounds: u64,
}

/// How much of the bound was spent on one **birth phase** (docs/dynamic-workflow/
/// presentation.md "Reduction").
///
/// The two counters (`nodesUnlisted` / `nodesUnlistedSettled` of
/// [`workflow_run_usage_schema`]) tell how many entries a run left out in total, not **at
/// which station**, and the read side draws per station: a station's roster, count ring and
/// "N more" must all add back the off-table entries of their own cell, otherwise a wide
/// fan-out station shows a small number.
///
/// An absent `phaseName` is the no-phase cell (born before any `phase()` marker, or an old CLI
/// that did not stamp it). `actors` is the number of subagents of this phase **not on the
/// actor table right now** (rejected, evicted and removed by the orphan rule all count),
/// `actorsSettled` those of them known to have finished, `actorsFailed` those of these that
/// failed, and `settled` the number of off-table settled nodes recorded on this cell. `actors`
/// goes up and down: an evicted subagent comes back to the table when it is given work again.
/// Optional sub-keys with a zero value are absent, and a cell whose four numbers are all zero
/// is absent entirely (the same "absent when none" rule as the rest of this file).
pub fn workflow_run_unlisted_phase_schema() -> Schema {
    object([
        (
            "phaseName",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_phase_name_length)
                .optional(),
        ),
        ("actors", number().int().nonnegative()),
        ("actorsSettled", number().int().nonnegative().optional()),
        ("actorsFailed", number().int().nonnegative().optional()),
        ("settled", number().int().nonnegative()),
    ])
}

/// The type inferred from [`workflow_run_unlisted_phase_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunUnlistedPhase {
    /// The birth phase; absent for the no-phase cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_name: Option<String>,
    /// Subagents of this phase not on the actor table right now.
    pub actors: u64,
    /// Of `actors`, those known to have finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actors_settled: Option<u64>,
    /// Of `actors_settled`, those that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actors_failed: Option<u64>,
    /// Off-table settled nodes recorded on this cell.
    pub settled: u64,
}

/// Run-level usage: an observation surface, not a control surface (docs/dynamic-workflow/
/// authoring.md). `spentTokens` is the spent total carried by the engine's `usage-updated`
/// event (written in the same sync step as `dwf_run.spent_tokens`, the two are always equal);
/// `nodesUsed` is the number of nodes this run has dispatched, counted from node events. No
/// limit exists to derive it from, and none is needed.
pub fn workflow_run_usage_schema() -> Schema {
    object([
        ("spentTokens", number().int().nonnegative()),
        ("nodesUsed", number().int().nonnegative()),
        ("nodesUnlisted", number().int().nonnegative().optional()),
        (
            "nodesUnlistedSettled",
            number().int().nonnegative().optional(),
        ),
    ])
}

/// The type inferred from [`workflow_run_usage_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunUsage {
    /// Tokens spent so far.
    pub spent_tokens: u64,
    /// Nodes dispatched so far.
    pub nodes_used: u64,
    /// The instances **rejected from the table** on hitting `WORKFLOW_RUNS_LIMITS.max_nodes`,
    /// and of those the settled ones (docs/dynamic-workflow/presentation.md). `truncated` only
    /// says "something did not get in", not how much, so a 3000-way fan-out run would read
    /// "1024 steps" on the read side, which is a lie.
    ///
    /// Both are **added-up** counts (rejected instances are not in the table, there is no
    /// identity to dedupe), so the reduction only counts when an event **raises the water
    /// mark**, and a re-sent tail event does not push them ever higher. `run-started` zeroes
    /// them along with the whole usage: a resume re-sends the script prefix, and not zeroing
    /// would add the steps of two lives together. At zero the key is absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodes_unlisted: Option<u64>,
    /// Of `nodes_unlisted`, those settled (same rules).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodes_unlisted_settled: Option<u64>,
}

/// The derived three-state status of an actor (`WorkflowRunActor["status"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunActorStatus {
    /// A live node not yet running, or no node yet while the run is not terminal.
    Waiting,
    /// A node is executing, repairing or nudged.
    Running,
    /// Everything else (all nodes settled, or the run is terminal).
    Completed,
}

impl WorkflowRunActorStatus {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowRunActorStatus::Waiting => "waiting",
            WorkflowRunActorStatus::Running => "running",
            WorkflowRunActorStatus::Completed => "completed",
        }
    }
}

/// One actor instance. `status` is a **derived** three-state value: Boundary C of the engine
/// sends no actor lifecycle event besides `actor-created`, so the status is inferred from the
/// actor's nodes and the run's terminal state:
///   - `running`: a node is executing / repairing / nudged (the model request went out and is
///     running);
///   - `waiting`: a live node exists (queued / dispatched / waiting: not dispatched yet,
///     waiting for a slot or backing off), **or** there is no node yet and the run is not
///     terminal (created, not asked yet);
///   - `completed`: everything else (all nodes settled, or the run is terminal).
///
/// There is no observable actor-level failed: an ask that failed still means "its work is
/// done", and the result is on the node.
///
/// `sessionId` is **the session that holds this subagent's transcript** (the transcript drill
/// down reads it directly, docs/dynamic-workflow/presentation.md "Subagent transcripts").
/// Usually it is this run's session minted deterministically by the run service from
/// `(runId, actorRef)`; in a revision run a subagent whose answers so far all came from import
/// hits has no session of its own (a hit creates no session), and then it is the session of
/// the predecessor that was read, brought by the `sourceSessionId` of the cached settlement,
/// switched back to this run's session after the first live dispatch (the seed has been copied
/// into the prefix).
pub fn workflow_run_actor_schema() -> Schema {
    object([
        ("siteId", string().min(1).max(64)),
        ("ordinal", number().int().nonnegative()),
        (
            "name",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_actor_name_length)
                .optional(),
        ),
        (
            "sessionId",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_session_id_length)
                .optional(),
        ),
        ("status", enum_(&["waiting", "running", "completed"])),
        (
            "phaseName",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_phase_name_length)
                .optional(),
        ),
        (
            "model",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_subagent_model_length)
                .optional(),
        ),
    ])
}

/// The type inferred from [`workflow_run_actor_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunActor {
    /// The site id of the `agent()` call.
    pub site_id: String,
    /// The instance ordinal at that site.
    pub ordinal: u64,
    /// The persona name (clipped to `max_actor_name_length`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The session holding this subagent's transcript.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The derived status.
    pub status: WorkflowRunActorStatus,
    /// The phase this instance was **born** in: the `phase("...")` marker control flow was in
    /// at the moment its ordinal was minted. The UI joins it with `phases[].name` **by name**;
    /// the name is the only vocabulary the engine and the analyzer share, so the bound equals
    /// `max_phase_name_length`.
    ///
    /// Absence has two readings, and consumers must accept both: born before any marker (the
    /// script has no `phase()`, or it comes later), or the event came from an old CLI that
    /// does not send this key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_name: Option<String>,
    /// This subagent's model: when the persona names a model, the canonical string
    /// `providerId/modelId[$level]` the host resolved from this run's binding table
    /// (docs/dynamic-workflow/presentation.md "Reduction"). Absent means it runs on the run's
    /// subagent model (or the event came from an old CLI without this key). Same bound as
    /// `subagentModel`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// The **most recent** tool call in one ask (carried by `node-progress`). `name` is the tool
/// name; `target` is a target short enough to use as a label (the path of a file tool, the
/// command head of Bash), absent when it cannot be read.
///
/// **Deliberately only these two keys**: full arguments and file contents do not enter this
/// high-frequency state key (one per resolved turn); they are in the journal and the subagent
/// transcript. The bound on `target` is therefore both a display budget and the guard of that
/// constraint.
pub fn workflow_run_node_last_tool_schema() -> Schema {
    object([
        (
            "name",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_last_tool_name_length),
        ),
        (
            "target",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_last_tool_target_length)
                .optional(),
        ),
    ])
}

/// The type inferred from [`workflow_run_node_last_tool_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunNodeLastTool {
    /// The tool name.
    pub name: String,
    /// The short target (path or command head).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// The kind of a node (`WorkflowRunNode["kind"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkflowRunNodeKind {
    /// A subagent ask.
    #[serde(rename = "ask")]
    Ask,
    /// A world read.
    #[serde(rename = "world-read")]
    WorldRead,
}

impl WorkflowRunNodeKind {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowRunNodeKind::Ask => "ask",
            WorkflowRunNodeKind::WorldRead => "world-read",
        }
    }
}

/// The lifecycle phase of a node (`WorkflowRunNode["phase"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunNodePhase {
    /// Queued.
    Queued,
    /// Dispatched (session ready, first request not admitted yet).
    Dispatched,
    /// The model request went out.
    Executing,
    /// Waiting for a process-level slot or backing off.
    Waiting,
    /// Repairing.
    Repairing,
    /// Nudged.
    Nudged,
    /// Settled.
    Settled,
}

impl WorkflowRunNodePhase {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowRunNodePhase::Queued => "queued",
            WorkflowRunNodePhase::Dispatched => "dispatched",
            WorkflowRunNodePhase::Executing => "executing",
            WorkflowRunNodePhase::Waiting => "waiting",
            WorkflowRunNodePhase::Repairing => "repairing",
            WorkflowRunNodePhase::Nudged => "nudged",
            WorkflowRunNodePhase::Settled => "settled",
        }
    }
}

/// The outcome of a settled node (`WorkflowRunNode["outcome"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunNodeOutcome {
    /// Succeeded.
    Ok,
    /// Failed.
    Failed,
    /// Cancelled.
    Cancelled,
}

impl WorkflowRunNodeOutcome {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowRunNodeOutcome::Ok => "ok",
            WorkflowRunNodeOutcome::Failed => "failed",
            WorkflowRunNodeOutcome::Cancelled => "cancelled",
        }
    }
}

/// One node (ask / world-read) instance. `phase` is exactly the node event the engine
/// **actually sends**: queued -> dispatched -> executing <-> waiting -> (repairing | nudged) ->
/// settled. `executing` / `waiting` come from the driver's observation: `node-executing` = the
/// model request of this ask really went out; `node-waiting` = it is waiting for a
/// process-level slot or backing off. `dispatched` is therefore the short phase "session
/// ready, first request not admitted yet", which the read side groups with queued / waiting as
/// "waiting".
///
/// `kind` may be absent: resume's completed-hit short circuit sends `node-settled` directly
/// (an ask goes through releaseCachedAsk / tryImportedSettle of scheduler.ts, a world-read
/// through the replay and import hits of engine-world.ts) without `node-queued`, and kind is
/// only carried on queued.
pub fn workflow_run_node_schema() -> Schema {
    object([
        ("siteId", string().min(1).max(64)),
        ("ordinal", number().int().nonnegative()),
        ("kind", enum_(&["ask", "world-read"]).optional()),
        (
            "phase",
            enum_(&[
                "queued",
                "dispatched",
                "executing",
                "waiting",
                "repairing",
                "nudged",
                "settled",
            ]),
        ),
        ("outcome", enum_(&["ok", "failed", "cancelled"]).optional()),
        ("cached", boolean().optional()),
        ("actorSiteId", string().min(1).max(64).optional()),
        ("actorOrdinal", number().int().nonnegative().optional()),
        (
            "phaseName",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_phase_name_length)
                .optional(),
        ),
        (
            "instructionsHead",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_instructions_head_length)
                .optional(),
        ),
        ("turn", number().int().positive().optional()),
        ("toolCalls", number().int().nonnegative().optional()),
        ("lastTool", workflow_run_node_last_tool_schema().optional()),
    ])
}

/// The type inferred from [`workflow_run_node_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunNode {
    /// The site id of the call.
    pub site_id: String,
    /// The instance ordinal at that site.
    pub ordinal: u64,
    /// The node kind (only carried on `node-queued`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<WorkflowRunNodeKind>,
    /// The lifecycle phase.
    pub phase: WorkflowRunNodePhase,
    /// The outcome once settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<WorkflowRunNodeOutcome>,
    /// Settled from the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<bool>,
    /// The site id of the actor this node belongs to (a world-read has no actor).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_site_id: Option<String>,
    /// The ordinal of that actor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_ordinal: Option<u64>,
    /// The phase this instance was **born** in, with exactly the meaning of the key of the
    /// same name on [`WorkflowRunActor`]: the `phase("...")` marker name at the moment the
    /// ordinal was minted, joined by the UI with `phases[].name` by name; absent = born before
    /// any marker, or an old CLI.
    ///
    /// Not the same thing as `phase` above: `phase` is the node's lifecycle phase (queued /
    /// executing / settled...), `phaseName` is the script phase coordinate. The field is
    /// deliberately not called `phase` to keep the two concepts apart.
    ///
    /// The engine stamps it only on **birth events** (`node-queued`, and the
    /// `node-settled { cached: true }` sent directly on a replay hit); the other `node-*`
    /// events do not carry it, and the reducer carries it forward.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_name: Option<String>,
    /// The **task** of this ask: the first 240 characters of the author's `instructions`,
    /// arriving with `node-queued`. The read side answers "what was this subagent sent to do"
    /// from it; the phase only says "running", not running what.
    ///
    /// It is the head of the **author's original text**, without the trailing notes the engine
    /// appends later (those are runtime scaffolding, not the task). Absence has two readings
    /// consumers must both accept: a world-read node (no instructions), or an old CLI / old
    /// journal without this key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions_head: Option<String>,
    /// Which resolved turn this ask has reached (from 1, nudge turns count), together with the
    /// cumulative tool call count and the most recent tool call; they arrive with
    /// `node-progress`, one per resolved turn.
    ///
    /// The three together answer "is it moving": for an ask stuck in `executing` for ten
    /// minutes, only these readings tell "doing a long job" from "already dead". **On old
    /// journals without `node-progress` all three keys are absent**, and the read side must
    /// show absence as "unknown", not as 0: 0 is the fact "not a single tool called".
    ///
    /// The reduction is **last writer wins**, not max (the opposite of `phases[].rounds`): the
    /// same instance re-queued in a resume is a brand-new ask whose turns count from 1 again,
    /// and max would freeze the previous life's reading here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<u64>,
    /// The cumulative tool call count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<u64>,
    /// The most recent tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tool: Option<WorkflowRunNodeLastTool>,
}

/// The concurrency state of this run. Two bounds; the actual concurrency is **the smaller of
/// the two**:
///
/// - `cap`: the current state of the **shared** gate of the provider key this run is in (the
///   governor buckets by key and fans out per run; it moves with `concurrency-changed`).
/// - `ceiling`: the default concurrency D (the wire key name predates "default concurrency";
///   old ends still read it, so it stays). It is a reference line, not a limit: the shared cap
///   may grow to 2D on its own, and the user may tune this run above D. When
///   `run.concurrencyCeiling` is known it is taken; only an old CLI (which sends no D) falls
///   back to "the largest `previous` / `next` seen".
/// - `limit`: this run's **own** bound (`max_concurrency` of `CreateWorkflow` /
///   `AmendWorkflow` landing in `caps.maxConcurrency`), arriving with `run-started` and moving
///   with `run-caps-changed` on an in-place retune. **Present only when it differs from D**
///   (above or below): a run on the default is exactly as before, not one key more.
/// - `cooldownMs`: how long a rate limit with Retry-After freezes new dispatches, a
///   **relative** amount (the same reason as `retryInMs`); `idle_reset` and the run's terminal
///   state clear it.
///
/// The UI reading rules are in workflowRunConcurrencyView (docs/dynamic-workflow/
/// concurrency.md "What the user sees").
pub fn workflow_run_concurrency_schema() -> Schema {
    object([
        (
            "key",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_concurrency_key_length)
                .optional(),
        ),
        ("cap", number().int().positive()),
        ("ceiling", number().int().positive()),
        ("limit", number().int().positive().optional()),
        ("cooldownMs", number().int().nonnegative().optional()),
    ])
}

/// The type inferred from [`workflow_run_concurrency_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunConcurrency {
    /// The provider key of the bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The shared gate of the bucket.
    pub cap: u64,
    /// The default concurrency D.
    pub ceiling: u64,
    /// This run's own bound, present only when it differs from D.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    /// The cooldown of a rate limit, relative milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooldown_ms: Option<u64>,
}

/// A **progressive product** handed over by a script `report(item)` (one row of the Results
/// area of the detail page).
///
/// `report` is a different class from `log`: it has a site identity, enters the journal and
/// has its own `RunEvent`, so it enters the event log, the Results area, and goes back to the
/// model with the completion notice; but it **does not enter the causal graph** (pure progress
/// emission, no ordering meaning), and **does not enter `nodes[]`**: a workflow that reports
/// often must not look like it took more steps.
///
/// `siteId x ordinal` is the identity (the journal key) and the dedupe key of the reduction:
/// on a script replay every `report` call runs again, and the same instance must land on the
/// same row, not two.
///
/// It stores the **preview text**, not the raw value: the serialization rule (a string as
/// is; anything else pretty JSON) has the same source as the path that sends the run product
/// back, computed once on the CLI side, so the renderer needs no copy of the serialization
/// contract; it also makes the invariant "every payload at the protocol boundary is bounded"
/// rest on one string bound.
pub fn workflow_run_report_schema() -> Schema {
    object([
        ("siteId", string().min(1).max(64)),
        ("ordinal", number().int().nonnegative()),
        (
            "preview",
            string().max(WORKFLOW_RUNS_LIMITS.max_report_preview_length),
        ),
        ("artifactId", string().min(1).max(64).optional()),
    ])
}

/// The type inferred from [`workflow_run_report_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunReport {
    /// The site id of the `report` call.
    pub site_id: String,
    /// The instance ordinal at that site.
    pub ordinal: u64,
    /// The preview text.
    pub preview: String,
    /// The second argument of `report(item, artifactId)`: which **preset board** this entry
    /// feeds. Absent = untagged, it only enters the Results area as before.
    ///
    /// A tagged entry **still enters `reports`**: one channel, one set of limits; the tag is
    /// one more destination, not a detour. The bound equals the artifact id's (64), because it
    /// is an artifact id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<String>,
}

/// An escalated question **parked** right now: some actor hit a real blocker (a broken gate,
/// self-contradicting instructions, a missing key fact), escalated the question to the main
/// agent, and waits for the answer inside its own ask.
///
/// The identity is `qid` (globally unique, across runs), not a site instance: an escalation
/// has **no** site identity. It writes no dwf_node row and takes no `maxNodes` slot; it is a
/// slow tool call **inside** one ask turn. So the dedupe key is qid and the actor is just an
/// attribute. This is a different family from the three tables nodes/actors/reports deduped
/// by (siteId, ordinal).
///
/// `actorSiteId` / `actorOrdinal` may therefore be absent (the shape copies the pair of the
/// same name on `WorkflowRunNode`): a record whose asker cannot be determined must still be
/// shown. The reason this feature exists is to make a stuck question **visible**, and hiding
/// a whole question for an unreadable actor ref would destroy exactly its only fallback value.
/// `actorName` is the persona name, absent for an anonymous actor (the event side deliberately
/// synthesizes no fallback label; each consumer decides how to render "nameless").
///
/// **Memory only, cleared with the run's terminal state**: the truth is the parked deferred
/// inside the CLI process. When the process dies those deferreds are gone, so "who is still
/// owed an answer" is always false on a terminal run: by definition no one is listening.
pub fn workflow_run_pending_question_schema() -> Schema {
    object([
        ("qid", string().min(1).max(128)),
        ("actorSiteId", string().min(1).max(64).optional()),
        ("actorOrdinal", number().int().nonnegative().optional()),
        (
            "actorName",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_actor_name_length)
                .optional(),
        ),
        (
            "question",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_question_length),
        ),
        (
            "context",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_question_length)
                .optional(),
        ),
        ("askedAt", number().int().nonnegative().optional()),
    ])
}

/// The type inferred from [`workflow_run_pending_question_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunPendingQuestion {
    /// The globally unique question id (shaped `dwfq-<runId fragment>-<seq>`). The main agent
    /// answers by it.
    pub qid: String,
    /// The site id of the asking actor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_site_id: Option<String>,
    /// The ordinal of the asking actor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_ordinal: Option<u64>,
    /// The persona name of the asking actor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_name: Option<String>,
    /// The question.
    pub question: String,
    /// Additional context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// The moment of asking (epoch milliseconds), carried by the event: this module is a pure
    /// reduction with no clock.
    ///
    /// **Required** on the event side (the driver is the only producer and takes the same
    /// `Date.now()` as the parked record), still optional here: journals on old development
    /// machines may replay events from before askedAt. So the rendering side shows a waiting
    /// time when present, and absence is not an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<i64>,
}

/// The state of a hole (`WorkflowRunHole["state"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunHoleState {
    /// A parked deferred waits in the engine.
    Waiting,
    /// The fill has been wired into the run.
    Filled,
}

impl WorkflowRunHoleState {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowRunHoleState::Waiting => "waiting",
            WorkflowRunHoleState::Filled => "filled",
        }
    }
}

/// A hole (docs/dynamic-workflow/authoring.md "Holes"; the projection side is
/// docs/dynamic-workflow/presentation.md "Holes on the timeline"): a `hole<T>("name")` in the
/// script; when the run reaches it, that branch parks and waits for the main agent to supply
/// the code with `FillWorkflowHole`. The identity is the **site id** (the name key
/// `hole#<8 hex digits>`): one site may park several ordinals in a loop, and the table keeps
/// only the newest one; a fill is once per site, and the read side only needs to say "this
/// hole is waiting / filled".
///
/// `state`: `waiting` = the engine has a parked deferred (the truth is inside the CLI process,
/// the same family as pendingQuestions, so a new life and the terminal state both strip it);
/// `filled` = the fill has been wired into the run (the fact is in the journal's `hole-filled`
/// event, kept across lives). `type` is the author's raw type text; absent when the payload
/// does not carry it, and the read side falls back to `holes[].type` of the display payload by
/// site id. `since` is the arrival time (epoch milliseconds, carried by the event; this module
/// has no clock), and `filledAt` / `filledBy` arrive with `hole-filled`.
pub fn workflow_run_hole_schema() -> Schema {
    object([
        ("siteId", string().min(1).max(64)),
        ("ordinal", number().int().nonnegative()),
        (
            "name",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_phase_name_length),
        ),
        (
            "type",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_hole_type_length)
                .optional(),
        ),
        (
            "prompt",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_hole_prompt_length)
                .optional(),
        ),
        ("state", enum_(&["waiting", "filled"])),
        ("since", number().int().nonnegative().optional()),
        ("filledAt", number().int().nonnegative().optional()),
        ("filledBy", string().min(1).max(128).optional()),
    ])
}

/// The type inferred from [`workflow_run_hole_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunHole {
    /// The site id (`hole#<8 hex digits>`).
    pub site_id: String,
    /// The newest parked ordinal at that site.
    pub ordinal: u64,
    /// The hole name.
    pub name: String,
    /// The author's raw type text.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    /// The prompt the main agent received (`prompt` of the `hole-reached` payload), already
    /// truncated to `WORKFLOW_RUNS_LIMITS.max_hole_prompt_length`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Waiting or filled.
    pub state: WorkflowRunHoleState,
    /// The arrival time (epoch milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// The fill time (epoch milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filled_at: Option<i64>,
    /// Who filled it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filled_by: Option<String>,
}

/// The status of a run (`WorkflowRunState["status"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunStatus {
    /// Created, not running yet.
    Pending,
    /// Running.
    Running,
    /// Completed.
    Completed,
    /// Ended with an error.
    Errored,
    /// Stopped (see `stopReason`).
    Stopped,
}

impl WorkflowRunStatus {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowRunStatus::Pending => "pending",
            WorkflowRunStatus::Running => "running",
            WorkflowRunStatus::Completed => "completed",
            WorkflowRunStatus::Errored => "errored",
            WorkflowRunStatus::Stopped => "stopped",
        }
    }

    /// `pending` or `running`: the run still produces facts.
    pub fn is_live(self) -> bool {
        matches!(
            self,
            WorkflowRunStatus::Pending | WorkflowRunStatus::Running
        )
    }
}

/// Why a run was stopped (`WorkflowRunState["stopReason"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunStopReason {
    /// Stopped by the user.
    User,
    /// Stopped by the model.
    Model,
    /// Stopped by the provider.
    Provider,
    /// Interrupted.
    Interrupted,
    /// Replaced by a revision.
    Superseded,
}

impl WorkflowRunStopReason {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowRunStopReason::User => "user",
            WorkflowRunStopReason::Model => "model",
            WorkflowRunStopReason::Provider => "provider",
            WorkflowRunStopReason::Interrupted => "interrupted",
            WorkflowRunStopReason::Superseded => "superseded",
        }
    }
}

/// The state of one run (`workflowRunSchema`, inferred type `WorkflowRunState`).
pub fn workflow_run_schema() -> Schema {
    let phase_name = || {
        string()
            .min(1)
            .max(WORKFLOW_RUNS_LIMITS.max_phase_name_length)
    };
    object([
        ("runId", string().min(1).max(128)),
        ("toolCallId", string().min(1).max(128).optional()),
        (
            "status",
            enum_(&["pending", "running", "completed", "errored", "stopped"]),
        ),
        (
            "stopReason",
            enum_(&["user", "model", "provider", "interrupted", "superseded"]).optional(),
        ),
        ("resumedFrom", string().min(1).max(128).optional()),
        ("supersededBy", string().min(1).max(128).optional()),
        ("usage", workflow_run_usage_schema()),
        (
            "error",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_error_length)
                .optional(),
        ),
        ("resumable", literal(true).optional()),
        (
            "resultPreview",
            string()
                .max(WORKFLOW_RUNS_LIMITS.max_result_preview_length)
                .optional(),
        ),
        (
            "actors",
            array(workflow_run_actor_schema()).max(WORKFLOW_RUNS_LIMITS.max_actors),
        ),
        (
            "nodes",
            array(workflow_run_node_schema()).max(WORKFLOW_RUNS_LIMITS.max_nodes),
        ),
        (
            "reports",
            array(workflow_run_report_schema())
                .max(WORKFLOW_RUNS_LIMITS.max_reports)
                .optional(),
        ),
        (
            "pendingQuestions",
            array(workflow_run_pending_question_schema())
                .max(WORKFLOW_RUNS_LIMITS.max_pending_questions)
                .optional(),
        ),
        ("concurrency", workflow_run_concurrency_schema().optional()),
        (
            "concurrencyCeiling",
            number()
                .int()
                .positive()
                .max(WORKFLOW_RUNS_LIMITS.max_concurrency_ceiling)
                .optional(),
        ),
        (
            "subagentModel",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_subagent_model_length)
                .optional(),
        ),
        (
            "artifacts",
            array(workflow_run_artifact_summary_schema())
                .max(WORKFLOW_RUNS_LIMITS.max_artifacts)
                .optional(),
        ),
        (
            "phases",
            array(workflow_run_phase_schema())
                .max(WORKFLOW_RUNS_LIMITS.max_phases)
                .optional(),
        ),
        ("currentPhase", phase_name().optional()),
        (
            "phaseNames",
            array(phase_name())
                .max(WORKFLOW_RUNS_LIMITS.max_phases)
                .optional(),
        ),
        (
            "phaseAlongside",
            array(array(number().int().nonnegative()).max(WORKFLOW_RUNS_LIMITS.max_phases))
                .max(WORKFLOW_RUNS_LIMITS.max_phases)
                .optional(),
        ),
        (
            "phaseHoles",
            array(number().int().nonnegative())
                .max(WORKFLOW_RUNS_LIMITS.max_phases)
                .optional(),
        ),
        (
            "holes",
            array(workflow_run_hole_schema())
                .max(WORKFLOW_RUNS_LIMITS.max_holes)
                .optional(),
        ),
        (
            "unlistedByPhase",
            array(workflow_run_unlisted_phase_schema())
                .max(WORKFLOW_RUNS_LIMITS.max_phases + 1)
                .optional(),
        ),
        ("truncated", boolean().optional()),
        ("lastEventSequence", number().int().nonnegative()),
    ])
}

/// The type inferred from [`workflow_run_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunState {
    /// The run id.
    pub run_id: String,
    /// The CreateWorkflow tool call that started the run (the join key from the tool card to
    /// the detail page).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The run status.
    pub status: WorkflowRunStatus,
    /// Present only when `status === "stopped"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// The two ends of the lineage: which run this run revises (`resumedFrom` of the
    /// `run-started` payload), and which revision stopped and replaced this run
    /// (`supersededBy` of the `run-settled` payload, only with `stopReason: "superseded"`).
    /// Both optional, for the same reason as `reports`: when fields are appended to an
    /// existing state key, an old CLI that does not send them degrades to one key fewer
    /// instead of a dropped frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<String>,
    /// See `resumed_from`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    /// Run-level usage.
    pub usage: WorkflowRunUsage,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Resumable. **Present only when true** (the schema rejects `false`).
    ///
    /// Given by the CLI on the `run-settled` payload with the same predicate as the resume
    /// gate (live computed by toProgressPayload, cold replay computed by the reseed from the
    /// journal row); the reducer only carries it. The UI never derives it from status +
    /// failureCode on its own (two predicates disagree some day: the button is lit but the
    /// command is rejected). Optional for the same reason as `reports`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumable: Option<bool>,
    /// The preview of the run result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_preview: Option<String>,
    /// The actor table.
    pub actors: Vec<WorkflowRunActor>,
    /// The node table.
    pub nodes: Vec<WorkflowRunNode>,
    /// The progressive products of `report(item)`, in report order. **With zero entries the
    /// whole key is absent** (not an empty array): the Results area is then not rendered at
    /// all, instead of leaving an empty shell for workflows that do not use `report`.
    ///
    /// Deliberately optional and not required: this appends a field to an **existing state
    /// key**, and a parse error on a known key is not stripped, it fails the whole
    /// `state.updated` patch and the frame is dropped. Required would make any old CLI that
    /// does not send reports hit that; optional degrades it to "one key fewer".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reports: Option<Vec<WorkflowRunReport>>,
    /// The parked escalated questions, in asking order. **With zero entries the whole key is
    /// absent** (not an empty array), the same convention as `reports`: the side bar then
    /// does not render the area at all.
    ///
    /// "Zero entries" is the **normal state** of this key, and it comes and goes: a question
    /// disappears from the table as soon as it is answered, and answering the last one makes
    /// the key absent again. So consumers cannot assume the key stays once seen.
    ///
    /// The second reason for optional is the same as `reports`'s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_questions: Option<Vec<WorkflowRunPendingQuestion>>,
    /// The concurrency state (see [`workflow_run_concurrency_schema`]). Present once
    /// `concurrency-changed` arrived (the shared bucket moved), or when `run-started` /
    /// `run-caps-changed` brought a `limit` different from the default concurrency (the user
    /// bounded this run). A run with neither runs on the default and has nothing to say.
    /// Optional for the same reason as `reports` / `pendingQuestions`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<WorkflowRunConcurrency>,
    /// The default concurrency D (`concurrencyCeiling` of the `run-started` payload, a process
    /// fact the CLI adds when it mints the payload; the key name predates the "default
    /// concurrency" concept and stays for old ends). It is a starting point, not a limit.
    /// Unlike `concurrency` it is **present whenever it can be read**, whether or not this run
    /// has its own bound: the "configure" popover writes "default N" from it and judges "equal
    /// to the default = no own bound" (docs/dynamic-workflow/concurrency.md "Protocol state").
    /// Optional for the same reason as `concurrency`: an old CLI does not send it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency_ceiling: Option<u64>,
    /// Which model this run's **subagents** run on (`subagent_model` of `CreateWorkflow` /
    /// `AmendWorkflow` landing in `subagentModel` of the payload), the canonical string
    /// `providerId/modelId`, optionally with a `$reasoningLevel` suffix. Arrives with
    /// `run-started` and does not change for the run: the same family as
    /// `concurrency.limit`, a condition the user set for this run, not a runtime reading.
    ///
    /// **Present only when the user chose a model for this run**: in a run without one the
    /// subagents follow the session model and there is nothing to say. The main agent stays
    /// on the session model in any case, so this key only speaks about the subagent side.
    /// Optional for exactly the same reason as `reports` / `concurrency`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<String>,
    /// The **user-facing artifacts** this run published, in order of first appearance, each
    /// with the metadata of its **newest version** only. **With zero the whole key is absent**
    /// (not an empty array): the Artifacts area of the side panel is then not rendered, the
    /// same "absent when none" rule as `reports` / `pendingQuestions`.
    ///
    /// The second reason for optional is exactly `reports`'s, and it is the one that matters
    /// here: a parse error on a known key of an **existing state key** is not stripped, and a
    /// required key would drop every frame of an old CLI that publishes no artifacts.
    ///
    /// Terminology: an artifact here is an output the script publishes for the user, not the
    /// "script top-level return value" behind `resultPreview` (which the engine also calls an
    /// artifact). See the file header of workflow-artifacts.ts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts: Option<Vec<WorkflowRunArtifactSummary>>,
    /// The entered phases, in order of first entry. **With zero the whole key is absent**;
    /// optional for exactly the same reason as `reports`. The timeline lights stations with
    /// zero members from it, and fills in the running stretch "before the first ask was
    /// dispatched" for every station.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<WorkflowRunPhase>>,
    /// The phase name control flow entered last (the last `phase-entered`); absent when no
    /// phase was ever entered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_phase: Option<String>,
    /// The phase table the script **declares**, in declaration order
    /// (`run-launched.phaseNames`). Complements `phases` (the entered ones): the side bar's
    /// mini track draws the stations not reached yet from it. Absent with zero entries, an old
    /// CLI or a script without markers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_names: Option<Vec<String>>,
    /// The "running at the same time" table **aligned by position** with `phaseNames`
    /// (`run-launched.phaseAlongside`): `phaseAlongside[i]` are the **indices** of the other
    /// phases whose strand was still running when `phaseNames[i]` was entered, indices into
    /// the `phaseNames` table. The side bar's mini track draws a double line between two
    /// parallel stations from it.
    ///
    /// Depends on `phaseNames`: absent whenever that is absent; also absent when no phases run
    /// in parallel, meaning "this track is a straight line". The reduction guarantees every
    /// index lands in the accepted table (workflow-runs-phases.ts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_alongside: Option<Vec<Vec<u64>>>,
    /// Which stations of `phaseNames` are **holes still open** (an index table,
    /// `run-launched.holes` / `hole-filled.holes`; "The model" of docs/dynamic-workflow/
    /// presentation.md "Holes on the timeline"). The side bar draws its mini track only from
    /// `phaseNames` and has no display payload to consult, so this table is its only basis
    /// for drawing holes as dashed lights. After a fill that station is no longer a hole, and
    /// the table is replaced whole with `hole-filled`. Depends on `phaseNames`: absent
    /// whenever that is absent; also absent when there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_holes: Option<Vec<u64>>,
    /// The holes of this run (see [`workflow_run_hole_schema`]), in order of first arrival.
    /// **With zero entries the whole key is absent**, the same rule as `pendingQuestions`.
    /// Optional for exactly the same reason as `reports`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<WorkflowRunHole>>,
    /// How much of the bound each birth phase spent (see
    /// [`workflow_run_unlisted_phase_schema`]). **Absent when there is no cell at all**. The
    /// table has one cell more than `maxPhases`: that cell is "no phase", which shares the
    /// table with the named phases.
    ///
    /// Once the table is full, the attribution of new phases is **dropped**, and the two
    /// run-level counters stay exact: a station may lack a number it never had, the run total
    /// may not lie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlisted_by_phase: Option<Vec<WorkflowRunUnlistedPhase>>,
    /// Set once actors / nodes / reports / pendingQuestions / artifacts / phases hit their
    /// bound; the raw facts are still in the journal. An eviction (making room for a live
    /// newcomer) sets it too: this run's entry tables can no longer hold its own facts, and
    /// `run-started` decides from exactly this bit whether the new life restarts from empty
    /// tables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// The journal sequence of the last reduced event; raising it triggers a refetch of the
    /// event log.
    pub last_event_sequence: u64,
}

/// The whole `workflowRuns` state key (`workflowRunsStateSchema`).
pub fn workflow_runs_state_schema() -> Schema {
    object([
        ("revision", number().int().nonnegative()),
        (
            "runs",
            array(workflow_run_schema()).max(WORKFLOW_RUNS_LIMITS.max_runs),
        ),
    ])
}

/// The type inferred from [`workflow_runs_state_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunsState {
    /// The revision of the key.
    pub revision: u64,
    /// The runs, oldest first.
    pub runs: Vec<WorkflowRunState>,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn round_trip<T>(schema: &Schema, sample: Value)
    where
        T: serde::de::DeserializeOwned + Serialize,
    {
        let parsed = schema.parse(&sample).expect("the sample is valid");
        assert_eq!(parsed, sample);
        let typed: T = zc_schema::typed::from_value(parsed).expect("the sample deserializes");
        let back = serde_json::to_value(&typed).expect("the value serializes");
        assert_eq!(
            zc_json::stringify::to_string(&back),
            zc_json::stringify::to_string(&sample)
        );
    }

    fn full_run() -> Value {
        json!({
            "runId": "run-1",
            "toolCallId": "call-1",
            "status": "stopped",
            "stopReason": "superseded",
            "resumedFrom": "run-0",
            "supersededBy": "run-2",
            "usage": {"spentTokens": 10, "nodesUsed": 2, "nodesUnlisted": 1, "nodesUnlistedSettled": 1},
            "error": "boom",
            "resumable": true,
            "resultPreview": "",
            "actors": [{
                "siteId": "agent#1", "ordinal": 0, "name": "reader", "sessionId": "s-1",
                "status": "completed", "phaseName": "Read", "model": "p/m$high"
            }],
            "nodes": [{
                "siteId": "agent#1", "ordinal": 0, "kind": "world-read", "phase": "settled",
                "outcome": "ok", "cached": true, "actorSiteId": "agent#1", "actorOrdinal": 0,
                "phaseName": "Read", "instructionsHead": "read it", "turn": 2, "toolCalls": 3,
                "lastTool": {"name": "Read", "target": "/a"}
            }],
            "reports": [{"siteId": "report#1", "ordinal": 0, "preview": "", "artifactId": "a1"}],
            "pendingQuestions": [{
                "qid": "dwfq-1-1", "actorSiteId": "agent#1", "actorOrdinal": 0,
                "actorName": "reader", "question": "why?", "context": "ctx", "askedAt": 5
            }],
            "concurrency": {"key": "p/m", "cap": 4, "ceiling": 8, "limit": 2, "cooldownMs": 0},
            "concurrencyCeiling": 8,
            "subagentModel": "p/m",
            "phases": [{"name": "Read", "rounds": 1}],
            "currentPhase": "Read",
            "phaseNames": ["Read", "Write"],
            "phaseAlongside": [[], [0]],
            "phaseHoles": [1],
            "holes": [{
                "siteId": "hole#0000abcd", "ordinal": 0, "name": "Write", "type": "Plan",
                "prompt": "fill", "state": "filled", "since": 1, "filledAt": 2, "filledBy": "main"
            }],
            "unlistedByPhase": [{"phaseName": "Read", "actors": 1, "actorsSettled": 1, "actorsFailed": 0, "settled": 1}],
            "truncated": true,
            "lastEventSequence": 42
        })
    }

    #[test]
    fn limits_keep_the_typescript_values() {
        assert_eq!(WORKFLOW_RUNS_LIMITS.max_runs, 8);
        assert_eq!(WORKFLOW_RUNS_LIMITS.max_nodes, 1_024);
        assert_eq!(WORKFLOW_RUNS_LIMITS.max_total_entries, 6_144);
        assert_eq!(WORKFLOW_RUNS_LIMITS.max_hole_prompt_length, 500);
        assert_eq!(WORKFLOW_RUNS_LIMITS.max_last_tool_target_length, 120);
        assert_eq!(WORKFLOW_RUNS_LEGACY_LIMITS.max_actors, 256);
        assert_eq!(WORKFLOW_RUNS_LEGACY_LIMITS.max_nodes, 256);
    }

    #[test]
    fn the_full_run_round_trips() {
        round_trip::<WorkflowRunState>(&workflow_run_schema(), full_run());
    }

    #[test]
    fn the_minimal_state_round_trips() {
        let sample = json!({
            "revision": 3,
            "runs": [{
                "runId": "r",
                "status": "running",
                "usage": {"spentTokens": 0, "nodesUsed": 0},
                "actors": [],
                "nodes": [],
                "lastEventSequence": 0
            }]
        });
        round_trip::<WorkflowRunsState>(&workflow_runs_state_schema(), sample);
    }

    #[test]
    fn resumable_accepts_only_true() {
        let mut run = full_run();
        run["resumable"] = json!(false);
        assert!(workflow_run_schema().parse(&run).is_err());
    }

    #[test]
    fn bounds_are_enforced() {
        let schema = workflow_run_actor_schema();
        let long_name = "x".repeat(129);
        let actor = json!({"siteId": "a", "ordinal": 0, "name": long_name, "status": "waiting"});
        assert!(schema.parse(&actor).is_err());
        let node = json!({"siteId": "a", "ordinal": 0, "phase": "settled", "turn": 0});
        assert!(workflow_run_node_schema().parse(&node).is_err());
        let phase = json!({"name": "", "rounds": 1});
        assert!(workflow_run_phase_schema().parse(&phase).is_err());
    }

    #[test]
    fn enums_print_their_wire_values() {
        assert_eq!(WorkflowRunNodeKind::WorldRead.as_str(), "world-read");
        assert_eq!(
            serde_json::to_value(WorkflowRunNodePhase::Dispatched).ok(),
            Some(json!("dispatched"))
        );
        assert_eq!(
            serde_json::to_value(WorkflowRunStopReason::Superseded).ok(),
            Some(json!("superseded"))
        );
        assert!(WorkflowRunStatus::Pending.is_live());
        assert!(!WorkflowRunStatus::Stopped.is_live());
    }
}
