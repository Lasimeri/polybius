//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-caps.ts`: the traces the bounds
//! leave behind: the counters of rejected instances, the entry budget of the whole key, and the
//! only allowed way for the read side to count steps.
//!
//! Lives outside the main reducer file for the same reason as workflow-runs-concurrency.ts /
//! -phases.ts / -started.ts (the max-lines gate of the main file), under the same discipline:
//! pure functions, no clock, no I/O.
//!
//! These three are three faces of one thing. Hitting a bound means **rejecting new entries**
//! (existing entries keep updating), so a run wide enough to hit the bound always has some
//! instances that are never on the table:
//!   - the counters make them **countable** (`truncated` only says "something did not get
//!     in", not how much);
//!   - the entry budget keeps the whole state key **bounded** (the per-run bound times
//!     maxRuns is too close to the snapshot limit);
//!   - `workflow_run_step_counts` is the only allowed way to count steps: table plus off-table.
//!     The three read sides (run card, timeline summary, TUI mirror) once each counted on
//!     their own, and the same run showed three step counts in three places.
//!
//! Differences from the TypeScript: `evict_for_entry_budget` takes the runs by value and
//! returns them (unchanged when within the budget) instead of returning "the same array".

use super::workflow_runs::{
    WORKFLOW_RUNS_LIMITS, WorkflowRunNodePhase, WorkflowRunState, WorkflowRunUsage,
};

/// What one event of a **rejected** instance does to the two counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlistedInstanceEvent {
    /// This instance did not get into the table (the upsert rejected it at the bound), as
    /// opposed to "already in the table, updated in place".
    pub rejected: bool,
    /// This event raised the run's water mark. false = a re-send / late arrival, and neither
    /// counter moves.
    pub advances_water_mark: bool,
    /// The engine event type (`node-queued`, `node-settled`, ...).
    pub event_type: String,
    /// The `cached` flag of `node-settled`: a cache-hit settlement has no queued, it is its own
    /// birth event.
    pub cached: bool,
}

/// Records one event of a **rejected** instance in the two counters of the usage.
///
/// There are two birth events (word for word the same test as phaseName / node-progress in
/// the main reducer file): `node-queued`, and the `node-settled { cached: true }` sent directly
/// on a replay hit. No intermediate phase counts: they describe the same instance moving, not
/// one more instance.
///
/// Why `nodesUnlistedSettled` need not be clamped below `nodesUnlisted`: within **one life**
/// the engine sends at most one `node-queued` per instance (repair / nudge do not re-queue,
/// and there is no backoff retry), at most one `node-settled` (the scheduler's settled
/// latch), and a cache-hit settlement carries its own birth. So "settled <= born" is
/// structural. If it ever stops holding, the engine or the `run-started` zeroing is broken,
/// and a clamp would only hide it.
pub fn count_unlisted_instance(
    usage: &WorkflowRunUsage,
    event: &UnlistedInstanceEvent,
) -> WorkflowRunUsage {
    if !event.rejected || !event.advances_water_mark {
        return usage.clone();
    }
    let settled = event.event_type == "node-settled";
    let born = event.event_type == "node-queued" || (settled && event.cached);
    if !born && !settled {
        return usage.clone();
    }
    let nodes_unlisted = usage.nodes_unlisted.unwrap_or(0) + u64::from(born);
    let nodes_unlisted_settled = usage.nodes_unlisted_settled.unwrap_or(0) + u64::from(settled);
    // At zero the whole key is absent (the same rule as reports / pendingQuestions): a run that
    // never hit the bound gets not one new key. An existing key is kept as it was.
    WorkflowRunUsage {
        nodes_unlisted: if nodes_unlisted > 0 {
            Some(nodes_unlisted)
        } else {
            usage.nodes_unlisted
        },
        nodes_unlisted_settled: if nodes_unlisted_settled > 0 {
            Some(nodes_unlisted_settled)
        } else {
            usage.nodes_unlisted_settled
        },
        ..usage.clone()
    }
}

