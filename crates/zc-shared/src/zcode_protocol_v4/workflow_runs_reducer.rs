//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-reducer.ts`: the pure reduction
//! of `workflowRuns`: one dwf progress event to the new `workflowRuns` state.
//!
//! It lives with workflow-runs.ts (the state schema) because they are two halves of one
//! vocabulary: the schema says "what the state looks like", this says "how an event moves it one
//! step". The reduction must have a single implementation: if it grew inside bootstrap's v4
//! product projection while the TUI also needs the same state, there would be two; it is
//! extracted to keep the **single clock** principle (workflow-runs.ts): the projection and the
//! TUI mirror may not each reduce their own copy.
//!
//! This module is pure: no Date.now, no randomness, no I/O. The **impure parts** of the
//! projection (the identity gate, the recordDynamicWorkflowRunProgress wiring, cold hydration
//! classification, emitting state.updated) stay in bootstrap.
//!
//! Dependency direction: contracts depend on shared. So the input event type is **structurally
//! defined** here instead of importing DynamicWorkflowRunProgressPayload of contracts; bootstrap
//! assigns the bounded contracts payload to WorkflowRunProgressEnvelope, and the assignment
//! itself is the compile-time gate that keeps the two shapes from drifting.
//!
//! Three **structural** facts from the engine's Boundary C are worth knowing before reading the
//! code, or a few places below look like fallbacks:
//!   1. The node phases are exactly the events the engine sends: queued / dispatched / executing
//!      / waiting / repairing / nudged / settled. `executing` / `waiting` are the driver's
//!      observations: the model request really went out / waiting for a process-level slot or
//!      backoff; the two alternate after dispatched.
//!   2. A completion hit short-circuit of a resume **sends node-settled directly**, without
//!      node-queued (asks in releaseCachedAsk / tryImportedSettle of scheduler.ts, world-reads in
//!      the replay and import hits of engine-world.ts). The ask one resends the birth facts
//!      (kind / actor / actorSeq / instructionsHead), the world-read one does not, and older
//!      journal rows do not either: so node.kind and the actor ref are optional, not forgotten.
//!   3. Run-level usage (docs/dynamic-workflow/authoring.md): `usage-updated` carries the total
//!      spent tokens directly; `nodesUsed` counts the first phase transition of `node-dispatched`
//!      (a replay of the same instance does not count again); there is no budget to back-compute
//!      from, nor a need for one.
//!
//! Differences from the TypeScript: runs are moved by value through the reduction; the envelope
//! is a serde struct; `limits` is an `Option<WorkflowRunEntryLimits>` (default the production
//! bounds).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::utf16;

use super::workflow_artifact::serialize_workflow_artifact;
use super::workflow_runs::{
    WORKFLOW_RUNS_LIMITS, WorkflowRunNode, WorkflowRunNodeKind, WorkflowRunNodeOutcome,
    WorkflowRunNodePhase, WorkflowRunPendingQuestion, WorkflowRunReport, WorkflowRunState,
    WorkflowRunStatus, WorkflowRunStopReason, WorkflowRunUsage, WorkflowRunsState,
};
use super::workflow_runs_actor_session::actors_with_transcript_session;
use super::workflow_runs_actor_status::with_derived_workflow_actor_statuses;
use super::workflow_runs_artifacts::{
    count_tagged_report, upsert_bounded_by_artifact_id, workflow_artifact_summary,
};
use super::workflow_runs_caps::{
    UnlistedInstanceEvent, count_unlisted_instance, discount_unlisted_instance,
    evict_for_entry_budget,
};
use super::workflow_runs_concurrency::{
    reduce_concurrency_changed, reduce_run_caps_changed, without_cooldown,
};
use super::workflow_runs_delta::{canonical_workflow_run, workflow_run_unchanged};
use super::workflow_runs_entries::{
    WorkflowInstanceRef, bounded_actor_name, bounded_phase_name, non_empty_string,
    workflow_actor_entry, workflow_instance_ref,
};
use super::workflow_runs_eviction::{
    InstanceRef, WorkflowNodeSeat, WorkflowRunEntryLimits, absorb_refused_actor,
    absorb_refused_settled_node, admits_new_entry, seat_workflow_node, with_room_for_actor,
};
use super::workflow_runs_holes::{reduce_hole_filled, reduce_hole_reached, without_waiting_holes};
use super::workflow_runs_lineage::{read_run_id_field, read_workflow_run_stop_reason};
use super::workflow_runs_node_progress::{carry_node_progress, reduce_node_progress};
use super::workflow_runs_phases::{reduce_phase_entered, reduce_run_launched};
use super::workflow_runs_started::reduce_run_started;
use super::workflow_runs_tables::{
    UpsertBoundedByInstanceOptions, upsert_bounded_by_instance, upsert_bounded_by_qid,
};
use crate::zcode_task_types_core::js_number_opt;

/// Node event to phase. Not `eventType.slice("node-".length)` (the event names happen to be the
/// phase names): an explicit table lets a reader see every node event and the phase it lands on
/// at a glance, and a future event does not depend on lucky string slicing.
fn node_event_phase(event_type: &str) -> Option<WorkflowRunNodePhase> {
    match event_type {
        "node-queued" => Some(WorkflowRunNodePhase::Queued),
        "node-dispatched" => Some(WorkflowRunNodePhase::Dispatched),
        "node-executing" => Some(WorkflowRunNodePhase::Executing),
        "node-waiting" => Some(WorkflowRunNodePhase::Waiting),
        "node-repairing" => Some(WorkflowRunNodePhase::Repairing),
        "node-nudged" => Some(WorkflowRunNodePhase::Nudged),
        "node-settled" => Some(WorkflowRunNodePhase::Settled),
        _ => None,
    }
}

/// The **structural** input of one workflow run progress event. The fields have the shape of
/// `DynamicWorkflowRunProgressPayload` of the contracts, but all of them are optional here: this
/// module does no schema validation and reduces incomplete input "as far as it goes" (a missing
/// runId / eventType makes the whole event invalid).
///
/// `actorSessionId` is a derived field the run service hangs **outside** the payload (see
/// toProgressPayload of dynamic-workflow-run-launch.ts): the deterministically minted actor
/// session id. It is not an observable fact of the engine, but without it downstream would have
/// to rebuild the contract on its own.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunProgressEnvelope {
    /// The run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// The CreateWorkflow tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The journal sequence.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub sequence: Option<f64>,
    /// The event type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
    /// The event payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
    /// The actor session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_session_id: Option<String>,
}

