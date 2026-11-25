//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-delta.ts`: key-level increments
//! of `workflowRuns`: diff (producer side), apply (consumer side) and the canonical key order.
//!
//! Why it exists: `workflowRuns` is a **high-frequency** state key, while `state.updated` means
//! key-level whole replacement. One engine event changes one node yet resends the whole table:
//! O(N) bytes per event, O(N^2) over a run. Nodes / subagents pressed down to 256 and wide
//! fan-outs silently losing instances at the bound all came from here. This module computes
//! "what this step changed", so the bytes on the wire are proportional to the **change**, not to
//! the state size.
//!
//! Three structural facts, known before reading the code below, or some places look like
//! fallbacks:
//!   1. the reducer only **evicts** terminal entries when a table is full and never reorders
//!      (workflow-runs-eviction.ts). So the fast path of diff still compares aligned by index,
//!      and only falls back to the keyed path to compute "which ones left" when they do not
//!      align; a real reordering it cannot recognise and can only resend the whole key (resync);
//!   2. the reducer only builds a new object for **the run that changed** (in TypeScript); here
//!      unchanged runs and entries are simply equal values;
//!   3. correctness never depends on references: equality is always structural.
//!
//! Contract (pinned by property tests in TypeScript): for any reducer-produced pair
//! (prior, next), applying `diff(prior, next)` to a snapshot holding prior gives exactly next.
//!
//! Differences from the TypeScript:
//! - Runs are typed structs, so the canonical key order is the struct field order and
//!   [`canonical_workflow_run`] returns its input; there are no keys outside the schema.
//! - Header comparison, patching and clearing work on the JSON object of the header (built from
//!   the run without its two tables), keyed by [`WORKFLOW_RUN_HEADER_KEYS`]; the required header
//!   keys are derived from the schema (`accepts_undefined`), as in the TypeScript.
//! - `workflowRunEntryKey` takes any [`WorkflowRunEntry`] (actors, nodes, entry refs).
//! - `applyWorkflowRun*` take the state by reference and return a new state; the reference
//!   identities the TypeScript preserves for GUI memoization have no Rust counterpart.
//! - The defaulted `limits` parameter is `Option<WorkflowRunWireBounds>`.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde_json::{Map, Value};

use crate::zcode_protocol_v4::delta::{
    ConversationDelta, StatePatch, StateUpdatedDelta, StateUpdatedOp, WorkflowRunEntryRef,
    WorkflowRunHeader, WorkflowRunHeaderKey, WorkflowRunHeaderPatch, WorkflowRunRemovedDelta,
    WorkflowRunRemovedOp, WorkflowRunUpdatedDelta, WorkflowRunUpdatedOp,
};
use crate::zcode_protocol_v4::workflow_runs::{
    WORKFLOW_RUNS_LIMITS, WorkflowRunActor, WorkflowRunNode, WorkflowRunState, WorkflowRunsState,
    workflow_run_schema,
};

/// The header keys = the run minus the two tables synced by (siteId, ordinal), in schema
/// declaration order (`WORKFLOW_RUN_HEADER_KEYS`).
pub const WORKFLOW_RUN_HEADER_KEYS: [WorkflowRunHeaderKey; 25] = WorkflowRunHeaderKey::ALL;

/// The wire names of the header keys, in order.
fn header_key_names() -> &'static [(WorkflowRunHeaderKey, String)] {
    static NAMES: OnceLock<Vec<(WorkflowRunHeaderKey, String)>> = OnceLock::new();
    NAMES.get_or_init(|| {
        WORKFLOW_RUN_HEADER_KEYS
            .iter()
            .map(|key| {
                let name = serde_json::to_value(key)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_string))
                    .expect("a header key serializes to its name");
                (*key, name)
            })
            .collect()
    })
}

fn header_key_name(key: WorkflowRunHeaderKey) -> &'static str {
    header_key_names()
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map(|(_, name)| name.as_str())
        .expect("every header key has a name")
}

/// The **required** header keys, also derived from the schema (a field that accepts
/// `undefined` may be absent). Used in one place only: deciding whether the header of a
/// `workflowRun.updated` qualifies to make an unknown run **born**.
fn workflow_run_required_header_keys() -> &'static [String] {
    static REQUIRED: OnceLock<Vec<String>> = OnceLock::new();
    REQUIRED.get_or_init(|| {
        let schema = workflow_run_schema();
        let shape = schema.shape().unwrap_or(&[]);
        header_key_names()
            .iter()
            .filter(|(_, name)| {
                shape
                    .iter()
                    .find(|(field, _)| field == name)
                    .is_some_and(|(_, field)| !field.accepts_undefined())
            })
            .map(|(_, name)| name.clone())
            .collect()
    })
}

/// An entry of the two instance tables: identified by site id x ordinal.
pub trait WorkflowRunEntry {
    /// The site id.
    fn site_id(&self) -> &str;
    /// The ordinal.
    fn ordinal(&self) -> u64;
}

impl WorkflowRunEntry for WorkflowRunActor {
    fn site_id(&self) -> &str {
        &self.site_id
    }
    fn ordinal(&self) -> u64 {
        self.ordinal
    }
}