/// An **off-table** instance came back to the node table (the activation of
/// workflow-runs-eviction.ts: it was given work, so it takes its seat again with that work):
/// `nodesUnlisted` goes down by one.
///
/// Clamped at zero instead of going negative: this counter is **added up** and has no
/// identity to dedupe, and an instance coming back should always have been counted once
/// before (a rejected birth, or the moment it was evicted). A clamp undercounts by at most
/// one; no clamp would send a negative number over the protocol wire, which the read side adds
/// straight into the step total. Reaching zero makes the whole key absent (the same rule as
/// [`count_unlisted_instance`]), so the key is removed explicitly here instead of written as 0.
pub fn discount_unlisted_instance(usage: &WorkflowRunUsage) -> WorkflowRunUsage {
    let current = usage.nodes_unlisted.unwrap_or(0);
    if current == 0 {
        return usage.clone();
    }
    WorkflowRunUsage {
        spent_tokens: usage.spent_tokens,
        nodes_used: usage.nodes_used,
        nodes_unlisted: if current > 1 { Some(current - 1) } else { None },
        nodes_unlisted_settled: usage.nodes_unlisted_settled,
    }
}

/// The entry budget of the whole key (`WORKFLOW_RUNS_LIMITS.max_total_entries`): when over it,
/// evict the **oldest terminal run** until back within the budget or nothing is left to evict.
///
/// Three things never move: a running run (`pending` / `running`), which is producing facts
/// right now, and pulling its tables would blind the panel on the spot; the run the event
/// belongs to, since the fact that just arrived must stay; and **part** of any run's entries,
/// since this protocol has no entry deletion syntax and cutting half would make the downstream
/// deltas disagree (a diff could only re-send the whole key).
///
/// Pure and deterministic: it only looks at the order of `runs` (oldest first) and their
/// statuses, so a cold replay evicts the same set event by event. Within the budget the runs
/// come back unchanged, keeping the references of untouched runs and the fast path of the
/// deltas.
pub fn evict_for_entry_budget(
    runs: Vec<WorkflowRunState>,
    event_run_id: &str,
) -> Vec<WorkflowRunState> {
    let mut total: usize = runs
        .iter()
        .map(|run| run.nodes.len() + run.actors.len())
        .sum();
    if total <= WORKFLOW_RUNS_LIMITS.max_total_entries {
        return runs;
    }
    let mut remaining = runs;
    while total > WORKFLOW_RUNS_LIMITS.max_total_entries {
        let index = remaining
            .iter()
            .position(|run| run.run_id != event_run_id && !run.status.is_live());
        // Nothing can be evicted (all running, or only the event's own run is left): keep them
        // even over budget. Honestly over by a little beats wiping a live run off the panel to
        // defend a number.
        let Some(index) = index else { break };
        let evicted = remaining.remove(index);
        total -= evicted.nodes.len() + evicted.actors.len();
    }
    remaining
}

/// The step counts of a run (`{ total, settled }` of `workflowRunStepCounts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowRunStepCounts {
    /// Steps in total.
    pub total: u64,
    /// Settled steps.
    pub settled: u64,
}