/// Reduces one progress event into the `workflowRuns` state key.
///
/// `None` means **no semantic change**: an invalid event (missing runId / eventType), or a replay
/// of the same event whose content is byte-identical. The caller decides from it not to emit
/// `state.updated` / not to refresh the UI; the revision therefore rises only on a real change
/// (an idempotent replay does not raise the revision).
///
/// An absent `previous` equals the empty state `{ revision: 0, runs: [] }`. `limits` is an
/// injection point only for tests, by default the production bounds (there is no second set of
/// bounds in production).
pub fn reduce_workflow_runs_state(
    previous: Option<&WorkflowRunsState>,
    envelope: &WorkflowRunProgressEnvelope,
    limits: Option<WorkflowRunEntryLimits>,
) -> Option<WorkflowRunsState> {
    let limits = limits.unwrap_or_default();
    let run_id = envelope.run_id.as_deref().filter(|id| !id.is_empty())?;
    let event_type = envelope.event_type.as_deref()?;
    let sequence = envelope.sequence.unwrap_or(0.0);
    let empty = Map::new();
    let payload = match &envelope.payload {
        Some(Value::Object(payload)) => payload,
        _ => &empty,
    };

    let prior = previous.cloned().unwrap_or_default();
    let existing = prior.runs.iter().find(|run| run.run_id == run_id);
    let base = existing.cloned().unwrap_or_else(|| WorkflowRunState {
        run_id: run_id.to_string(),
        tool_call_id: envelope.tool_call_id.clone().filter(|id| !id.is_empty()),
        status: WorkflowRunStatus::Pending,
        stop_reason: None,
        resumed_from: None,
        superseded_by: None,
        usage: WorkflowRunUsage {
            spent_tokens: 0,
            nodes_used: 0,
            nodes_unlisted: None,
            nodes_unlisted_settled: None,
        },
        error: None,
        resumable: None,
        result_preview: None,
        actors: Vec::new(),
        nodes: Vec::new(),
        reports: None,
        pending_questions: None,
        concurrency: None,
        concurrency_ceiling: None,
        subagent_model: None,
        artifacts: None,
        phases: None,
        current_phase: None,
        phase_names: None,
        phase_alongside: None,
        phase_holes: None,
        holes: None,
        unlisted_by_phase: None,
        truncated: None,
        last_event_sequence: sequence.max(0.0) as u64,
    });

    let base_sequence = base.last_event_sequence as f64;
    // Canonical key order (workflow-runs-delta.ts): the reduction advances by `{...run, newKey}`,
    // so newly appearing optional keys trail in **arrival order**, and the consumer side of the
    // key-level delta has no such history. Both sides reorder by schema order once, so that
    // `JSON.stringify(apply(prior, diff(prior, next))) === JSON.stringify(next)` holds byte for
    // byte.
    let next = canonical_workflow_run(apply_workflow_run_event(
        base,
        event_type,
        payload,
        &Derived {
            actor_session_id: envelope.actor_session_id.clone(),
            tool_call_id: envelope.tool_call_id.clone(),
            // Monotonic: a late / replayed event does not pull the water mark back.
            sequence: base_sequence.max(sequence).max(0.0) as u64,
            // The counters of refused instances are **added up** and have no identity to
            // deduplicate by, so only events that raised the water mark count (see
            // workflow-runs-caps.ts). The water mark is the value **before** this event.
            advances_water_mark: sequence > base_sequence,
            limits,
        },
    ));

    // Idempotence: no semantic change produces no delta (a replay of the same event does not
    // raise the revision). The criterion is a **structural** comparison rather than a
    // JSON.stringify of the whole run: the latter serializes the whole table on every event
    // (exactly the O(N) bytes this rework removes) and mistakes "different key order, same
    // content" for a change. It shares its criterion with the "did this key change" of the diff.
    if let Some(existing) = existing
        && workflow_run_unchanged(existing, &next)
    {
        return None;
    }

    let mut runs = prior.runs.clone();
    match runs.iter().position(|run| run.run_id == run_id) {
        Some(index) => runs[index] = next,
        None => runs.push(next),
    }
    // The latest ~8, evicting the oldest. The full facts of terminal runs stay in the journal
    // (the detail page gets them through the event log query). These two **cross-run** bounds
    // use the real constants and not the `limits` injection point: that one only exists to make
    // the tables of a single run small, and the run count and the entry budget are unrelated to
    // the injected rules.
    let bounded = if runs.len() > WORKFLOW_RUNS_LIMITS.max_runs {
        runs.split_off(runs.len() - WORKFLOW_RUNS_LIMITS.max_runs)
    } else {
        runs
    };
    // The entry budget takes another cut after the run count: 8 runs at their bounds together get
    // too close to the snapshot ceiling (workflow-runs-caps.ts).
    Some(WorkflowRunsState {
        revision: prior.revision + 1,
        runs: evict_for_entry_budget(bounded, run_id),
    })
}

struct Derived {
    actor_session_id: Option<String>,
    tool_call_id: Option<String>,
    sequence: u64,
    advances_water_mark: bool,
    limits: WorkflowRunEntryLimits,
}

fn to_instance_ref(reference: &WorkflowInstanceRef) -> InstanceRef {
    InstanceRef {
        site_id: reference.site_id.clone(),
        ordinal: reference.ordinal,
    }
}

