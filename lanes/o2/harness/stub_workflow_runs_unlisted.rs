//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-unlisted.ts`, written by lane o2
//! as a harness stand-in: no wave-1 lane owns this file, and lane o2's
//! `workflow_runs_eviction.rs` imports it. It is offered as the port of that file
//! (lanes/o2/REQUESTS.md).
//!
//! The cell table of "how much of the bound each birth phase spent": additions and
//! subtractions on `WorkflowRunState.unlistedByPhase`. Pure functions, no clock, no I/O.

use super::workflow_runs::{WorkflowRunState, WorkflowRunUnlistedPhase};

/// The delta added to one cell. `actors` may be negative (a subagent coming back to the table),
/// the others are only ever positive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorkflowRunUnlistedDelta {
    /// Change of `actors`.
    pub actors: Option<i64>,
    /// Change of `actorsSettled`.
    pub actors_settled: Option<i64>,
    /// Change of `actorsFailed`.
    pub actors_failed: Option<i64>,
    /// Change of `settled`.
    pub settled: Option<i64>,
}

/// Adds numbers to the cell of one birth phase.
///
/// **A full cell table drops the attribution** (returns the table unchanged): a station may
/// lack a number it never had, but run-level counts may not lie, and the caller adds those
/// regardless. The table has one cell more than `maxPhases`: the extra cell is "no phase",
/// which shares the table with the named phases.
///
/// `None` always means "no cell at all" (key absent), so subtracting the last cell down to all
/// zeros removes the whole table.
pub fn add_to_unlisted_bucket(
    buckets: Option<&[WorkflowRunUnlistedPhase]>,
    phase_name: Option<&str>,
    delta: &WorkflowRunUnlistedDelta,
    max_phases: usize,
) -> Option<Vec<WorkflowRunUnlistedPhase>> {
    let current: &[WorkflowRunUnlistedPhase] = buckets.unwrap_or(&[]);
    let index = current
        .iter()
        .position(|bucket| bucket.phase_name.as_deref() == phase_name);
    if index.is_none() && current.len() > max_phases {
        return buckets.map(<[WorkflowRunUnlistedPhase]>::to_vec);
    }
    let base = index.map(|i| &current[i]);
    let read = |value: Option<u64>| value.unwrap_or(0) as i64;
    let actors = at_least_zero(base.map_or(0, |b| b.actors as i64) + delta.actors.unwrap_or(0));
    let actors_settled = at_least_zero(
        base.map_or(0, |b| read(b.actors_settled)) + delta.actors_settled.unwrap_or(0),
    )
    .min(actors);
    let actors_failed = at_least_zero(
        base.map_or(0, |b| read(b.actors_failed)) + delta.actors_failed.unwrap_or(0),
    )
    .min(actors_settled);
    let settled = at_least_zero(base.map_or(0, |b| b.settled as i64) + delta.settled.unwrap_or(0));
    if actors == 0 && actors_settled == 0 && actors_failed == 0 && settled == 0 {
        let Some(index) = index else {
            return buckets.map(<[WorkflowRunUnlistedPhase]>::to_vec);
        };
        let remaining: Vec<WorkflowRunUnlistedPhase> = current
            .iter()
            .enumerate()
            .filter(|(position, _)| *position != index)
            .map(|(_, bucket)| bucket.clone())
            .collect();
        return if remaining.is_empty() { None } else { Some(remaining) };
    }
    let merged = WorkflowRunUnlistedPhase {
        phase_name: phase_name.map(str::to_string),
        actors,
        actors_settled: (actors_settled > 0).then_some(actors_settled),
        actors_failed: (actors_failed > 0).then_some(actors_failed),
        settled,
    };
    let mut next = current.to_vec();
    match index {
        Some(index) => next[index] = merged,
        None => next.push(merged),
    }
    Some(next)
}

/// Puts a cell table back on the run: **an empty table removes the key** (instead of leaving an
/// empty array).
///
/// "Zero entries means the key is absent" is the protocol convention of this field (see the
/// schema comment), and the pivot of idempotence: a reduction that changed nothing must give a
/// byte-identical run for the top-level structural comparison to return null.
pub fn with_unlisted_buckets(
    run: WorkflowRunState,
    buckets: Option<Vec<WorkflowRunUnlistedPhase>>,
) -> WorkflowRunState {
    let buckets = buckets.filter(|table| !table.is_empty());
    if buckets == run.unlisted_by_phase {
        return run;
    }
    WorkflowRunState {
        unlisted_by_phase: buckets,
        ..run
    }
}

fn at_least_zero(value: i64) -> u64 {
    if value > 0 { value as u64 } else { 0 }
}
