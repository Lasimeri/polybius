//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-legacy.ts`: the clamp of
//! `workflowRuns` for consumers that do **not** have the `workflowRunDeltas` capability.
//!
//! This is not a display budget but wire compatibility: the validation bound of actors / nodes
//! in the binary of an old consumer is 256 ([`WORKFLOW_RUNS_LEGACY_LIMITS`]), and a parse error
//! on a known key **does not strip one key**: it fails the whole `state.updated` patch, the
//! whole frame is dropped, and that subscription goes silent from then on. So after we raised
//! the bound to 1024, every frame sent to an old consumer (the whole-key patch folded from the
//! increments, and the snapshot) must pass through here first.
//!
//! Which 256 are kept follows the same reasoning as the room-making of the reduction
//! (workflow-runs-eviction.ts): **the ones still moving stay first**. The old phone draws the
//! same thing as the new client, who is running right now, and a blunt "first 256" would keep a
//! wide run forever on the earliest batch that has already finished on that generation of
//! clients. With seats to spare, the earliest entries in table order fill them, and the output
//! is still in the original table order.
//!
//! Differences from the TypeScript: the state is taken and returned by value (a state with
//! nothing to clamp comes back equal, which is the Rust form of "returns the same object").

use super::workflow_runs::{
    WORKFLOW_RUNS_LEGACY_LIMITS, WorkflowRunActor, WorkflowRunActorStatus, WorkflowRunNode,
    WorkflowRunNodePhase, WorkflowRunsState,
};
use super::workflow_runs_delta::canonical_workflow_run;

/// Clamps to the old bounds; a clamped run gets `truncated: true` (the read side shows "details
/// of only N/M steps" from it).
///
/// **Nothing else is clamped**: new optional keys that the old consumer does not recognise are
/// harmless (the container is not strict, extra keys are merely stripped), and stripping them
/// "to be clean" would mean maintaining a second field table, which is exactly the shape of the
/// incident of 2026-09-04.
///
/// A state with nothing to clamp is returned as it came in: this function runs on every flush,
/// and building a new state for nothing would invalidate every downstream place that memoizes
/// by reference.
pub fn clamp_workflow_runs_for_legacy(state: WorkflowRunsState) -> WorkflowRunsState {
    let revision = state.revision;
    let runs = state
        .runs
        .into_iter()
        .map(|mut run| {
            let actors = std::mem::take(&mut run.actors);
            let nodes = std::mem::take(&mut run.nodes);
            let (actors, actors_clamped) = clamp_keeping_live(
                actors,
                WORKFLOW_RUNS_LEGACY_LIMITS.max_actors,
                |actor: &WorkflowRunActor| actor.status != WorkflowRunActorStatus::Completed,
            );
            let (nodes, nodes_clamped) = clamp_keeping_live(
                nodes,
                WORKFLOW_RUNS_LEGACY_LIMITS.max_nodes,
                |node: &WorkflowRunNode| node.phase != WorkflowRunNodePhase::Settled,
            );
            run.actors = actors;
            run.nodes = nodes;
            if !actors_clamped && !nodes_clamped {
                return run;
            }
            // Goes through the canonical key order: `truncated` may be a new key on this run,
            // and spreading it directly would append it at the tail of the object, while the
            // same state elsewhere (the reduction exit, the delta apply) is in schema order.
            run.truncated = Some(true);
            canonical_workflow_run(run)
        })
        .collect();
    WorkflowRunsState { revision, runs }
}