fn apply_workflow_run_event(
    base: WorkflowRunState,
    event_type: &str,
    payload: &Map<String, Value>,
    derived: &Derived,
) -> WorkflowRunState {
    let mut run = base;
    if run.tool_call_id.as_deref().is_none_or(str::is_empty)
        && let Some(tool_call_id) = derived.tool_call_id.as_ref().filter(|id| !id.is_empty())
    {
        run.tool_call_id = Some(tool_call_id.clone());
    }
    run.last_event_sequence = derived.sequence;

    match event_type {
        // run-started: back to running, usage to zero, the settlement afterimage of the previous
        // life stripped, and this run's own concurrency bound recorded. The rules are in the
        // sibling workflow-runs-started.ts (the re-arm semantics of a resume are worth a whole
        // file header).
        "run-started" => reduce_run_started(run, payload),
        "actor-created" => reduce_actor_created(run, payload, derived),
        "node-queued" | "node-dispatched" | "node-executing" | "node-waiting"
        | "node-repairing" | "node-nudged" | "node-settled" => {
            reduce_node_event(run, event_type, payload, derived)
        }
        // node-progress: one turn of an ask was parsed (the driver sends one per parsed turn).
        //
        // **Not a lifecycle event**: it sets no phase, counts no step and does not touch actor
        // status, it only writes three readings onto that node. So it is deliberately not in the
        // group above and not in the node event table. The rules are in
        // workflow-runs-node-progress.ts.
        "node-progress" => match workflow_instance_ref(payload.get("instance")) {
            Some(reference) => reduce_node_progress(run, &reference, payload),
            None => run,
        },
        "report" => reduce_report(run, payload),
        // artifact-published: the script published a version of a **user-facing** artifact
        // through `artifact.*`, or declared a preset board. Successful content publishing and
        // preset declarations both go through here; cache hits do not resend (like report).
        //
        // Terminology: an artifact here is an output for the **user**. The "script top-level
        // return value" behind `resultPreview` is also called an artifact inside the engine and
        // is shown to the **model**; the two are unrelated. See workflow-artifacts.ts.
        //
        // Like report it **does not touch `nodes[]` or actor status**: artifact sites are in no
        // graph and have no node lifecycle events (not even node-settled, precisely so no
        // untracked node grows in the side pane). It counts no step either: delivering an
        // artifact is not "one more step run".
        //
        // The deduplication key is the **artifact id**, not the site instance: publishing the
        // same id again is a **new version**, which must overwrite the same card instead of
        // growing a second one. This is a different family from the three tables deduplicated by
        // (siteId, ordinal): two versions of one id come from two different site instances, and
        // deduplicating by instance would give two cards.
        "artifact-published" => {
            let Some(summary) = workflow_artifact_summary(payload.get("artifact")) else {
                return run;
            };
            let upserted = upsert_bounded_by_artifact_id(
                run.artifacts.as_deref().unwrap_or(&[]),
                summary,
                WORKFLOW_RUNS_LIMITS.max_artifacts,
            );
            run.artifacts = Some(upserted.list);
            if upserted.truncated {
                run.truncated = Some(true);
            }
            run
        }
        // artifact-failed: a content artifact publication was refused (file missing / out of
        // bounds / over the limit / store absent).
        //
        // **Deliberately changes no state.** A failed publication claims no id, no kind and no
        // version number (only completed rows claim them, or the live path would claim what the
        // resume path cannot: two ledgers). So there is nothing to upsert: a "failure card" for
        // an artifact that never existed would show the user a deliverable that does not exist,
        // while the script quite possibly caught it and had a subagent fix it and publish
        // successfully.
        //
        // The reader of this event is the **event log** (the audit surface of the detail page
        // pages through the journal, not through this reduction). The case is listed explicitly
        // instead of falling to default so "no state change" is a **visible decision**, not a
        // missing branch.
        "artifact-failed" => run,
        "usage-updated" => {
            // The event carries the total spent directly (the engine wrote
            // dwf_run.spent_tokens the line before emitting); absent keeps the known value.
            let Some(spent_tokens) = payload.get("spentTokens").and_then(Value::as_f64) else {
                return run;
            };
            run.usage.spent_tokens = spent_tokens.max(0.0) as u64;
            run
        }
        "escalation-raised" => reduce_escalation_raised(run, payload),
        // The main agent answered: that actor's turn continues in place and the question is no
        // longer owed.
        //
        // The answer itself **does not enter the projection**: it lives in the actor turn's
        // transcript as the tool result of `escalate` (replayed byte for byte on a cache hit);
        // here the question only needs to be struck off the "owed" table. The event log row still
        // carries the answer text; that is the audit surface, a different matter from the live
        // fact of "who is still owed".
        "escalation-resolved" => match non_empty_string(payload.get("qid")) {
            Some(qid) => without_pending_questions(run, |pending| pending.qid != qid),
            None => run,
        },
        // concurrency-changed: the process-level governor adjusted the cap of this run's provider
        // key. Nodes and actor status are not touched: the cap is a gate, not any node's
        // business. The rules are in workflow-runs-concurrency.ts.
        "concurrency-changed" => reduce_concurrency_changed(run, payload),
        // run-caps-changed: this run's own concurrency bound was changed **while it is in
        // flight** (a revision changing only `max_concurrency` takes effect in place, neither
        // stopping this run nor starting another; docs/dynamic-workflow/concurrency.md). The
        // payload has the shape of `run-started` and the rule is the same, so it lives with it in
        // workflow-runs-concurrency.ts. Nodes and actor status are not touched either.
        "run-caps-changed" => reduce_run_caps_changed(run, payload),
        // phase-entered / run-launched: the phase reductions are in the sibling
        // workflow-runs-phases.ts (the latter only carries the declared phase table).
        "phase-entered" => reduce_phase_entered(run, payload),
        "run-launched" => reduce_run_launched(run, payload),
        // hole-reached / hole-filled: holes parking and being filled
        // (docs/dynamic-workflow/presentation.md "Holes on the timeline"). Nodes / actors are not
        // touched, holes have no node rows; the rules are in the sibling workflow-runs-holes.ts.
        "hole-reached" => reduce_hole_reached(&run, payload),
        "hole-filled" => reduce_hole_filled(&run, payload),
        "run-settled" => reduce_run_settled(run, payload),
        // log / compaction are not steps and have no site id, so they only raise the water mark
        // (they only enter the event log, not the graph).
        _ => run,
    }
}

fn reduce_actor_created(
    run: WorkflowRunState,
    payload: &Map<String, Value>,
    derived: &Derived,
) -> WorkflowRunState {
    let Some(reference) = workflow_instance_ref(payload.get("actor")) else {
        return run;
    };
    // The birth phase (added 2026-09-09): `actor-created` is the actor's birth event, the stamp
    // only arrives here, and no later event can carry or rewrite it.
    let phase_name = bounded_phase_name(non_empty_string(payload.get("phaseName")).as_deref());
    let actor = workflow_actor_entry(
        &reference,
        payload.get("name"),
        phase_name.clone(),
        derived.actor_session_id.clone(),
        payload.get("model"),
    );
    let admit_new = admits_new_entry(&run, derived.advances_water_mark);
    // When the table is full, room is made for this live newcomer (workflow-runs-eviction.ts);
    // without room the new one is refused as before. A replayed event neither makes room nor
    // takes a seat (the latter only tightens on runs that **overflowed**, see admitsNewEntry).
    let seated = if derived.advances_water_mark {
        with_room_for_actor(run, &to_instance_ref(&reference), Some(derived.limits))
    } else {
        run
    };
    let upserted = upsert_bounded_by_instance(
        &seated.actors,
        actor,
        derived.limits.max_actors,
        Some(UpsertBoundedByInstanceOptions {
            admit_new: Some(admit_new),
        }),
    );
    let seated_truncated = seated.truncated == Some(true);
    // A refused subagent must be countable too: there is no run-level actor counter, and its
    // only trace is the cell of its birth phase.
    let mut absorbed = if upserted.truncated && derived.advances_water_mark {
        absorb_refused_actor(seated, phase_name.as_deref(), Some(derived.limits))
    } else {
        seated
    };
    absorbed.actors = upserted.list;
    if upserted.truncated || seated_truncated {
        absorbed.truncated = Some(true);
    }
    with_derived_workflow_actor_statuses(absorbed)
}

