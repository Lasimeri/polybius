//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-started.ts`: the `run-started`
//! branch of the `workflowRuns` reduction.
//!
//! Split out of workflow-runs-reducer.ts (the max-lines gate): the main reduction keeps only the
//! dispatch of the switch, with the same precedent as `concurrency-changed` / `phase-entered`.
//! This event has the most to say (the re-arm semantics of a resume, the lineage pointer, the
//! run's own concurrency bound) and the three are related: a second `run-started` of the same
//! runId must clear the settlement afterimage of the previous life, yet must not wipe the shared
//! cap already learned in the process back to the default concurrency.
//!
//! Differences from the TypeScript:
//! - The run is taken and returned by value, the payload is a `serde_json::Map`.
//! - The destructuring `{ error, ..., ...rebased } = run` becomes clearing the six keys of the
//!   owned run; the `void [...]` that keeps the linter quiet has no counterpart.

use serde_json::{Map, Value};
use zc_json::utf16;

use super::workflow_runs::{
    WORKFLOW_RUNS_LIMITS, WorkflowRunState, WorkflowRunStatus, WorkflowRunUsage,
};
use super::workflow_runs_concurrency::reduce_run_started_concurrency;
use super::workflow_runs_eviction::workflow_run_tables_for_new_life;
use super::workflow_runs_holes::without_waiting_holes;
use super::workflow_runs_lineage::read_run_id_field;

/// The subagent model on the payload (canonical string `providerId/modelId[$reasoningLevel]`).
/// Out of bounds drops the whole entry instead of truncating it: a shortened model id is a
/// lie, better to show nothing.
fn read_subagent_model(value: Option<&Value>) -> Option<String> {
    let Some(Value::String(raw)) = value else {
        return None;
    };
    let text = raw.trim_matches(zc_json::number::is_js_whitespace);
    let length = utf16::len(text);
    (length > 0 && length <= WORKFLOW_RUNS_LIMITS.max_subagent_model_length)
        .then(|| text.to_string())
}

/// `run-started`: the run returns to running, the usage goes to zero, and the settlement
/// afterimage of the previous life is stripped.
///
/// Resume fix: the same runId may get `run-started` again (cancel, then resume, inside the
/// process). Spreading as is would leave the settlement afterimage of the previous life (error /
/// resultPreview) hanging on a running run: the clearing semantics of the journal side
/// (updateRunStatus clears the settlement on a non-terminal state) correspond on the projection
/// side to the stripping here. Pending escalation questions are the same kind of "afterimage of
/// the previous life", with even less reason to live than the settlement afterimage: those
/// questions hung on the parked deferred of the previous life and were rejected together with
/// `cancelAsk` at cancel time. In the new life the matching ask re-runs, the actor asks again,
/// and gets a **new qid**; keeping the old one would only make the side bar show a question
/// that never gets an answer and that nobody waits for any more. `resumable` is a settlement
/// fact of the previous life as well: once a resume starts running it is no longer resumable.
///
/// The usage is replaced as a whole by the zero object, so **the two counters of rejected
/// instances (`nodesUnlisted` / `nodesUnlistedSettled`) are zeroed with it**: exactly the
/// semantics they need (a re-arm sends the whole script prefix again, the cached settles of
/// completed instances and the queued of new ones; without zeroing, the steps "that did not
/// make the table" of two lives would be added together). See workflow-runs-caps.ts. For the
/// same reason `unlistedByPhase` is cleared (it says where the bound was spent in the previous
/// life), and **a run that overflowed has both tables cleared with it**: the rule and the
/// reason are in `workflowRunTablesForNewLife` of workflow-runs-eviction.ts.
///
/// `concurrency` is **not** among the stripped keys: it is no afterimage of a previous life but
/// the fact under which concurrency this run runs (both bounds), and the shared-bucket side is
/// even the process-level status quo. The rule is in workflow-runs-concurrency.ts.
/// `subagentModel` likewise, and harder: it is the condition the user set for this run, and the
/// re-arm of a resume carries the same value.
pub fn reduce_run_started(run: WorkflowRunState, payload: &Map<String, Value>) -> WorkflowRunState {
    let tables = workflow_run_tables_for_new_life(&run);
    // The lineage pointer arrives with `run-started` (the CLI derives it from the launch input
    // or the journal row); a re-arm carries the same value, so carrying it over is enough.
    let resumed_from =
        read_run_id_field(payload.get("resumedFrom")).or_else(|| run.resumed_from.clone());
    // The subagent model: the same family as `limit`, "this run's own condition" that only
    // arrives with this event. When unreadable it falls back to the known value: old CLIs do not
    // send this key, and wiping a model that is already shown is the worst of the degradations
    // (the run looks as if it changed model, when it merely lost a field). Absent means the
    // whole key is absent (not undefined).
    let subagent_model =
        read_subagent_model(payload.get("subagentModel")).or_else(|| run.subagent_model.clone());
    let mut rebased = run;
    rebased.error = None;
    rebased.result_preview = None;
    rebased.pending_questions = None;
    rebased.resumable = None;
    rebased.stop_reason = None;
    rebased.unlisted_by_phase = None;
    // The tables are replaced below, so they need not be cloned by the next call.
    rebased.actors = Vec::new();
    rebased.nodes = Vec::new();
    // Waiting holes are the same afterimage of the previous life as the parked questions
    // (workflow-runs-holes.ts): a resume re-running up to that station sends another
    // `hole-reached`; a filled hole is code wired into the run and is kept across lives.
    let mut next = without_waiting_holes(&rebased);
    if resumed_from.is_some() {
        next.resumed_from = resumed_from;
    }
    if subagent_model.is_some() {
        next.subagent_model = subagent_model;
    }
    next.status = WorkflowRunStatus::Running;
    next.usage = WorkflowRunUsage {
        spent_tokens: 0,
        nodes_used: 0,
        nodes_unlisted: None,
        nodes_unlisted_settled: None,
    };
    next.actors = tables.actors;
    next.nodes = tables.nodes;
    reduce_run_started_concurrency(next, payload)
}