/// Clamps to `limit` entries: first take the **still moving** ones in table order, then, with
/// seats to spare, the earliest entries in table order, and finally output in the **original
/// table order** (two passes over the indices and one filter, so the order is the table order
/// and not "live first"). The flag says whether anything was dropped.
///
/// With more live entries than seats, the first `limit` in table order are taken: this too must
/// stay bounded, the validation bound of the old consumer accepts no interpretation. Within the
/// bound the list comes back as it is.
fn clamp_keeping_live<T>(
    list: Vec<T>,
    limit: usize,
    is_live: impl Fn(&T) -> bool,
) -> (Vec<T>, bool) {
    if list.len() <= limit {
        return (list, false);
    }
    let mut kept = vec![false; list.len()];
    let mut count = 0usize;
    for (index, entry) in list.iter().enumerate() {
        if count >= limit {
            break;
        }
        if is_live(entry) {
            kept[index] = true;
            count += 1;
        }
    }
    for slot in kept.iter_mut() {
        if count >= limit {
            break;
        }
        if !*slot {
            *slot = true;
            count += 1;
        }
    }
    let clamped = list
        .into_iter()
        .zip(kept)
        .filter_map(|(entry, keep)| keep.then_some(entry))
        .collect();
    (clamped, true)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::zcode_protocol_v4::workflow_runs::{WORKFLOW_RUNS_LIMITS, WorkflowRunState};

    /// A hand-built run with full tables (the bounds are the subject, not 1000 reductions).
    fn run_with(run_id: &str, node_count: usize, actor_count: usize) -> WorkflowRunState {
        let actors: Vec<Value> = (0..actor_count)
            .map(|index| json!({"siteId": "actor#1", "ordinal": index, "status": "completed"}))
            .collect();
        let nodes: Vec<Value> = (0..node_count)
            .map(|index| json!({"siteId": "ask#1", "ordinal": index, "phase": "settled"}))
            .collect();
        typed_run(json!({
            "runId": run_id,
            "toolCallId": "tc-1",
            "status": "running",
            "usage": {"spentTokens": 0, "nodesUsed": 0},
            "actors": actors,
            "nodes": nodes,
            "lastEventSequence": 100
        }))
    }

    fn typed_run(value: Value) -> WorkflowRunState {
        serde_json::from_value(value).expect("a valid run")
    }

    fn state_with(runs: Vec<WorkflowRunState>) -> WorkflowRunsState {
        WorkflowRunsState { revision: 10, runs }
    }

    fn node(ordinal: usize, phase: &str) -> Value {
        json!({"siteId": "ask#1", "ordinal": ordinal, "phase": phase})
    }

    fn ordinals(nodes: &[WorkflowRunNode]) -> Vec<u64> {
        nodes.iter().map(|node| node.ordinal).collect()
    }

    #[test]
    fn every_run_keeps_its_first_256_and_is_marked_truncated() {
        let clamped = clamp_workflow_runs_for_legacy(state_with(vec![run_with("wide", 900, 700)]));
        let run = &clamped.runs[0];
        assert_eq!(run.nodes.len(), WORKFLOW_RUNS_LEGACY_LIMITS.max_nodes);
        assert_eq!(run.actors.len(), WORKFLOW_RUNS_LEGACY_LIMITS.max_actors);
        assert_eq!(run.truncated, Some(true));
        // Every entry of the fixture is terminal, so what stays is exactly the earliest ones.
        assert_eq!(run.nodes[0].ordinal, 0);
        assert_eq!(
            run.nodes.last().map(|node| node.ordinal),
            Some(WORKFLOW_RUNS_LEGACY_LIMITS.max_nodes as u64 - 1)
        );
    }

    #[test]
    fn live_entries_are_kept_first() {
        let mut nodes: Vec<Value> = (0..300).map(|index| node(index, "settled")).collect();
        nodes.push(node(300, "executing"));
        nodes.push(node(301, "queued"));
        let mut actors: Vec<Value> = (0..300)
            .map(|index| json!({"siteId": "actor#1", "ordinal": index, "status": "completed"}))
            .collect();
        actors.push(json!({"siteId": "actor#1", "ordinal": 300, "status": "running"}));
        let run = typed_run(json!({
            "runId": "r", "status": "running", "usage": {"spentTokens": 0, "nodesUsed": 0},
            "actors": actors, "nodes": nodes, "lastEventSequence": 100
        }));
        let clamped = clamp_workflow_runs_for_legacy(state_with(vec![run]));
        let kept = &clamped.runs[0];
        let max_nodes = WORKFLOW_RUNS_LEGACY_LIMITS.max_nodes;
        let mut expected: Vec<u64> = (0..(max_nodes as u64 - 2)).collect();
        expected.extend([300, 301]);
        // The output stays in the original table order: the two live nodes at the end, the
        // remaining seats filled with the earliest entries.
        assert_eq!(ordinals(&kept.nodes), expected);
        assert!(kept.actors.iter().any(|actor| actor.ordinal == 300));
    }

    #[test]
    fn more_live_entries_than_seats_keep_the_first_256_live_ones() {
        let nodes: Vec<Value> = (0..400).map(|index| node(index, "executing")).collect();
        let run = typed_run(json!({
            "runId": "r", "status": "running", "usage": {"spentTokens": 0, "nodesUsed": 0},
            "actors": [], "nodes": nodes, "lastEventSequence": 100
        }));
        let clamped = clamp_workflow_runs_for_legacy(state_with(vec![run]));
        let expected: Vec<u64> = (0..WORKFLOW_RUNS_LEGACY_LIMITS.max_nodes as u64).collect();
        assert_eq!(ordinals(&clamped.runs[0].nodes), expected);
    }

    #[test]
    fn nothing_to_clamp_comes_back_unchanged() {
        let state = state_with(vec![run_with("a", 10, 10), run_with("b", 0, 0)]);
        assert_eq!(clamp_workflow_runs_for_legacy(state.clone()), state);
    }

    #[test]
    fn only_the_wide_run_is_clamped() {
        let narrow = run_with("narrow", 5, 5);
        let state = state_with(vec![narrow.clone(), run_with("wide", 400, 0)]);
        let clamped = clamp_workflow_runs_for_legacy(state);
        assert_eq!(clamped.runs[0], narrow);
        assert_eq!(clamped.runs[0].truncated, None);
        assert_eq!(
            clamped.runs[1].nodes.len(),
            WORKFLOW_RUNS_LEGACY_LIMITS.max_nodes
        );
        assert_eq!(clamped.runs[1].truncated, Some(true));
        assert_eq!(clamped.revision, 10);
    }

    #[test]
    fn the_result_always_fits_the_legacy_bounds() {
        let runs: Vec<WorkflowRunState> = (0..WORKFLOW_RUNS_LIMITS.max_runs)
            .map(|index| run_with(&format!("r-{index}"), WORKFLOW_RUNS_LIMITS.max_nodes, 300))
            .collect();
        let clamped = clamp_workflow_runs_for_legacy(WorkflowRunsState { revision: 3, runs });
        assert_eq!(clamped.runs.len(), WORKFLOW_RUNS_LIMITS.max_runs);
        for run in &clamped.runs {
            assert!(run.nodes.len() <= WORKFLOW_RUNS_LEGACY_LIMITS.max_nodes);
            assert!(run.actors.len() <= WORKFLOW_RUNS_LEGACY_LIMITS.max_actors);
        }
    }
}