fn reduce_node_event(
    run: WorkflowRunState,
    event_type: &str,
    payload: &Map<String, Value>,
    derived: &Derived,
) -> WorkflowRunState {
    let Some(reference) = workflow_instance_ref(payload.get("instance")) else {
        return run;
    };
    let Some(phase) = node_event_phase(event_type) else {
        return run;
    };
    let cached = payload.get("cached") == Some(&Value::Bool(true));
    // There are two birth events (word for word the same rule as workflow-runs-caps.ts):
    // `node-queued`, and the `node-settled { cached: true }` sent directly on a replay hit. A run
    // that **overflowed** only accepts new keys brought by live birth events (see
    // admitsNewEntry): neither a replayed event nor an intermediate phase of an instance outside
    // the table may put it back in the table: it is already counted in nodesUnlisted, and listing
    // it again would both list and count it.
    let born = event_type == "node-queued" || (event_type == "node-settled" && cached);
    let actor_ref = workflow_instance_ref(payload.get("actor"));
    // A `node-dispatched` with birth facts (the activation of "Reduction" in
    // docs/dynamic-workflow/presentation.md): at the moment of dispatch the engine resends the
    // same facts this instance's `node-queued` and its subagent's `actor-created` carried, so an
    // instance outside the table can come back onto it, subagent and work together, **at the
    // moment it is dispatched**. Without an actor ref it is an old journal or a bare world-read
    // dispatch, handled as before.
    let dispatch_actor = match (&actor_ref, event_type) {
        (Some(actor_ref), "node-dispatched") => Some(workflow_actor_entry(
            actor_ref,
            payload.get("actorName"),
            bounded_phase_name(non_empty_string(payload.get("actorPhaseName")).as_deref()),
            derived.actor_session_id.clone(),
            payload.get("actorModel"),
        )),
        _ => None,
    };
    let admits_live = admits_new_entry(&run, derived.advances_water_mark);
    // The single entry for making room, the refusal of B2 and activation
    // (workflow-runs-eviction.ts).
    let seating = seat_workflow_node(
        run,
        &WorkflowNodeSeat {
            event_type: event_type.to_string(),
            ref_: to_instance_ref(&reference),
            actor_ref: actor_ref.as_ref().map(to_instance_ref),
            actor: dispatch_actor,
            born,
            advances_water_mark: derived.advances_water_mark,
        },
        Some(derived.limits),
    );
    let seated = seating.run;
    let previous_node = seated
        .nodes
        .iter()
        .find(|node| node.site_id == reference.site_id && node.ordinal == reference.ordinal)
        .cloned();
    let kind = match payload.get("kind").and_then(Value::as_str) {
        Some("ask") => Some(WorkflowRunNodeKind::Ask),
        Some("world-read") => Some(WorkflowRunNodeKind::WorldRead),
        _ => previous_node.as_ref().and_then(|node| node.kind),
    };
    // The birth phase name: the engine stamps it only on birth events: `node-queued`, and the
    // `node-settled { cached: true }` sent directly on a replay hit (that node has no queued; it
    // is the birth event). The other `node-*` events do not carry it and it is carried forward,
    // the same precedent as kind / actorSiteId above.
    let phase_name = bounded_phase_name(non_empty_string(payload.get("phaseName")).as_deref())
        .or_else(|| {
            previous_node
                .as_ref()
                .and_then(|node| node.phase_name.clone())
        });
    let outcome = match payload.get("outcome").and_then(Value::as_str) {
        Some("ok") => Some(WorkflowRunNodeOutcome::Ok),
        Some("failed") => Some(WorkflowRunNodeOutcome::Failed),
        Some("cancelled") => Some(WorkflowRunNodeOutcome::Cancelled),
        _ => None,
    };
    let (actor_site_id, actor_ordinal) = match &actor_ref {
        Some(actor_ref) => (Some(actor_ref.site_id.clone()), Some(actor_ref.ordinal)),
        None => match &previous_node {
            Some(previous) if previous.actor_site_id.is_some() => {
                (previous.actor_site_id.clone(), previous.actor_ordinal)
            }
            _ => (None, None),
        },
    };
    // The task summary and the progress readings: node-queued takes the payload, other events
    // carry forward, birth events clear the previous life's counters. The rules are in the
    // sibling workflow-runs-node-progress.ts (which also says why they must be carried
    // explicitly).
    let progress = carry_node_progress(event_type, payload, previous_node.as_ref());
    let node = WorkflowRunNode {
        site_id: reference.site_id.clone(),
        ordinal: reference.ordinal,
        kind,
        phase,
        outcome,
        cached: cached.then_some(true),
        actor_site_id,
        actor_ordinal,
        phase_name,
        instructions_head: progress.instructions_head,
        turn: progress.turn,
        tool_calls: progress.tool_calls,
        last_tool: progress.last_tool,
    };
    let upserted_nodes = upsert_bounded_by_instance(
        &seated.nodes,
        node.clone(),
        derived.limits.max_nodes,
        Some(UpsertBoundedByInstanceOptions {
            admit_new: Some(seating.admit_new),
        }),
    );
    // Steps: an instance's **first** dispatch counts one step. When the same node-dispatched is
    // replayed, previousNode is already in a phase after dispatched and does not count again: the
    // reduction must be idempotent (the top level judges "no change" by structural comparison).
    // An instance refused at the bound has no previousNode and counts as usual: the step count is
    // a run-level fact, not bound by the display bound. And precisely because it has no
    // previousNode, the phase deduplication does not work for it: replaying that dispatched would
    // push the step count ever higher (caught by the property test). So on a run that
    // **overflowed** this count follows the same rule as nodesUnlisted and only accepts events
    // that raised the water mark; below the bound every instance has its own row, the phase
    // deduplication suffices, and not a byte needs to change.
    let first_dispatch = event_type == "node-dispatched"
        && admits_live
        && previous_node
            .as_ref()
            .is_none_or(|previous| previous.phase == WorkflowRunNodePhase::Queued);
    // An instance back on the table is first subtracted from `nodesUnlisted`: listed and counted
    // at once, it would add one step too many.
    let restored = if seating.activated {
        discount_unlisted_instance(&seated.usage)
    } else {
        seated.usage.clone()
    };
    let mut counted = restored;
    if first_dispatch {
        counted.nodes_used += 1;
    }
    // The two counters of refused instances (workflow-runs-caps.ts): `upserted_nodes.truncated`
    // is exactly "this instance did not make it into the table"; the run-level truncated bit is
    // computed separately below, and the two must not be mixed.
    let usage = count_unlisted_instance(
        &counted,
        &UnlistedInstanceEvent {
            rejected: upserted_nodes.truncated,
            advances_water_mark: derived.advances_water_mark,
            event_type: event_type.to_string(),
            cached,
        },
    );
    let seated_truncated = seated.truncated == Some(true);
    let usage_changed = usage != seated.usage;
    // A refused instance **settled at birth**: the run-level count was recorded above; here its
    // birth phase cell is recorded, and the actor that cannot bring in its own node is removed by
    // the orphan rule (workflow-runs-eviction.ts).
    let mut absorbed = if upserted_nodes.truncated
        && derived.advances_water_mark
        && born
        && phase == WorkflowRunNodePhase::Settled
    {
        absorb_refused_settled_node(seated, &node, Some(derived.limits))
    } else {
        seated
    };
    // Which session holds the transcript (workflow-runs-actor-session.ts): the cache-hit
    // settlement and the dispatch each say it once.
    absorbed.actors = actors_with_transcript_session(
        std::mem::take(&mut absorbed.actors),
        event_type,
        payload,
        actor_ref.as_ref(),
        derived.actor_session_id.as_deref(),
    );
    if usage_changed {
        absorbed.usage = usage;
    }
    absorbed.nodes = upserted_nodes.list;
    if upserted_nodes.truncated || seated_truncated {
        absorbed.truncated = Some(true);
    }
    with_derived_workflow_actor_statuses(absorbed)
}

