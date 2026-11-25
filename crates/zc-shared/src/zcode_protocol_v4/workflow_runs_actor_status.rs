//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-actor-status.ts`: the
//! **derivation** of the three actor states (one rule of the `workflowRuns` reduction).
//!
//! It lives outside the main reduction file for the same reason as workflow-runs-concurrency.ts
//! / -phases.ts / -started.ts / -caps.ts (the main file's max-lines gate) and with the same
//! discipline: pure functions, no clock, no I/O.
//!
//! Why it must be derived: besides `actor-created`, the engine's Boundary C **sends no actor
//! lifecycle events**, so "is this subagent moving, waiting, done" has no event to carry and can
//! only be inferred from the phases of its nodes and the run's terminal state. This function runs
//! again after every event that changed nodes or run.status.
//!
//! Difference from the TypeScript: the run is taken and returned by value, and an actor whose
//! status did not change is left as it is (the TypeScript keeps its reference for the key-level
//! delta).

use std::collections::HashSet;

use super::workflow_runs::{
    WorkflowRunActorStatus, WorkflowRunNodePhase, WorkflowRunState, WorkflowRunStatus,
};

/// The key joins with `\0` rather than any printable character: siteId is a string the engine
/// gives, and something like `-` would make ("a-1", 2) collide with ("a", "1-2").
fn actor_key(site_id: &str, ordinal: u64) -> String {
    format!("{site_id}\0{ordinal}")
}

/// The three-state derivation (docs/dynamic-workflow/concurrency.md "Protocol state"):
///   running   a node is executing / repairing / nudged (the model request went out and runs)
///   waiting   a live node (queued / dispatched / waiting), or no node yet and the run is not
///             terminal
///   completed everything else: all nodes settled, or the run is terminal (terminal beats
///             everything: nobody in a terminal run is still running or waiting, even if a
///             node's settled event did not land in time)
/// `dispatched` counts as waiting, not running: it is the brief phase "session ready, first
/// request not yet admitted"; real running is said by node-executing.
pub fn with_derived_workflow_actor_statuses(mut run: WorkflowRunState) -> WorkflowRunState {
    let mut executing = HashSet::new();
    let mut live = HashSet::new();
    let mut owned = HashSet::new();
    for node in &run.nodes {
        let (Some(actor_site_id), Some(actor_ordinal)) = (&node.actor_site_id, node.actor_ordinal)
        else {
            continue;
        };
        let key = actor_key(actor_site_id, actor_ordinal);
        owned.insert(key.clone());
        match node.phase {
            WorkflowRunNodePhase::Executing
            | WorkflowRunNodePhase::Repairing
            | WorkflowRunNodePhase::Nudged => {
                executing.insert(key);
            }
            WorkflowRunNodePhase::Queued
            | WorkflowRunNodePhase::Dispatched
            | WorkflowRunNodePhase::Waiting => {
                live.insert(key);
            }
            WorkflowRunNodePhase::Settled => {}
        }
    }
    let run_live = matches!(
        run.status,
        WorkflowRunStatus::Pending | WorkflowRunStatus::Running
    );
    for actor in &mut run.actors {
        let key = actor_key(&actor.site_id, actor.ordinal);
        actor.status = if !run_live {
            WorkflowRunActorStatus::Completed
        } else if executing.contains(&key) {
            WorkflowRunActorStatus::Running
        } else if live.contains(&key) || !owned.contains(&key) {
            WorkflowRunActorStatus::Waiting
        } else {
            WorkflowRunActorStatus::Completed
        };
    }
    run
}
