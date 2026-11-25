//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-unlisted.ts`: the attribution
//! ledger of entries outside the tables: how each cell of `unlistedByPhase` is added to,
//! subtracted from, and when a whole cell disappears.
//!
//! Split out of workflow-runs-eviction.ts (the main file's max-lines gate), with the same
//! discipline: pure functions, no clock, no I/O. Eviction says "who leaves the table"; this file
//! says "how it is still counted after leaving".
//!
//! The read side draws **per station** (docs/dynamic-workflow/presentation.md "Past six
//! participants"): a station's roster, its counter ring and its "N more" all have to add their
//! own cell of off-table entries back. The two run-level counters (workflow-runs-caps.ts) can say
//! how many a run listed too few in total, not at which station; this cell table fills that gap.
//!
//! Each of the four numbers of a cell answers one question, and all four describe **the present
//! moment** (not a historical total):
//!   - `actors`: how many subagents of this birth phase are **not on the table right now**,
//!     whether refused, evicted, or orphans settled at birth. It goes up and down: an evicted
//!     subagent returns to the table the next time it is dispatched (the activation of
//!     workflow-runs-eviction.ts), and at that moment this cell has to come down again;
//!   - `actorsSettled` / `actorsFailed`: those of them that have **ended**, and that ended in
//!     failure;
//!   - `settled`: the number of off-table **settled nodes** booked on this cell.
//! A cell whose four numbers are all zero is dropped, and when the last cell goes too the whole
//! key disappears, the same rule as the rest of this family's "absent when none".
//!
//! After every change the cell is clamped to `actorsFailed <= actorsSettled <= actors`; this is
//! the cell's **law**, not a patch: it is exactly the rule that lets `actorsSettled` both rise and
//! fall. It must be able to fall: between its two asks a subagent looks "completed", eviction
//! stamps it as ended, and its next dispatch brings it back onto the table (this place once said
//! actorsSettled "only grows, because an ended subagent is never dispatched back onto the table",
//! which is wrong for subagents with several asks). But the cell cannot remember **who** came
//! back, so subtracting `actorsSettled` at activation would be a guess, and in a wide fan-out a
//! wild one: hundreds of subagents of that phase were refused **at birth** and never settled, and
//! every return would deduct an amount that is not theirs. The clamp is only wrong while a cell is
//! crowded, and only temporarily: the completed subagent that returns leaves its "ended" mark to
//! another unlisted subagent of the same phase until the cell drains; as subagents get onto the
//! table, each phase's numbers right themselves. The two run-level counters are exact throughout.
//!
//! Difference from the TypeScript: the run is taken and returned by value; the delta's numbers
//! are `i64` (`actors` may be negative).

use super::workflow_runs::{WorkflowRunState, WorkflowRunUnlistedPhase};

/// The delta added to one cell. `actors` may be negative (a subagent returning to the table),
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
    let base = index.map(|position| &current[position]);
    let read = |value: Option<u64>| value.unwrap_or(0) as i64;
    // Clamped at zero: the subtraction of `actors` has two preconditions it cannot reach (the
    // attribution was dropped while the table was full; the actual birth phase does not match
    // the one the redispatch resends); clamping only counts one cell too few, not clamping
    // would send a negative number over the wire.
    let actors = at_least_zero(base.map_or(0, |b| b.actors as i64) + delta.actors.unwrap_or(0));
    // Clamped to `actorsFailed <= actorsSettled <= actors` (the law of the file header): this
    // cell cannot tell who came back to the table, so the number of "ended" can only fall
    // together with the number of "not on the table".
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
        return if remaining.is_empty() {
            None
        } else {
            Some(remaining)
        };
    }
    // Key order = schema declaration order: this object is carried onto the wire as is by the
    // delta, and the bytes of both sides must match.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn delta(actors: i64, actors_settled: i64, settled: i64) -> WorkflowRunUnlistedDelta {
        WorkflowRunUnlistedDelta {
            actors: Some(actors),
            actors_settled: Some(actors_settled),
            actors_failed: None,
            settled: Some(settled),
        }
    }

    #[test]
    fn cells_add_clamp_and_disappear() {
        let one = add_to_unlisted_bucket(None, Some("p"), &delta(2, 1, 0), 2).expect("a cell");
        assert_eq!(one[0].actors, 2);
        assert_eq!(one[0].actors_settled, Some(1));
        let clamped =
            add_to_unlisted_bucket(Some(&one), Some("p"), &delta(-1, 0, 0), 2).expect("a cell");
        assert_eq!(clamped[0].actors, 1);
        assert_eq!(clamped[0].actors_settled, Some(1));
        let gone = add_to_unlisted_bucket(Some(&clamped), Some("p"), &delta(-1, -1, 0), 2);
        assert_eq!(gone, None);
        let none_phase =
            add_to_unlisted_bucket(Some(&one), None, &delta(0, 0, 3), 1).expect("cells");
        assert_eq!(none_phase.len(), 2);
        let full = add_to_unlisted_bucket(Some(&none_phase), Some("q"), &delta(1, 0, 0), 1)
            .expect("unchanged");
        assert_eq!(full, none_phase);
    }
}