/// report: one progressive product `report(item)` of the script (the data source of the Results
/// area of the detail page).
///
/// It **deliberately does not touch `nodes[]`**: a report has no node-queued / node-settled
/// lifecycle, counting it would inflate the step count of a workflow that reports often (the
/// compact card and the task list read `settled/observed` from nodes), and would bring an
/// instance without any ordering meaning into the state overlay. Likewise it does not touch actor
/// status: it is no evidence that some actor is moving.
fn reduce_report(mut run: WorkflowRunState, payload: &Map<String, Value>) -> WorkflowRunState {
    let Some(reference) = workflow_instance_ref(payload.get("instance")) else {
        return run;
    };
    // The second argument of `report(item, artifactId)`: which preset board this entry feeds.
    // Absent means an ordinary report, and the counting branch below is skipped entirely.
    let artifact_id = non_empty_string(payload.get("artifactId"));
    let report = WorkflowRunReport {
        site_id: reference.site_id.clone(),
        ordinal: reference.ordinal,
        preview: workflow_report_preview(payload.get("item")),
        artifact_id: artifact_id.clone(),
    };
    let existing_reports = run.reports.clone().unwrap_or_default();
    // The deduplication key of the count is **the same** as the reports table's: (siteId,
    // ordinal). It must be checked **before** the upsert, or every entry "already exists"
    // afterwards. See count_tagged_report for why this check becomes inaccurate past the bound,
    // and why that direction of inaccuracy is safe.
    let first_sighting = !existing_reports
        .iter()
        .any(|item| item.site_id == reference.site_id && item.ordinal == reference.ordinal);
    // Upsert by (siteId, ordinal): on a script replay every report call runs again (the engine
    // silently skips the recorded one by the same key), so the same instance must land as the
    // same row, not two. The bound semantics are the same family as actors / nodes: refuse new
    // entries, update existing ones as usual, facts beyond the bound stay in the journal.
    let upserted = upsert_bounded_by_instance(
        &existing_reports,
        report,
        WORKFLOW_RUNS_LIMITS.max_reports,
        None,
    );
    // A tagged entry **still enters reports**: one channel, one limit; the tag is one more
    // destination, not a detour.
    let counted = match &artifact_id {
        Some(artifact_id) if first_sighting => {
            count_tagged_report(run.artifacts.as_deref(), artifact_id)
        }
        _ => run.artifacts.clone(),
    };
    run.reports = Some(upserted.list);
    if counted.is_some() {
        run.artifacts = counted;
    }
    if upserted.truncated {
        run.truncated = Some(true);
    }
    run
}

/// escalation: an actor escalates a blocking question to the main agent and waits for the
/// answer inside its own ask.
///
/// Like report it **does not touch `nodes[]` or actor status**: an escalation has no node
/// lifecycle and counts no step (waiting is not work, the same doctrine as the report
/// exemption). It must not flip the asking actor to idle either: that actor's ask is still
/// dispatched, and its status is still derived from the node phase; nothing changes here.
///
/// The deduplication key is `qid`, not the site instance: an escalation has no site identity.
/// An upsert (not a push) makes replays naturally idempotent: the same raised event again gives
/// a byte-identical table, and the top-level comparison returns null.
fn reduce_escalation_raised(
    mut run: WorkflowRunState,
    payload: &Map<String, Value>,
) -> WorkflowRunState {
    let qid = non_empty_string(payload.get("qid"));
    let question = non_empty_string(payload.get("question"));
    // qid is the identity and question the whole reason this record exists; without either
    // there is nothing to show, only the water mark rises.
    let (Some(qid), Some(question)) = (qid, question) else {
        return run;
    };
    // An unreadable actor ref does **not** drop the whole entry: the identity is qid, the actor
    // only an attribute. Hiding the question over a damaged ref would destroy exactly the only
    // fallback value "a stuck question must be visible" (the renderer has its own fallback
    // label).
    let actor_ref = workflow_instance_ref(payload.get("actor"));
    let actor_name = bounded_actor_name(non_empty_string(payload.get("actorName")).as_deref());
    let context = non_empty_string(payload.get("context"));
    // The asking moment can only come with the event: this module has no clock (the purity
    // convention of the file header). It is required on the event side, but events from replays
    // of old journals may lack it; absent, the field is left out and the renderer shows no wait
    // time.
    let asked_at = payload
        .get("askedAt")
        .and_then(Value::as_f64)
        .filter(|asked_at| asked_at.is_finite())
        .map(|asked_at| asked_at as i64);
    let pending = WorkflowRunPendingQuestion {
        qid,
        actor_site_id: actor_ref.as_ref().map(|actor| actor.site_id.clone()),
        actor_ordinal: actor_ref.as_ref().map(|actor| actor.ordinal),
        actor_name,
        question: bounded_question_text(&question),
        context: context.map(|context| bounded_question_text(&context)),
        asked_at,
    };
    let upserted = upsert_bounded_by_qid(
        run.pending_questions.as_deref().unwrap_or(&[]),
        pending,
        WORKFLOW_RUNS_LIMITS.max_pending_questions,
    );
    run.pending_questions = Some(upserted.list);
    if upserted.truncated {
        run.truncated = Some(true);
    }
    run
}

/// `String(value)` of JavaScript for a JSON value (`None` is undefined).
fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_string(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => {
            zc_json::number::to_js_string(number.as_f64().unwrap_or(f64::NAN))
        }
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(Some(other)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_string(),
    }
}

fn reduce_run_settled(run: WorkflowRunState, payload: &Map<String, Value>) -> WorkflowRunState {
    let status = payload.get("status");
    let message = match payload.get("error") {
        Some(Value::Object(error)) => error
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string),
        _ => None,
    };
    // A terminal state clears the parked questions: the truth is the in-process parked deferred,
    // and a terminal run by definition has nobody listening (cancel already made cancelAsk reject
    // them; when the process dies the whole registry goes with it and the `resolved` event never
    // comes). Keeping them would make the side bar show a question that can never be answered,
    // worse than showing nothing, because it reads like "someone is still waiting". The clearing
    // happens on **every** terminal state, completed included: a completed run that still holds
    // pending entries holds only an afterimage that will never have a sequel.
    // The cooldown is "until when new dispatches are frozen", and a terminal run dispatches
    // nothing any more; keeping it would only make the status header show a countdown without an
    // object. cap / ceiling stay: they are the historical fact of the concurrency this run ran
    // under. Parked holes share the fate of parked questions: the truth is the in-process
    // deferred, a terminal run has nobody waiting for the fill; filled ones stay.
    let mut cleared =
        without_waiting_holes(&without_cooldown(without_pending_questions(run, |_| false)));
    // Between waiting / completed of the three actor states the run being terminal decides, so a
    // terminal state derives again: an actor created but never asked turns from "waiting" into
    // "completed" the moment the run ends. Three terminal words; `stopReason` is carried only on
    // stopped, and the successor pointer only arrives with superseded (the card draws a "replaced
    // by run X" link from it).
    let status_text = status.and_then(Value::as_str);
    let carried_stop_reason = if status_text == Some("stopped") {
        read_workflow_run_stop_reason(payload.get("stopReason"))
    } else {
        None
    };
    let superseded_by = if carried_stop_reason == Some(WorkflowRunStopReason::Superseded) {
        read_run_id_field(payload.get("supersededBy"))
    } else {
        None
    };
    // In earlier journals the status of `run-settled` was the old words cancelled / failed. This
    // place used to "ignore everything" outside the closed set, so a cold replay left a long
    // stopped run in running: the card lit, Cancel clickable, and the backend with nothing to
    // cancel. Once the settlement event arrived, the run must never be alive again: an
    // unrecognized word settles as errored (not resumable, no Resume lit), the text is kept, and
    // when absent it says which word it was. The CLI's cold replay now mints settlements by row
    // (dynamic-workflow-run-replay.ts); this is the second gate on the wire.
    let terminal_status = match status_text {
        Some("completed") => Some(WorkflowRunStatus::Completed),
        Some("errored") => Some(WorkflowRunStatus::Errored),
        Some("stopped") => Some(WorkflowRunStatus::Stopped),
        _ => None,
    };
    let settled_message = if terminal_status.is_some() {
        message
    } else {
        Some(message.unwrap_or_else(|| {
            format!(
                "run settled with an unrecognized status: {}",
                js_string(status)
            )
        }))
    };
    cleared.status = terminal_status.unwrap_or(WorkflowRunStatus::Errored);
    if carried_stop_reason.is_some() {
        cleared.stop_reason = carried_stop_reason;
    }
    if superseded_by.is_some() {
        cleared.superseded_by = superseded_by;
    }
    if let Some(settled_message) = settled_message {
        cleared.error = Some(utf16::slice(
            &settled_message,
            0,
            WORKFLOW_RUNS_LIMITS.max_error_length as i64,
        ));
    }
    // Resumability is decided by the CLI on the payload (the same predicate as the resume gate);
    // it is only carried here, and present only when true.
    if payload.get("resumable") == Some(&Value::Bool(true)) {
        cleared.resumable = Some(true);
    }
    with_derived_workflow_actor_statuses(cleared)
}