impl WorkflowRunEntry for WorkflowRunNode {
    fn site_id(&self) -> &str {
        &self.site_id
    }
    fn ordinal(&self) -> u64 {
        self.ordinal
    }
}

impl WorkflowRunEntry for WorkflowRunEntryRef {
    fn site_id(&self) -> &str {
        &self.site_id
    }
    fn ordinal(&self) -> u64 {
        self.ordinal
    }
}

/// The dedupe key of the two instance tables. Separated by `\0` for exactly the reducer's
/// reason: ("a", 12) and ("a1", 2) must not collide.
pub fn workflow_run_entry_key(entry: &impl WorkflowRunEntry) -> String {
    format!("{}\0{}", entry.site_id(), entry.ordinal())
}

/// Rebuilds a run in the canonical key order. The canonical order is the schema declaration
/// order, which is the field order of [`WorkflowRunState`], so the typed run is already
/// canonical and comes back unchanged.
pub fn canonical_workflow_run(run: WorkflowRunState) -> WorkflowRunState {
    run
}

/// Structural equality of JSON values: key order does not count, and numbers compare by value
/// (`1` equals `1.0`, as in JavaScript).
pub fn json_value_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| json_value_equal(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| {
                    right
                        .get(key)
                        .is_some_and(|other| json_value_equal(value, other))
                })
        }
        _ => a == b,
    }
}

/// The reducer's idempotence test: replaying the same event without a content change produces
/// no delta and does not raise the revision.
pub fn workflow_run_unchanged(previous: &WorkflowRunState, next: &WorkflowRunState) -> bool {
    previous == next
}

/// Whether a header qualifies to make an **unknown run born**: no required key is missing.
///
/// Only the "birth" branch of diff builds a complete header: in increments of an existing run
/// `runId` never changes and is therefore never in the patch, so merging several increments
/// (coalesce rule 6) can **never assemble** a complete header either. That invariant is the
/// pivot that makes the merge rule hold: a merge cannot turn two no-ops on an unknown run into a
/// birth out of nothing.
pub fn is_complete_workflow_run_header(header: &Value) -> bool {
    let Value::Object(record) = header else {
        return false;
    };
    workflow_run_required_header_keys()
        .iter()
        .all(|key| record.get(key).is_some_and(|value| !value.is_null()))
}

fn header_of(run: &WorkflowRunState) -> WorkflowRunHeader {
    WorkflowRunHeader {
        run_id: run.run_id.clone(),
        tool_call_id: run.tool_call_id.clone(),
        status: run.status,
        stop_reason: run.stop_reason,
        resumed_from: run.resumed_from.clone(),
        superseded_by: run.superseded_by.clone(),
        usage: run.usage.clone(),
        error: run.error.clone(),
        resumable: run.resumable,
        result_preview: run.result_preview.clone(),
        reports: run.reports.clone(),
        pending_questions: run.pending_questions.clone(),
        concurrency: run.concurrency.clone(),
        concurrency_ceiling: run.concurrency_ceiling,
        subagent_model: run.subagent_model.clone(),
        artifacts: run.artifacts.clone(),
        phases: run.phases.clone(),
        current_phase: run.current_phase.clone(),
        phase_names: run.phase_names.clone(),
        phase_alongside: run.phase_alongside.clone(),
        phase_holes: run.phase_holes.clone(),
        holes: run.holes.clone(),
        unlisted_by_phase: run.unlisted_by_phase.clone(),
        truncated: run.truncated,
        last_event_sequence: run.last_event_sequence,
    }
}

fn run_from(
    header: WorkflowRunHeader,
    actors: Vec<WorkflowRunActor>,
    nodes: Vec<WorkflowRunNode>,
) -> WorkflowRunState {
    WorkflowRunState {
        run_id: header.run_id,
        tool_call_id: header.tool_call_id,
        status: header.status,
        stop_reason: header.stop_reason,
        resumed_from: header.resumed_from,
        superseded_by: header.superseded_by,
        usage: header.usage,
        error: header.error,
        resumable: header.resumable,
        result_preview: header.result_preview,
        actors,
        nodes,
        reports: header.reports,
        pending_questions: header.pending_questions,
        concurrency: header.concurrency,
        concurrency_ceiling: header.concurrency_ceiling,
        subagent_model: header.subagent_model,
        artifacts: header.artifacts,
        phases: header.phases,
        current_phase: header.current_phase,
        phase_names: header.phase_names,
        phase_alongside: header.phase_alongside,
        phase_holes: header.phase_holes,
        holes: header.holes,
        unlisted_by_phase: header.unlisted_by_phase,
        truncated: header.truncated,
        last_event_sequence: header.last_event_sequence,
    }
}

