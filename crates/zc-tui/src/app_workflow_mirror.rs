//! Port of `apps/zcode-cli/packages/tui/src/app-workflow-mirror.ts`: the TUI's mirror of the
//! `workflowRuns` state.
//!
//! One clock: the run state is kept **only** by the shared reducer, event by event
//! (`zc_shared::zcode_protocol_v4::workflow_runs_reducer`, the same implementation as the v4
//! projection), plus a one-time seed at cold start or resume. No polling.
//!
//! The mirror holds two things more than the protocol state, both on purpose:
//! 1. `log_tail_by_run_id`: log events are **not** in the `workflowRuns` schema (they only go to
//!    the journal), but the expanded details show the log tail, so the TUI keeps the latest few
//!    (bounded).
//! 2. `seed_by_run_id`: the **display** metadata (label, updatedAt) the cold seed brought from
//!    `listDynamicWorkflowRuns`. Run state (status, steps, usage, resumable) never comes from the
//!    summary: at cold start or `/resume` the journal's events are replayed into the same reducer.
//!
//! Differences: "no change returns the same reference" is "no change returns the mirror as it
//! was" (the value is moved through). The records keyed by run id are `BTreeMap`s; no reader
//! depends on their order.

use std::collections::BTreeMap;

use serde_json::Value;
use zc_shared::zcode_protocol_v4::workflow_runs::{
    WorkflowRunActor, WorkflowRunState, WorkflowRunStatus, WorkflowRunStopReason, WorkflowRunUsage,
    WorkflowRunsState,
};
use zc_shared::zcode_protocol_v4::workflow_runs_caps;
use zc_shared::zcode_protocol_v4::workflow_runs_reducer::{
    WorkflowRunProgressEnvelope, reduce_workflow_runs_state,
};

/// The log tail bounds: entries and the length of one entry, so a talkative run cannot make
/// the mirror unbounded.
const TUI_WORKFLOW_LOG_TAIL_MAX_ENTRIES: usize = 10;
const TUI_WORKFLOW_LOG_TAIL_MAX_ENTRY_LENGTH: i64 = 200;

/// The **display** fields of the cold seed summary the TUI renders (run state always comes from
/// the replay). `label` and `updated_at` are additive optionals: absent until the server sends
/// them, and the renderer then falls back to the run id; no label is made up here.
#[derive(Debug, Clone, PartialEq)]
pub struct TuiWorkflowRunSeed {
    /// The run.
    pub run_id: String,
    /// Its display name.
    pub label: Option<String>,
    /// When it last changed.
    pub updated_at: Option<f64>,
}

/// The mirror.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TuiWorkflowMirror {
    /// The authoritative run state the shared reducer keeps.
    pub state: WorkflowRunsState,
    /// The latest log lines per run.
    pub log_tail_by_run_id: BTreeMap<String, Vec<String>>,
    /// The seed per run.
    pub seed_by_run_id: BTreeMap<String, TuiWorkflowRunSeed>,
}

/// `EMPTY_TUI_WORKFLOW_MIRROR`: revision 0, no runs, no logs, no seeds.
pub fn empty_tui_workflow_mirror() -> TuiWorkflowMirror {
    TuiWorkflowMirror::default()
}

/// One workflow progress event into the mirror; without a change the mirror comes back as it
/// was (the shared reducer's "None = no semantic change" is "no redraw" here).
pub fn apply_workflow_progress_to_mirror(
    mirror: TuiWorkflowMirror,
    envelope: &WorkflowRunProgressEnvelope,
) -> TuiWorkflowMirror {
    let state = reduce_workflow_runs_state(Some(&mirror.state), envelope, None);
    let appended = append_workflow_log_tail(&mirror.log_tail_by_run_id, envelope);
    if state.is_none() && appended.is_none() {
        return mirror;
    }
    let mut mirror = mirror;
    if let Some(state) = state {
        mirror.state = state;
    }
    if let Some((run_id, tail)) = appended {
        mirror.log_tail_by_run_id.insert(run_id, tail);
    }
    mirror
}

/// Cold seed: the display names of `listDynamicWorkflowRuns`'s session summary merged into the
/// mirror. Only metadata; no run state entry is made up.
pub fn seed_workflow_mirror(
    mirror: TuiWorkflowMirror,
    seeds: &[TuiWorkflowRunSeed],
) -> TuiWorkflowMirror {
    let mut mirror = mirror;
    for seed in seeds {
        if seed.run_id.is_empty() {
            continue;
        }
        if let Some(existing) = mirror.seed_by_run_id.get(&seed.run_id)
            && same_seed(existing, seed)
        {
            continue;
        }
        mirror
            .seed_by_run_id
            .insert(seed.run_id.clone(), seed.clone());
    }
    mirror
}