/// Keeps the parked questions matching the predicate, and **removes the whole key when none is
/// left** (instead of leaving an empty array).
///
/// "Zero entries means the key is absent" is the protocol convention of this field (see the
/// schema comment), and the side bar then does not render the area at all. It is also the pivot
/// of idempotence: resolving a qid no longer in the table gives a byte-identical run object, and
/// the top-level comparison returns null: no revision raise, no UI refresh.
fn without_pending_questions(
    mut run: WorkflowRunState,
    keep: impl Fn(&WorkflowRunPendingQuestion) -> bool,
) -> WorkflowRunState {
    let Some(current) = run.pending_questions.take() else {
        return run;
    };
    let total = current.len();
    let remaining: Vec<WorkflowRunPendingQuestion> = current
        .into_iter()
        .filter(|pending| keep(pending))
        .collect();
    if remaining.len() == total || !remaining.is_empty() {
        run.pending_questions = Some(remaining);
    }
    run
}

fn bounded_with_ellipsis(text: &str, limit: usize) -> String {
    if utf16::len(text) <= limit {
        text.to_string()
    } else {
        format!("{}\u{2026}", utf16::slice(text, 0, limit as i64 - 1))
    }
}

/// The display bound of questions / context. The ellipsis makes truncation visible, the same
/// idiom as the report preview.
fn bounded_question_text(text: &str) -> String {
    bounded_with_ellipsis(text, WORKFLOW_RUNS_LIMITS.max_question_length)
}

/// The display preview of one report entry.
///
/// The serialization rule has **the same source** as the projection of the run artifact
/// (`serializeWorkflowArtifact`: strings as is, the rest pretty JSON; it used to live in contracts,
/// moved into this package with this reduction, and contracts re-export it), because the same
/// value appears both in the `<reports>` of the completion notification and in the Results area
/// of the detail page, and the two looking different is a bug. It is computed on the reduction
/// side rather than by the renderer: the preview is a **bounded** field on the protocol wire, and
/// copying the serialization contract into the UI layer would drift from the text in the
/// notification / TaskOutput some day.
fn workflow_report_preview(item: Option<&Value>) -> String {
    // The payload already went through boundDynamicWorkflowRunEventPayload (strings 2048 / depth
    // 6 / 32 keys), so the only way past the bound is "an object with many keys growing long as
    // pretty JSON". The ellipsis makes the truncation visible in the UI, so no protocol field per
    // entry is needed (the run-level truncated says "some entries did not get in", a different
    // matter).
    let text = serialize_workflow_artifact(item).unwrap_or_default();
    bounded_with_ellipsis(&text, WORKFLOW_RUNS_LIMITS.max_report_preview_length)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn envelope(sequence: f64, event_type: &str, payload: Value) -> WorkflowRunProgressEnvelope {
        WorkflowRunProgressEnvelope {
            run_id: Some("run-1".to_string()),
            tool_call_id: Some("tool-1".to_string()),
            sequence: Some(sequence),
            event_type: Some(event_type.to_string()),
            payload: Some(payload),
            actor_session_id: Some("session-a".to_string()),
        }
    }

    fn step(
        state: Option<WorkflowRunsState>,
        sequence: f64,
        event_type: &str,
        payload: Value,
    ) -> Option<WorkflowRunsState> {
        reduce_workflow_runs_state(
            state.as_ref(),
            &envelope(sequence, event_type, payload),
            None,
        )
    }

    #[test]
    fn reduces_a_run_and_is_idempotent() {
        let state = step(None, 1.0, "run-started", json!({})).expect("a change");
        assert_eq!(state.revision, 1);
        assert_eq!(state.runs[0].status, WorkflowRunStatus::Running);
        let state = step(
            Some(state),
            2.0,
            "actor-created",
            json!({"actor": {"siteId": "a", "ordinal": 0}, "name": "reader"}),
        )
        .expect("a change");
        let queued = json!({"instance": {"siteId": "n", "ordinal": 0},
            "actor": {"siteId": "a", "ordinal": 0}, "kind": "ask", "instructionsHead": "go"});
        let state = step(Some(state), 3.0, "node-queued", queued).expect("a change");
        let dispatched = json!({"instance": {"siteId": "n", "ordinal": 0},
            "actor": {"siteId": "a", "ordinal": 0}});
        let state = step(Some(state), 4.0, "node-dispatched", dispatched.clone()).expect("change");
        assert_eq!(state.runs[0].usage.nodes_used, 1);
        assert_eq!(
            state.runs[0].actors[0].status,
            super::super::workflow_runs::WorkflowRunActorStatus::Waiting
        );
        assert_eq!(
            state.runs[0].actors[0].session_id.as_deref(),
            Some("session-a")
        );
        assert_eq!(
            step(Some(state.clone()), 4.0, "node-dispatched", dispatched),
            None
        );
        let state = step(
            Some(state),
            5.0,
            "escalation-raised",
            json!({"qid": "q", "question": "why?"}),
        )
        .expect("a change");
        assert_eq!(
            state.runs[0].pending_questions.as_ref().map(Vec::len),
            Some(1)
        );
        let settled = step(
            Some(state),
            6.0,
            "run-settled",
            json!({"status": "cancelled"}),
        )
        .expect("a change");
        let run = &settled.runs[0];
        assert_eq!(run.status, WorkflowRunStatus::Errored);
        assert_eq!(run.pending_questions, None);
        assert_eq!(
            run.error.as_deref(),
            Some("run settled with an unrecognized status: cancelled")
        );
        assert!(
            reduce_workflow_runs_state(None, &WorkflowRunProgressEnvelope::default(), None)
                .is_none()
        );
    }

    #[test]
    fn report_preview_and_question_bounds() {
        assert_eq!(workflow_report_preview(Some(&json!("text"))), "text");
        assert_eq!(workflow_report_preview(None), "");
        let long = "x".repeat(3000);
        let bounded = bounded_question_text(&long);
        assert_eq!(
            utf16::len(&bounded),
            WORKFLOW_RUNS_LIMITS.max_question_length
        );
        assert!(bounded.ends_with('\u{2026}'));
        assert_eq!(js_string(Some(&json!([1, null, "a"]))), "1,,a");
        assert_eq!(js_string(None), "undefined");
    }
}