fn object_of(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn header_map(run: &WorkflowRunState) -> Map<String, Value> {
    object_of(serde_json::to_value(header_of(run)).unwrap_or(Value::Null))
}

fn patch_map(patch: Option<&WorkflowRunHeaderPatch>) -> Map<String, Value> {
    patch
        .map(|patch| object_of(serde_json::to_value(patch).unwrap_or(Value::Null)))
        .unwrap_or_default()
}

fn patch_from_map(map: Map<String, Value>) -> WorkflowRunHeaderPatch {
    serde_json::from_value(Value::Object(map))
        .expect("a map of header values reads back as a header patch")
}

fn resync(next: &WorkflowRunsState) -> Vec<ConversationDelta> {
    vec![ConversationDelta::StateUpdated(Box::new(
        StateUpdatedDelta {
            op: StateUpdatedOp::Value,
            patch: StatePatch {
                workflow_runs: Some(next.clone()),
                ..StatePatch::default()
            },
        },
    ))]
}

/// The key-level increments between two workflowRuns states.
///
/// There is only one fallback: an unrecognisable structural change (entries deleted or
/// reordered, see fact 1 of the module header) or "no op at all but the revision moved" resends
/// the whole key as one `state.updated`. That is fully legal in the protocol (key-level whole
/// replacement), a barrier in coalesce, and only costs the bytes of before this change.
pub fn diff_workflow_runs_state(
    prior: Option<&WorkflowRunsState>,
    next: &WorkflowRunsState,
) -> Vec<ConversationDelta> {
    let prior_runs: &[WorkflowRunState] = prior.map_or(&[], |prior| &prior.runs);
    let next_ids: HashSet<&str> = next.runs.iter().map(|run| run.run_id.as_str()).collect();
    let mut ops: Vec<ConversationDelta> = Vec::new();
    // Evictions first, in prior order: the client removes the departed runs first, and the
    // remaining increments all act on the living table.
    for run in prior_runs {
        if next_ids.contains(run.run_id.as_str()) {
            continue;
        }
        ops.push(ConversationDelta::WorkflowRunRemoved(Box::new(
            WorkflowRunRemovedDelta {
                op: WorkflowRunRemovedOp::Value,
                run_id: run.run_id.clone(),
                revision: next.revision,
            },
        )));
    }
    let prior_by_id: HashMap<&str, &WorkflowRunState> = prior_runs
        .iter()
        .map(|run| (run.run_id.as_str(), run))
        .collect();
    for run in &next.runs {
        let before = prior_by_id.get(run.run_id.as_str()).copied();
        if before == Some(run) {
            continue;
        }
        match diff_workflow_run(before, run, next.revision) {
            RunDiff::Resync => return resync(next),
            RunDiff::Updated(op) => ops.push(ConversationDelta::WorkflowRunUpdated(op)),
            RunDiff::Unchanged => {}
        }
    }
    // No op at all but the revision changed: the container version has no carrier of its own,
    // only a whole-key resend can say it. The reducer produces no such input (it returns null
    // without a change), so production never reaches this.
    let prior_revision = prior.map_or(-1, |prior| prior.revision as i64);
    if ops.is_empty() && prior_revision != next.revision as i64 {
        return resync(next);
    }
    ops
}

/// The increment of one run.
enum RunDiff {
    /// No change.
    Unchanged,
    /// An unrecognisable structural change (resend the whole key).
    Resync,
    /// An increment.
    Updated(Box<WorkflowRunUpdatedDelta>),
}

fn diff_workflow_run(
    before: Option<&WorkflowRunState>,
    run: &WorkflowRunState,
    revision: u64,
) -> RunDiff {
    let source = header_map(run);
    let Some(before) = before else {
        // Birth: the whole header (including runId, from which the client judges whether this
        // op qualifies to create the table) plus every entry.
        return RunDiff::Updated(Box::new(WorkflowRunUpdatedDelta {
            op: WorkflowRunUpdatedOp::Value,
            run_id: run.run_id.clone(),
            revision,
            run: Some(patch_from_map(source)),
            cleared: None,
            removed_actors: None,
            removed_nodes: None,
            actors: (!run.actors.is_empty()).then(|| run.actors.clone()),
            nodes: (!run.nodes.is_empty()).then(|| run.nodes.clone()),
        }));
    };
    let previous = header_map(before);
    let mut patch: Map<String, Value> = Map::new();
    let mut cleared: Vec<WorkflowRunHeaderKey> = Vec::new();
    for (key, name) in header_key_names() {
        match (previous.get(name), source.get(name)) {
            (None, None) => {}
            (Some(_), None) => cleared.push(*key),
            (Some(left), Some(right)) if json_value_equal(left, right) => {}
            (_, Some(right)) => {
                patch.insert(name.clone(), right.clone());
            }
        }
    }
    let actors = diff_workflow_run_entries(&before.actors, &run.actors);
    let nodes = diff_workflow_run_entries(&before.nodes, &run.nodes);
    let (EntryDiffResult::Diff(actors), EntryDiffResult::Diff(nodes)) = (actors, nodes) else {
        return RunDiff::Resync;
    };
    let changed_header = !patch.is_empty() || !cleared.is_empty();
    if !changed_header && actors.is_none() && nodes.is_none() {
        return RunDiff::Unchanged;
    }
    let (removed_actors, changed_actors) = split(actors);
    let (removed_nodes, changed_nodes) = split(nodes);
    // Key order = apply order (header -> deletions -> upserts): a key deleted and added again
    // lands at the table tail, matching two ops applied in sequence.
    RunDiff::Updated(Box::new(WorkflowRunUpdatedDelta {
        op: WorkflowRunUpdatedOp::Value,
        run_id: run.run_id.clone(),
        revision,
        run: (!patch.is_empty()).then(|| patch_from_map(patch)),
        cleared: (!cleared.is_empty()).then_some(cleared),
        removed_actors,
        removed_nodes,
        actors: changed_actors,
        nodes: changed_nodes,
    }))
}

fn split<T>(diff: Option<EntryDiff<T>>) -> (Option<Vec<WorkflowRunEntryRef>>, Option<Vec<T>>) {
    match diff {
        Some(diff) => (
            (!diff.removed.is_empty()).then_some(diff.removed),
            (!diff.changed.is_empty()).then_some(diff.changed),
        ),
        None => (None, None),
    }
}

/// The change of one instance table this step: departed entries (identity only) plus changed
/// entries (whole, in next's order).
struct EntryDiff<T> {
    removed: Vec<WorkflowRunEntryRef>,
    changed: Vec<T>,
}

/// The result of diffing one table: `Diff(None)` = no change, `Resync` = an unrecognisable
/// structural change.
enum EntryDiffResult<T> {
    Diff(Option<EntryDiff<T>>),
    Resync,
}

fn same_identity(left: &impl WorkflowRunEntry, right: &impl WorkflowRunEntry) -> bool {
    left.site_id() == right.site_id() && left.ordinal() == right.ordinal()
}

/// The change between two instance tables.
///
/// The fast path compares **aligned by index**: the reducer's normal case is appends and
/// in-place updates. The first misalignment (a different identity at an index, or prior longer
/// than next) means entries left; that is room-making (workflow-runs-eviction.ts), and the keyed
/// path computes "which ones left".
///
/// The keyed path still requires **survivors aligned by index**: any order change besides
/// deletion cannot be expressed by this model (the protocol has no entry move syntax) and needs a
/// whole-key resend.
fn diff_workflow_run_entries<T: WorkflowRunEntry + PartialEq + Clone>(
    before: &[T],
    after: &[T],
) -> EntryDiffResult<T> {
    if before.len() <= after.len() {
        let mut changed: Vec<T> = Vec::new();
        let mut aligned = true;
        for (index, entry) in after.iter().enumerate() {
            let Some(previous) = before.get(index) else {
                changed.push(entry.clone());
                continue;
            };
            if !same_identity(previous, entry) {
                aligned = false;
                break;
            }
            if previous != entry {
                changed.push(entry.clone());
            }
        }
        if aligned {
            return EntryDiffResult::Diff((!changed.is_empty()).then(|| EntryDiff {
                removed: Vec::new(),
                changed,
            }));
        }
    }
    diff_workflow_run_entries_by_key(before, after)
}

fn diff_workflow_run_entries_by_key<T: WorkflowRunEntry + PartialEq + Clone>(
    before: &[T],
    after: &[T],
) -> EntryDiffResult<T> {
    let survives: HashSet<String> = after.iter().map(workflow_run_entry_key).collect();
    let mut removed: Vec<WorkflowRunEntryRef> = Vec::new();
    let mut survivors: Vec<&T> = Vec::new();
    for entry in before {
        if survives.contains(&workflow_run_entry_key(entry)) {
            survivors.push(entry);
        } else {
            removed.push(WorkflowRunEntryRef {
                site_id: entry.site_id().to_string(),
                ordinal: entry.ordinal(),
            });
        }
    }
    if survivors.len() > after.len() {
        return EntryDiffResult::Resync;
    }
    let mut changed: Vec<T> = Vec::new();
    for (index, entry) in after.iter().enumerate() {
        let Some(previous) = survivors.get(index) else {
            changed.push(entry.clone());
            continue;
        };
        // Survivors must still sit on next's prefix in their original order, otherwise it is a
        // reordering: fall back to a whole-key resend.
        if !same_identity(*previous, entry) {
            return EntryDiffResult::Resync;
        }
        if *previous != entry {
            changed.push(entry.clone());
        }
    }
    if removed.is_empty() && changed.is_empty() {
        return EntryDiffResult::Diff(None);
    }
    EntryDiffResult::Diff(Some(EntryDiff { removed, changed }))
}

/// Applies a `workflowRun.updated`.
///
/// The container revision takes the **max**: coalesce may merge a later op into an earlier
/// position (rule 6), so the last op of the output need not carry the highest revision. The
/// revision is monotonic by contract, and max makes the law "the final state is byte-identical
/// before and after merging" independent of op positions.
pub fn apply_workflow_run_updated(
    state: Option<&WorkflowRunsState>,
    delta: &WorkflowRunUpdatedDelta,
) -> WorkflowRunsState {
    let runs: Vec<WorkflowRunState> = state.map(|state| state.runs.clone()).unwrap_or_default();
    let revision = state.map_or(0, |state| state.revision).max(delta.revision);
    let Some(index) = runs.iter().position(|run| run.run_id == delta.run_id) else {
        // An unknown run + a complete header = a birth; an unknown run + an incomplete header =
        // this op speaks of facts the client does not hold, a no-op (the same ruling as a
        // row.upserted hitting an unloaded row), only the container revision catches up.
        let patch = Value::Object(patch_map(delta.run.as_ref()));
        if !is_complete_workflow_run_header(&patch) {
            return WorkflowRunsState { revision, runs };
        }
        let header: WorkflowRunHeader =
            serde_json::from_value(patch).expect("a complete header patch reads back as a header");
        let born = run_from(
            header,
            delta.actors.clone().unwrap_or_default(),
            delta.nodes.clone().unwrap_or_default(),
        );
        let mut runs = runs;
        runs.push(canonical_workflow_run(born));
        return WorkflowRunsState { revision, runs };
    };
    let existing = &runs[index];
    let mut merged = header_map(existing);
    merged.extend(patch_map(delta.run.as_ref()));
    // "Zero entries means the key is absent" is the protocol convention of several keys, so an
    // increment must be able to say "this key is gone".
    for key in delta.cleared.iter().flatten() {
        merged.remove(header_key_name(*key));
    }
    // Apply order: header -> deletions -> upserts. A key deleted and added again in one op lands
    // at the table tail, matching two ops applied in sequence; the reverse (add then delete)
    // would remove an entry that just came back.
    let mut actors = remove_workflow_run_entries(&existing.actors, delta.removed_actors.as_deref());
    let mut nodes = remove_workflow_run_entries(&existing.nodes, delta.removed_nodes.as_deref());
    if let Some(incoming) = delta.actors.as_deref().filter(|list| !list.is_empty()) {
        actors = upsert_workflow_run_entries(&actors, incoming);
    }
    if let Some(incoming) = delta.nodes.as_deref().filter(|list| !list.is_empty()) {
        nodes = upsert_workflow_run_entries(&nodes, incoming);
    }
    let header: WorkflowRunHeader = serde_json::from_value(Value::Object(merged))
        .expect("an existing header with a patch applied reads back as a header");
    let mut runs = runs;
    runs[index] = canonical_workflow_run(run_from(header, actors, nodes));
    WorkflowRunsState { revision, runs }
}

/// Applies a `workflowRun.removed`: removes this run. An unknown runId only lets the revision
/// catch up.
pub fn apply_workflow_run_removed(
    state: Option<&WorkflowRunsState>,
    delta: &WorkflowRunRemovedDelta,
) -> WorkflowRunsState {
    let revision = state.map_or(0, |state| state.revision).max(delta.revision);
    let runs = state
        .map(|state| {
            state
                .runs
                .iter()
                .filter(|run| run.run_id != delta.run_id)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    WorkflowRunsState { revision, runs }
}

/// Removes entries by (siteId, ordinal). Keys that hit nothing are a well-defined no-op: a merge
/// takes the union of the deletions of two ops, and some of them never reached this client.
fn remove_workflow_run_entries<T: WorkflowRunEntry + Clone>(
    current: &[T],
    removed: Option<&[WorkflowRunEntryRef]>,
) -> Vec<T> {
    let Some(removed) = removed.filter(|removed| !removed.is_empty()) else {
        return current.to_vec();
    };
    let dropped: HashSet<String> = removed.iter().map(workflow_run_entry_key).collect();
    current
        .iter()
        .filter(|entry| !dropped.contains(&workflow_run_entry_key(*entry)))
        .cloned()
        .collect()
}

/// Upserts by (siteId, ordinal): existing keys are replaced in place, new keys appended at the
/// tail.
///
/// The client **never** applies any bound (maxNodes / maxActors / maxRuns): only the producer
/// may evict, and an eviction must be said (`workflowRun.removed` / `removedActors` /
/// `removedNodes`). A client cutting on its own would only make the two sides diverge silently.
fn upsert_workflow_run_entries<T: WorkflowRunEntry + Clone>(
    current: &[T],
    incoming: &[T],
) -> Vec<T> {
    let mut next = current.to_vec();
    let mut index_by_key: HashMap<String, usize> = next
        .iter()
        .enumerate()
        .map(|(index, entry)| (workflow_run_entry_key(entry), index))
        .collect();
    for entry in incoming {
        let key = workflow_run_entry_key(entry);
        match index_by_key.get(&key) {
            Some(&index) => next[index] = entry.clone(),
            None => {
                index_by_key.insert(key, next.len());
                next.push(entry.clone());
            }
        }
    }
    next
}

/// The wire bounds of the entry tables. Only an injection point for tests (the default is
/// [`WORKFLOW_RUNS_LIMITS`]): the real bound is 1024, and the "merge rejected" path is only
/// reachable under small bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowRunWireBounds {
    /// The bound on actors.
    pub max_actors: usize,
    /// The bound on nodes.
    pub max_nodes: usize,
}

impl Default for WorkflowRunWireBounds {
    fn default() -> Self {
        WorkflowRunWireBounds {
            max_actors: WORKFLOW_RUNS_LIMITS.max_actors,
            max_nodes: WORKFLOW_RUNS_LIMITS.max_nodes,
        }
    }
}

/// Whether the four entry tables of a `workflowRun.updated` are within the wire bounds.
///
/// What really overflows are the **two deletion tables**. A merged upsert table is bounded by
/// itself: by the merge rule, every key of the earlier upsert that the later one deletes is
/// already gone, so each remaining key is still in the table after this op is applied, and the
/// table itself is within the bound. Deletion tables have no such guard: a merge cannot tell
/// "keys born and evicted inside the window" from "keys the client long held", every eviction
/// frees a seat, and so the distinct keys deleted in a wide enough flush window can exceed 1024.
/// Before eviction this was impossible: tables only grew, and the distinct keys touched within a
/// life were at most the table bound.
///
/// An over-bound payload does not get one key stripped: it fails the whole patch, the frame is
/// dropped and the subscription goes silent (the shape of the incident recorded in
/// workflow-runs.ts), while the publisher's two fallbacks (500 ops / 1 MiB) do not fire at this
/// size. All four tables are checked because this gate is cheap and should not depend on the
/// argument above staying true.
///
/// Merging is an **optimization**, so refusing a merge is always safe: each op is within bounds
/// on its own, and delivering them one by one ends in exactly the same state.
pub fn workflow_run_update_within_wire_bounds(
    delta: &WorkflowRunUpdatedDelta,
    limits: Option<WorkflowRunWireBounds>,
) -> bool {
    let limits = limits.unwrap_or_default();
    let len = |list: &Option<Vec<_>>| list.as_ref().map_or(0, Vec::len);
    delta.actors.as_ref().map_or(0, Vec::len) <= limits.max_actors
        && len(&delta.removed_actors) <= limits.max_actors
        && delta.nodes.as_ref().map_or(0, Vec::len) <= limits.max_nodes
        && len(&delta.removed_nodes) <= limits.max_nodes
}

/// Merges two `workflowRun.updated` of the same run (the payload part of coalesce rule 6; the
/// rule itself lives in coalesce.ts).
pub fn merge_workflow_run_updates(
    earlier: &WorkflowRunUpdatedDelta,
    later: &WorkflowRunUpdatedDelta,
) -> WorkflowRunUpdatedDelta {
    let mut run = patch_map(earlier.run.as_ref());
    run.extend(patch_map(later.run.as_ref()));
    // Header keys and `cleared` are opposites and must cancel each other in a merge: a key set
    // later is no longer "cleared", and a key cleared later no longer has a value. Keeping half
    // would make apply write then delete (or delete then write), with a result depending on key
    // order.
    for key in later.cleared.iter().flatten() {
        run.remove(header_key_name(*key));
    }
    let mut cleared: Vec<WorkflowRunHeaderKey> = Vec::new();
    for key in earlier.cleared.iter().flatten() {
        if !run.contains_key(header_key_name(*key)) && !cleared.contains(key) {
            cleared.push(*key);
        }
    }
    for key in later.cleared.iter().flatten() {
        if !cleared.contains(key) {
            cleared.push(*key);
        }
    }
    let removed_actors = merge_removed_refs(
        earlier.removed_actors.as_deref(),
        later.removed_actors.as_deref(),
    );
    let removed_nodes = merge_removed_refs(
        earlier.removed_nodes.as_deref(),
        later.removed_nodes.as_deref(),
    );
    let actors = merge_entry_lists(
        earlier.actors.as_deref(),
        later.actors.as_deref(),
        later.removed_actors.as_deref(),
    );
    let nodes = merge_entry_lists(
        earlier.nodes.as_deref(),
        later.nodes.as_deref(),
        later.removed_nodes.as_deref(),
    );
    WorkflowRunUpdatedDelta {
        op: WorkflowRunUpdatedOp::Value,
        run_id: later.run_id.clone(),
        // The highest water mark: the merged op sits at the earlier position, and apply's max
        // keeps the container version at the highest revision.
        revision: earlier.revision.max(later.revision),
        run: (!run.is_empty()).then(|| patch_from_map(run)),
        cleared: (!cleared.is_empty()).then_some(cleared),
        removed_actors,
        removed_nodes,
        actors,
        nodes,
    }
}

/// The union of both sides' deletions, deduplicated by first appearance (deletion filters by
/// key, so the order only affects bytes, not the result).
fn merge_removed_refs(
    earlier: Option<&[WorkflowRunEntryRef]>,
    later: Option<&[WorkflowRunEntryRef]>,
) -> Option<Vec<WorkflowRunEntryRef>> {
    if earlier.is_none() && later.is_none() {
        return None;
    }
    let mut merged: Vec<WorkflowRunEntryRef> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for entry in earlier.unwrap_or(&[]).iter().chain(later.unwrap_or(&[])) {
        if seen.insert(workflow_run_entry_key(entry)) {
            merged.push(entry.clone());
        }
    }
    (!merged.is_empty()).then_some(merged)
}

/// Entry tables: later wins per key, order of first appearance; `None` when neither side has
/// entries (no key created).
///
/// **Keys of the earlier upsert that the later one deletes are removed**: applied in sequence
/// they first enter the table and are then taken out by the later op, so the merged op must not
/// contain them at all. If the later op adds the same key back, it appears only once, in the
/// later table, and therefore lands at the tail, exactly where sequential application puts it.
fn merge_entry_lists<T: WorkflowRunEntry + Clone>(
    earlier: Option<&[T]>,
    later: Option<&[T]>,
    later_removed: Option<&[WorkflowRunEntryRef]>,
) -> Option<Vec<T>> {
    if earlier.is_none() && later.is_none() {
        return None;
    }
    let dropped: HashSet<String> = later_removed
        .unwrap_or(&[])
        .iter()
        .map(workflow_run_entry_key)
        .collect();
    let kept: Vec<T> = earlier
        .unwrap_or(&[])
        .iter()
        .filter(|entry| !dropped.contains(&workflow_run_entry_key(*entry)))
        .cloned()
        .collect();
    let merged = upsert_workflow_run_entries(&kept, later.unwrap_or(&[]));
    (!merged.is_empty()).then_some(merged)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::zcode_protocol_v4::workflow_runs::{WorkflowRunNodePhase, WorkflowRunStatus};

    fn run(id: &str, actors: u64, nodes: u64) -> WorkflowRunState {
        let actor =
            |ordinal: u64| json!({"siteId": "agent#1", "ordinal": ordinal, "status": "waiting"});
        let node =
            |ordinal: u64| json!({"siteId": "agent#1", "ordinal": ordinal, "phase": "queued"});
        serde_json::from_value(json!({
            "runId": id,
            "status": "running",
            "usage": {"spentTokens": 0, "nodesUsed": 0},
            "actors": (0..actors).map(actor).collect::<Vec<_>>(),
            "nodes": (0..nodes).map(node).collect::<Vec<_>>(),
            "lastEventSequence": 0
        }))
        .expect("a run")
    }

    /// Applies diff(prior, next) to prior and checks the result serializes exactly like next.
    fn assert_round_trip(
        prior: Option<&WorkflowRunsState>,
        next: &WorkflowRunsState,
    ) -> Vec<ConversationDelta> {
        let ops = diff_workflow_runs_state(prior, next);
        let mut state = prior.cloned();
        for op in &ops {
            state = Some(match op {
                ConversationDelta::WorkflowRunUpdated(delta) => {
                    apply_workflow_run_updated(state.as_ref(), delta)
                }
                ConversationDelta::WorkflowRunRemoved(delta) => {
                    apply_workflow_run_removed(state.as_ref(), delta)
                }
                ConversationDelta::StateUpdated(update) => update
                    .patch
                    .workflow_runs
                    .clone()
                    .expect("a resync carries workflowRuns"),
                _ => panic!("diff only produces workflow run ops or a resync"),
            });
        }
        assert_eq!(
            serde_json::to_string(&state).ok(),
            serde_json::to_string(&Some(next)).ok()
        );
        ops
    }

    #[test]
    fn birth_update_and_removal_round_trip() {
        let first = WorkflowRunsState {
            revision: 1,
            runs: vec![run("a", 1, 1)],
        };
        let ops = assert_round_trip(None, &first);
        assert!(matches!(
            ops.as_slice(),
            [ConversationDelta::WorkflowRunUpdated(_)]
        ));

        let mut second = first.clone();
        second.revision = 2;
        second.runs[0].nodes[0].phase = WorkflowRunNodePhase::Executing;
        second.runs[0].phases = Some(vec![]);
        second.runs[0].nodes.push(run("a", 0, 2).nodes[1].clone());
        let ops = assert_round_trip(Some(&first), &second);
        let [ConversationDelta::WorkflowRunUpdated(delta)] = ops.as_slice() else {
            panic!("one update");
        };
        assert_eq!(delta.nodes.as_ref().map(Vec::len), Some(2));
        assert!(delta.actors.is_none());

        let mut third = second.clone();
        third.revision = 3;
        third.runs[0].phases = None;
        third.runs[0].status = WorkflowRunStatus::Completed;
        let ops = assert_round_trip(Some(&second), &third);
        let [ConversationDelta::WorkflowRunUpdated(delta)] = ops.as_slice() else {
            panic!("one update");
        };
        assert_eq!(delta.cleared, Some(vec![WorkflowRunHeaderKey::Phases]));

        let fourth = WorkflowRunsState {
            revision: 4,
            runs: vec![run("b", 0, 0)],
        };
        let ops = assert_round_trip(Some(&third), &fourth);
        assert!(matches!(ops[0], ConversationDelta::WorkflowRunRemoved(_)));
    }

    #[test]
    fn evictions_use_the_keyed_path_and_reorders_resync() {
        let prior = WorkflowRunsState {
            revision: 1,
            runs: vec![run("a", 0, 3)],
        };
        let mut evicted = prior.clone();
        evicted.revision = 2;
        evicted.runs[0].nodes.remove(0);
        let ops = assert_round_trip(Some(&prior), &evicted);
        let [ConversationDelta::WorkflowRunUpdated(delta)] = ops.as_slice() else {
            panic!("one update");
        };
        assert_eq!(delta.removed_nodes.as_ref().map(Vec::len), Some(1));

        let mut reordered = prior.clone();
        reordered.revision = 2;
        reordered.runs[0].nodes.swap(0, 1);
        let ops = assert_round_trip(Some(&prior), &reordered);
        assert!(matches!(
            ops.as_slice(),
            [ConversationDelta::StateUpdated(_)]
        ));
    }

    #[test]
    fn a_bare_revision_change_resyncs_and_no_change_is_silent() {
        let prior = WorkflowRunsState {
            revision: 1,
            runs: vec![run("a", 1, 0)],
        };
        assert!(diff_workflow_runs_state(Some(&prior), &prior).is_empty());
        let mut bumped = prior.clone();
        bumped.revision = 2;
        assert!(matches!(
            assert_round_trip(Some(&prior), &bumped).as_slice(),
            [ConversationDelta::StateUpdated(_)]
        ));
    }

    #[test]
    fn incomplete_headers_never_create_runs() {
        let delta = WorkflowRunUpdatedDelta {
            op: WorkflowRunUpdatedOp::Value,
            run_id: "ghost".to_string(),
            revision: 7,
            run: Some(WorkflowRunHeaderPatch {
                status: Some(WorkflowRunStatus::Running),
                ..WorkflowRunHeaderPatch::default()
            }),
            cleared: None,
            removed_actors: None,
            removed_nodes: None,
            actors: None,
            nodes: None,
        };
        let state = apply_workflow_run_updated(None, &delta);
        assert_eq!(state.revision, 7);
        assert!(state.runs.is_empty());
        assert!(!is_complete_workflow_run_header(
            &json!({"status": "running"})
        ));
        assert!(is_complete_workflow_run_header(&json!({
            "runId": "r", "status": "running", "usage": {"spentTokens": 0, "nodesUsed": 0},
            "lastEventSequence": 0
        })));
    }

    #[test]
    fn merging_equals_sequential_application() {
        let base = WorkflowRunsState {
            revision: 1,
            runs: vec![run("a", 2, 2)],
        };
        let mut step_one = base.clone();
        step_one.revision = 2;
        step_one.runs[0].nodes.remove(0);
        step_one.runs[0].phases = Some(vec![]);
        let mut step_two = step_one.clone();
        step_two.revision = 3;
        step_two.runs[0].phases = None;
        step_two.runs[0].nodes.push(run("a", 0, 1).nodes[0].clone());
        let first = diff_workflow_runs_state(Some(&base), &step_one);
        let second = diff_workflow_runs_state(Some(&step_one), &step_two);
        let (
            [ConversationDelta::WorkflowRunUpdated(first)],
            [ConversationDelta::WorkflowRunUpdated(second)],
        ) = (first.as_slice(), second.as_slice())
        else {
            panic!("two updates");
        };
        let merged = merge_workflow_run_updates(first, second);
        let sequential = apply_workflow_run_updated(
            Some(&apply_workflow_run_updated(Some(&base), first)),
            second,
        );
        let at_once = apply_workflow_run_updated(Some(&base), &merged);
        assert_eq!(
            serde_json::to_string(&at_once).ok(),
            serde_json::to_string(&sequential).ok()
        );
        assert_eq!(merged.revision, 3);
        assert_eq!(merged.cleared, Some(vec![WorkflowRunHeaderKey::Phases]));
    }

    #[test]
    fn wire_bounds_and_helpers() {
        let mut delta = merge_workflow_run_updates(
            &WorkflowRunUpdatedDelta {
                op: WorkflowRunUpdatedOp::Value,
                run_id: "r".to_string(),
                revision: 1,
                run: None,
                cleared: None,
                removed_actors: None,
                removed_nodes: None,
                actors: None,
                nodes: None,
            },
            &WorkflowRunUpdatedDelta {
                op: WorkflowRunUpdatedOp::Value,
                run_id: "r".to_string(),
                revision: 2,
                run: None,
                cleared: None,
                removed_actors: None,
                removed_nodes: None,
                actors: None,
                nodes: None,
            },
        );
        assert!(workflow_run_update_within_wire_bounds(&delta, None));
        delta.removed_nodes = Some(
            (0..3)
                .map(|ordinal| WorkflowRunEntryRef {
                    site_id: "s".to_string(),
                    ordinal,
                })
                .collect(),
        );
        let small = WorkflowRunWireBounds {
            max_actors: 2,
            max_nodes: 2,
        };
        assert!(!workflow_run_update_within_wire_bounds(&delta, Some(small)));
        assert_eq!(
            workflow_run_entry_key(&WorkflowRunEntryRef {
                site_id: "a".to_string(),
                ordinal: 12
            }),
            "a\u{0}12"
        );
        assert!(json_value_equal(
            &json!({"a": 1, "b": [1.0]}),
            &json!({"b": [1], "a": 1.0})
        ));
        assert!(!json_value_equal(
            &json!({"a": 1}),
            &json!({"a": 1, "b": null})
        ));
        let r = run("a", 0, 0);
        assert!(workflow_run_unchanged(
            &r,
            &canonical_workflow_run(r.clone())
        ));
    }
}