/// How many steps a run took and how many settled: **table plus off-table**.
///
/// The read sides (run card, timeline summary, TUI mirror) must all go through this one
/// function: before, each counted `nodes` on its own, so the same run that hit the bound
/// showed three numbers in three places, all three smaller than the real step count.
pub fn workflow_run_step_counts(run: &WorkflowRunState) -> WorkflowRunStepCounts {
    let settled_in_list = run
        .nodes
        .iter()
        .filter(|node| node.phase == WorkflowRunNodePhase::Settled)
        .count() as u64;
    WorkflowRunStepCounts {
        total: run.nodes.len() as u64 + run.usage.nodes_unlisted.unwrap_or(0),
        settled: settled_in_list + run.usage.nodes_unlisted_settled.unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zcode_protocol_v4::workflow_runs::{
        WorkflowRunActor, WorkflowRunActorStatus, WorkflowRunNode, WorkflowRunStatus,
    };

    fn usage(unlisted: Option<u64>, settled: Option<u64>) -> WorkflowRunUsage {
        WorkflowRunUsage {
            spent_tokens: 0,
            nodes_used: 0,
            nodes_unlisted: unlisted,
            nodes_unlisted_settled: settled,
        }
    }

    fn event(
        rejected: bool,
        advances: bool,
        event_type: &str,
        cached: bool,
    ) -> UnlistedInstanceEvent {
        UnlistedInstanceEvent {
            rejected,
            advances_water_mark: advances,
            event_type: event_type.to_string(),
            cached,
        }
    }

    fn node(ordinal: u64, phase: WorkflowRunNodePhase) -> WorkflowRunNode {
        WorkflowRunNode {
            site_id: "agent#1".to_string(),
            ordinal,
            kind: None,
            phase,
            outcome: None,
            cached: None,
            actor_site_id: None,
            actor_ordinal: None,
            phase_name: None,
            instructions_head: None,
            turn: None,
            tool_calls: None,
            last_tool: None,
        }
    }

    fn actor(ordinal: u64) -> WorkflowRunActor {
        WorkflowRunActor {
            site_id: "agent#1".to_string(),
            ordinal,
            name: None,
            session_id: None,
            status: WorkflowRunActorStatus::Completed,
            phase_name: None,
            model: None,
        }
    }

    fn run(id: &str, status: WorkflowRunStatus, entries: usize) -> WorkflowRunState {
        WorkflowRunState {
            run_id: id.to_string(),
            tool_call_id: None,
            status,
            stop_reason: None,
            resumed_from: None,
            superseded_by: None,
            usage: usage(None, None),
            error: None,
            resumable: None,
            result_preview: None,
            actors: (0..entries as u64 / 2).map(actor).collect(),
            nodes: (0..(entries - entries / 2) as u64)
                .map(|i| node(i, WorkflowRunNodePhase::Settled))
                .collect(),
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
            last_event_sequence: 0,
        }
    }

    #[test]
    fn counting_ignores_listed_and_stale_events() {
        let base = usage(None, None);
        assert_eq!(
            count_unlisted_instance(&base, &event(false, true, "node-queued", false)),
            base
        );
        assert_eq!(
            count_unlisted_instance(&base, &event(true, false, "node-queued", false)),
            base
        );
        assert_eq!(
            count_unlisted_instance(&base, &event(true, true, "node-executing", false)),
            base
        );
    }

    #[test]
    fn births_and_settlements_count() {
        let base = usage(None, None);
        let queued = count_unlisted_instance(&base, &event(true, true, "node-queued", false));
        assert_eq!(queued, usage(Some(1), None));
        let settled = count_unlisted_instance(&queued, &event(true, true, "node-settled", false));
        assert_eq!(settled, usage(Some(1), Some(1)));
        let cached = count_unlisted_instance(&settled, &event(true, true, "node-settled", true));
        assert_eq!(cached, usage(Some(2), Some(2)));
    }

    #[test]
    fn discounting_clamps_and_removes_the_key() {
        assert_eq!(
            discount_unlisted_instance(&usage(None, Some(3))),
            usage(None, Some(3))
        );
        assert_eq!(
            discount_unlisted_instance(&usage(Some(2), Some(1))),
            usage(Some(1), Some(1))
        );
        assert_eq!(
            discount_unlisted_instance(&usage(Some(1), None)),
            usage(None, None)
        );
        let serialized = serde_json::to_string(&discount_unlisted_instance(&usage(Some(1), None)))
            .unwrap_or_default();
        assert_eq!(serialized, r#"{"spentTokens":0,"nodesUsed":0}"#);
    }

    #[test]
    fn the_budget_evicts_the_oldest_terminal_runs_only() {
        let runs = vec![
            run("live", WorkflowRunStatus::Running, 3_000),
            run("old", WorkflowRunStatus::Completed, 2_000),
            run("event", WorkflowRunStatus::Errored, 1_000),
            run("newer", WorkflowRunStatus::Stopped, 1_000),
        ];
        let kept = evict_for_entry_budget(runs, "event");
        let ids: Vec<&str> = kept.iter().map(|r| r.run_id.as_str()).collect();
        assert_eq!(ids, ["live", "event", "newer"]);

        let within = vec![run("a", WorkflowRunStatus::Completed, 10)];
        assert_eq!(evict_for_entry_budget(within.clone(), "x"), within);

        let stuck = vec![
            run("a", WorkflowRunStatus::Running, 4_000),
            run("b", WorkflowRunStatus::Pending, 4_000),
        ];
        assert_eq!(evict_for_entry_budget(stuck, "z").len(), 2);
    }

    #[test]
    fn step_counts_add_the_off_table_entries() {
        let mut state = run("r", WorkflowRunStatus::Running, 0);
        state.nodes = vec![
            node(0, WorkflowRunNodePhase::Settled),
            node(1, WorkflowRunNodePhase::Executing),
        ];
        state.usage = usage(Some(5), Some(2));
        assert_eq!(
            workflow_run_step_counts(&state),
            WorkflowRunStepCounts {
                total: 7,
                settled: 3
            }
        );
    }
}