/// The port of test/zcodeProtocolV4WorkflowRunsReducer.test.ts. Ported so far: the first
/// describe block ("per-event reduction", 17 cases); the other blocks are listed as not ported
/// in lanes/q1/STATUS.md.
#[cfg(test)]
mod typescript_reducer_tests {
    use serde_json::json;

    use super::*;
    use crate::zcode_protocol_v4::workflow_runs::{
        WORKFLOW_RUNS_LIMITS, workflow_runs_state_schema,
    };

    const RUN_ID: &str = "dwfrun-1";

    /// `progressLog()`: envelopes with a sequence that rises per call, like the journal.
    struct ProgressLog {
        run_id: String,
        sequence: f64,
    }

    impl ProgressLog {
        fn new() -> Self {
            Self {
                run_id: RUN_ID.to_owned(),
                sequence: -1.0,
            }
        }

        fn ev(&mut self, event_type: &str, payload: Value) -> WorkflowRunProgressEnvelope {
            self.sequence += 1.0;
            WorkflowRunProgressEnvelope {
                run_id: Some(self.run_id.clone()),
                tool_call_id: Some("tc-1".to_owned()),
                sequence: Some(self.sequence),
                event_type: Some(event_type.to_owned()),
                payload: Some(payload),
                actor_session_id: None,
            }
        }
    }

    /// `started(caps)`.
    fn started(caps: Value) -> Value {
        json!({"caps": caps, "runId": RUN_ID})
    }

    fn default_started() -> Value {
        started(json!({"maxConcurrency": 4}))
    }

    /// `reduceAll`: a `None` (no change) keeps the previous state.
    fn reduce_all(
        envelopes: &[WorkflowRunProgressEnvelope],
        initial: Option<WorkflowRunsState>,
    ) -> Option<WorkflowRunsState> {
        let mut state = initial;
        for envelope in envelopes {
            if let Some(next) = reduce_workflow_runs_state(state.as_ref(), envelope, None) {
                state = Some(next);
            }
        }
        state
    }

    /// `step`: an event that must change the state.
    fn step(
        state: Option<&WorkflowRunsState>,
        envelope: &WorkflowRunProgressEnvelope,
    ) -> WorkflowRunsState {
        reduce_workflow_runs_state(state, envelope, None)
            .unwrap_or_else(|| panic!("the event should change the state: {envelope:?}"))
    }

    fn envelope(value: Value) -> WorkflowRunProgressEnvelope {
        serde_json::from_value(value).expect("an envelope")
    }

    fn as_json(state: &Option<WorkflowRunsState>) -> Value {
        serde_json::to_value(state).expect("serializes")
    }

    fn passes_schema(state: &Option<WorkflowRunsState>) -> bool {
        workflow_runs_state_schema()
            .safe_parse(&as_json(state))
            .success
    }

    #[test]
    fn run_started_creates_a_running_entry() {
        let mut log = ProgressLog::new();
        let state = reduce_workflow_runs_state(
            None,
            &log.ev("run-started", started(json!({"maxConcurrency": 2}))),
            None,
        );
        assert_eq!(
            as_json(&state),
            json!({"revision": 1, "runs": [{"runId": RUN_ID, "toolCallId": "tc-1",
                "status": "running", "usage": {"spentTokens": 0, "nodesUsed": 0},
                "actors": [], "nodes": [], "lastEventSequence": 0}]})
        );
        assert!(passes_schema(&state));
    }

    #[test]
    fn node_phases_upsert_by_site_and_ordinal() {
        let mut log = ProgressLog::new();
        let events = vec![
            log.ev("run-started", default_started()),
            log.ev(
                "node-queued",
                json!({"instance": {"siteId": "ask#1", "ordinal": 1},
                "kind": "ask", "actor": {"siteId": "actor#1", "ordinal": 1}}),
            ),
            log.ev(
                "node-dispatched",
                json!({"instance": {"siteId": "ask#1", "ordinal": 1}}),
            ),
            log.ev(
                "node-repairing",
                json!({"instance": {"siteId": "ask#1", "ordinal": 1},
                "attempt": 1}),
            ),
            log.ev(
                "node-settled",
                json!({"instance": {"siteId": "ask#1", "ordinal": 1},
                "outcome": "ok"}),
            ),
        ];
        let state = reduce_all(&events, None);
        // kind and the actor come only with queued; later phases inherit them.
        assert_eq!(
            as_json(&state)["runs"][0]["nodes"],
            json!([{"siteId": "ask#1", "ordinal": 1, "kind": "ask", "phase": "settled",
                "outcome": "ok", "actorSiteId": "actor#1", "actorOrdinal": 1}])
        );
    }

    #[test]
    fn cached_hits_settle_without_queued() {
        let mut log = ProgressLog::new();
        let events = vec![
            log.ev("run-started", default_started()),
            log.ev(
                "node-settled",
                json!({"instance": {"siteId": "world-read#1", "ordinal": 1},
                "outcome": "ok", "cached": true}),
            ),
        ];
        assert_eq!(
            as_json(&reduce_all(&events, None))["runs"][0]["nodes"],
            json!([{"siteId": "world-read#1", "ordinal": 1, "phase": "settled", "outcome": "ok",
                "cached": true}])
        );
    }

    fn dispatched(log: &mut ProgressLog, site_id: &str) -> Vec<WorkflowRunProgressEnvelope> {
        vec![
            log.ev(
                "node-queued",
                json!({"instance": {"siteId": site_id, "ordinal": 1},
                "kind": "ask", "actor": {"siteId": "actor#1", "ordinal": 1}}),
            ),
            log.ev(
                "node-dispatched",
                json!({"instance": {"siteId": site_id, "ordinal": 1}}),
            ),
        ]
    }

    #[test]
    fn usage_takes_spent_tokens_and_counts_first_dispatches() {
        let mut log = ProgressLog::new();
        let mut events = vec![
            log.ev("run-started", default_started()),
            log.ev(
                "actor-created",
                json!({"actor": {"siteId": "actor#1", "ordinal": 1}}),
            ),
        ];
        events.extend(dispatched(&mut log, "ask#1"));
        events.push(log.ev("usage-updated", json!({"spentTokens": 1234})));
        events.extend(dispatched(&mut log, "ask#2"));
        events.extend(dispatched(&mut log, "ask#3"));
        events.push(log.ev("usage-updated", json!({"spentTokens": 2000})));
        assert_eq!(
            as_json(&reduce_all(&events, None))["runs"][0]["usage"],
            json!({"spentTokens": 2000, "nodesUsed": 3})
        );
    }

    #[test]
    fn dispatch_replays_count_once_and_empty_usage_keeps_the_value() {
        let mut log = ProgressLog::new();
        let instance = json!({"siteId": "ask#1", "ordinal": 1});
        let events = vec![
            log.ev("run-started", default_started()),
            log.ev("node-queued", json!({"instance": instance, "kind": "ask"})),
            log.ev("node-dispatched", json!({"instance": instance})),
            log.ev("node-dispatched", json!({"instance": instance})),
            log.ev("node-executing", json!({"instance": instance})),
            log.ev("usage-updated", json!({"spentTokens": 9})),
            log.ev("usage-updated", json!({})),
        ];
        assert_eq!(
            as_json(&reduce_all(&events, None))["runs"][0]["usage"],
            json!({"spentTokens": 9, "nodesUsed": 1})
        );
    }