/// The step progress **settled / scheduled** (`nodesSettled`, `nodesTotal`). A dynamic
/// workflow has no static total, so the denominator is the scheduled count, never a percentage
/// of the whole. The counting lives in one place, the shared `workflowRunStepCounts`.
pub fn workflow_run_step_counts(run: &WorkflowRunState) -> (u64, u64) {
    let counts = workflow_runs_caps::workflow_run_step_counts(run);
    (counts.settled, counts.total)
}

/// Everything a run card renders.
#[derive(Debug, Clone, PartialEq)]
pub struct TuiWorkflowCard {
    /// The run.
    pub run_id: String,
    /// Its status.
    pub status: WorkflowRunStatus,
    /// Why a `stopped` run stopped.
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// Settled steps.
    pub nodes_settled: u64,
    /// Scheduled steps.
    pub nodes_total: u64,
    /// The seeded display name.
    pub label: Option<String>,
    /// Whether it can resume.
    pub resumable: Option<bool>,
    /// Its usage. A card made from a run always has one.
    pub usage: Option<WorkflowRunUsage>,
    /// Its actors.
    pub actors: Vec<WorkflowRunActor>,
    /// The latest log lines.
    pub log_tail: Vec<String>,
    /// The error.
    pub error: Option<String>,
    /// A preview of the result.
    pub result_preview: Option<String>,
    /// Whether the run state was cut to its bounds.
    pub truncated: Option<bool>,
}

/// The cards by `toolCallId` (the key from a tool card to its run's details). A run without a
/// tool call id has no card.
pub fn build_tui_workflow_card_index(
    mirror: &TuiWorkflowMirror,
) -> BTreeMap<String, TuiWorkflowCard> {
    mirror
        .state
        .runs
        .iter()
        .filter_map(|run| {
            let tool_call_id = run.tool_call_id.as_ref().filter(|id| !id.is_empty())?;
            Some((tool_call_id.clone(), card_from_run(run, mirror)))
        })
        .collect()
}

fn card_from_run(run: &WorkflowRunState, mirror: &TuiWorkflowMirror) -> TuiWorkflowCard {
    let (nodes_settled, nodes_total) = workflow_run_step_counts(run);
    TuiWorkflowCard {
        run_id: run.run_id.clone(),
        status: run.status,
        stop_reason: run.stop_reason,
        nodes_settled,
        nodes_total,
        label: mirror
            .seed_by_run_id
            .get(&run.run_id)
            .and_then(|seed| seed.label.clone()),
        resumable: run.resumable,
        usage: Some(run.usage.clone()),
        actors: run.actors.clone(),
        log_tail: mirror
            .log_tail_by_run_id
            .get(&run.run_id)
            .cloned()
            .unwrap_or_default(),
        error: run.error.clone(),
        result_preview: run.result_preview.clone(),
        truncated: run.truncated,
    }
}

/// The run's new log tail when the envelope is a log line, else `None`.
fn append_workflow_log_tail(
    current: &BTreeMap<String, Vec<String>>,
    envelope: &WorkflowRunProgressEnvelope,
) -> Option<(String, Vec<String>)> {
    if envelope.event_type.as_deref() != Some("log") {
        return None;
    }
    let run_id = envelope.run_id.as_ref().filter(|id| !id.is_empty())?;
    let message = log_message(envelope.payload.as_ref())?;
    let mut appended = current.get(run_id).cloned().unwrap_or_default();
    appended.push(message);
    let excess = appended
        .len()
        .saturating_sub(TUI_WORKFLOW_LOG_TAIL_MAX_ENTRIES);
    appended.drain(..excess);
    Some((run_id.clone(), appended))
}

/// The payload's `message` with whitespace runs collapsed to one space, trimmed and cut to 200
/// UTF-16 units; `None` when empty.
fn log_message(payload: Option<&Value>) -> Option<String> {
    let raw = payload?.get("message")?.as_str()?;
    let mut collapsed = String::with_capacity(raw.len());
    let mut in_space = false;
    for c in raw.chars() {
        if zc_json::number::is_js_whitespace(c) {
            if !in_space {
                collapsed.push(' ');
            }
            in_space = true;
        } else {
            collapsed.push(c);
            in_space = false;
        }
    }
    let collapsed = collapsed.trim_matches(' ');
    if collapsed.is_empty() {
        return None;
    }
    Some(zc_json::utf16::slice(
        collapsed,
        0,
        TUI_WORKFLOW_LOG_TAIL_MAX_ENTRY_LENGTH,
    ))
}

fn same_seed(left: &TuiWorkflowRunSeed, right: &TuiWorkflowRunSeed) -> bool {
    left.label == right.label && left.updated_at == right.updated_at
}