    #[test]
    fn run_settled_truncates_the_error() {
        let mut log = ProgressLog::new();
        let long = "长".repeat(WORKFLOW_RUNS_LIMITS.max_error_length + 50);
        let events = vec![
            log.ev("run-started", default_started()),
            log.ev(
                "run-settled",
                json!({"status": "errored",
                "error": {"code": "ReportCapExceeded", "message": long}}),
            ),
        ];
        let state = reduce_all(&events, None);
        let run = &as_json(&state)["runs"][0];
        assert_eq!(run["status"], json!("errored"));
        assert_eq!(
            utf16::len(run["error"].as_str().expect("error")),
            WORKFLOW_RUNS_LIMITS.max_error_length
        );
        assert!(passes_schema(&state));
    }

    #[test]
    fn unknown_settled_status_errors_without_resume() {
        let mut log = ProgressLog::new();
        let events = vec![
            log.ev("run-started", default_started()),
            log.ev("run-settled", json!({"status": "exploded"})),
        ];
        let state = reduce_all(&events, None);
        let run = &as_json(&state)["runs"][0];
        assert_eq!(run["status"], json!("errored"));
        assert!(run["error"].as_str().expect("error").contains("exploded"));
        assert!(run.get("resumable").is_none());
        assert!(passes_schema(&state));
    }

    #[test]
    fn legacy_settled_words_error_with_their_message() {
        for status in ["cancelled", "failed"] {
            let mut log = ProgressLog::new();
            let events = vec![
                log.ev("run-started", default_started()),
                log.ev(
                    "run-settled",
                    json!({"status": status,
                    "error": {"code": "DriverError", "message": "old words"}}),
                ),
            ];
            let run = &as_json(&reduce_all(&events, None))["runs"][0];
            assert_eq!(run["status"], json!("errored"), "{status}");
            assert_eq!(run["error"], json!("old words"), "{status}");
        }
    }

    #[test]
    fn restarting_a_run_clears_error_and_stop_reason() {
        let mut log = ProgressLog::new();
        let events = vec![
            log.ev("run-started", default_started()),
            log.ev(
                "run-settled",
                json!({"status": "stopped", "stopReason": "interrupted",
                "error": {"code": "Interrupted", "message": "owner exited"}}),
            ),
            log.ev("run-started", default_started()),
        ];
        let state = as_json(&reduce_all(&events, None));
        assert_eq!(state["runs"].as_array().map(Vec::len), Some(1));
        let run = &state["runs"][0];
        assert_eq!(run["runId"], json!(RUN_ID));
        assert_eq!(run["status"], json!("running"));
        assert!(run.get("error").is_none());
        assert!(run.get("stopReason").is_none());
    }

    #[test]
    fn log_events_only_raise_the_sequence() {
        let mut log = ProgressLog::new();
        let events = vec![
            log.ev("run-started", default_started()),
            log.ev("log", json!({"message": "开始"})),
        ];
        let run = &as_json(&reduce_all(&events, None))["runs"][0];
        assert_eq!(run["nodes"], json!([]));
        assert_eq!(run["actors"], json!([]));
        assert_eq!(run["lastEventSequence"], json!(1));
    }

    #[test]
    fn envelopes_without_run_id_or_event_type_are_invalid() {
        assert_eq!(
            reduce_workflow_runs_state(
                None,
                &envelope(json!({"eventType": "run-started", "sequence": 0})),
                None
            ),
            None
        );
        assert_eq!(
            reduce_workflow_runs_state(
                None,
                &envelope(json!({"runId": RUN_ID, "sequence": 0})),
                None
            ),
            None
        );
    }

    #[test]
    fn unlocatable_instances_and_actors_only_raise_the_watermark() {
        let mut log = ProgressLog::new();
        let events = vec![
            log.ev("run-started", default_started()),
            log.ev(
                "node-queued",
                json!({"instance": {"siteId": "ask#1"}, "kind": "ask"}),
            ),
            log.ev(
                "actor-created",
                json!({"actor": {"ordinal": 1}, "name": "planner"}),
            ),
        ];
        let run = &as_json(&reduce_all(&events, None))["runs"][0];
        assert_eq!(run["nodes"], json!([]));
        assert_eq!(run["actors"], json!([]));
        assert_eq!(run["lastEventSequence"], json!(2));
    }

    #[test]
    fn long_actor_names_are_cut_to_the_wire_bound() {
        let mut log = ProgressLog::new();
        let long_name = format!("reader-{}", "sections-x.tex+".repeat(12));
        assert!(long_name.len() > WORKFLOW_RUNS_LIMITS.max_actor_name_length);
        let actor = json!({"siteId": "actor#1", "ordinal": 6});
        let events = vec![
            log.ev("run-started", default_started()),
            log.ev("actor-created", json!({"actor": actor, "name": long_name})),
            log.ev(
                "escalation-raised",
                json!({"qid": "q-1", "question": "路径读不到",
                "actor": actor, "actorName": long_name}),
            ),
        ];
        let state = reduce_all(&events, None);
        let cut = &long_name[..WORKFLOW_RUNS_LIMITS.max_actor_name_length];
        let run = &as_json(&state)["runs"][0];
        assert_eq!(run["actors"][0]["name"], json!(cut));
        assert_eq!(run["pendingQuestions"][0]["actorName"], json!(cut));
        assert!(passes_schema(&state));
    }

    #[test]
    fn a_first_event_other_than_run_started_lands_pending() {
        let state = reduce_workflow_runs_state(
            None,
            &envelope(json!({"runId": RUN_ID, "sequence": 7, "eventType": "log",
                "payload": {"message": "中途接入"}})),
            None,
        );
        let run = &as_json(&state)["runs"][0];
        assert_eq!(run["status"], json!("pending"));
        assert_eq!(run["lastEventSequence"], json!(7));
        assert!(run.get("toolCallId").is_none());
    }

    #[test]
    fn tool_call_id_is_filled_once_and_never_rewritten() {
        let first = step(
            None,
            &envelope(
                json!({"runId": RUN_ID, "sequence": 0, "eventType": "run-started",
                "payload": default_started()}),
            ),
        );
        assert!(
            as_json(&Some(first.clone()))["runs"][0]
                .get("toolCallId")
                .is_none()
        );
        let with_tool = step(
            Some(&first),
            &envelope(
                json!({"runId": RUN_ID, "toolCallId": "tc-late", "sequence": 1,
                "eventType": "log", "payload": {}}),
            ),
        );
        assert_eq!(
            as_json(&Some(with_tool.clone()))["runs"][0]["toolCallId"],
            json!("tc-late")
        );
        let relabeled = step(
            Some(&with_tool),
            &envelope(
                json!({"runId": RUN_ID, "toolCallId": "tc-other", "sequence": 2,
                "eventType": "log", "payload": {}}),
            ),
        );
        assert_eq!(
            as_json(&Some(relabeled))["runs"][0]["toolCallId"],
            json!("tc-late")
        );
    }
}
