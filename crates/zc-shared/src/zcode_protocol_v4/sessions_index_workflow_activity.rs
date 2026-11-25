//! Port of `packages/shared/src/zcode-protocol-v4/sessions-index-workflow-activity.ts`: the
//! workflow run summary of sessions-index.
//!
//! The side bar draws "workflow icon + mini track lights + current phase name" under a session
//! title, but must not subscribe to the whole workflowRuns for that (the authoritative
//! conversation projection, changing at the pace of run progress). Here the `workflowRuns` +
//! `backgroundWorks` of the same snapshot are derived into a **bounded** summary holding only
//! the fields the side bar really reads: pure functions, no clock; "when ended rows fold" is
//! decided by the renderer's acknowledged set, no time is recorded here.
//!
//! Differences from the TypeScript: the input object of `deriveSessionWorkflowActivity` is
//! [`SessionWorkflowActivityInput`]; the inline `hole` enum is [`SessionWorkflowPhaseHole`].

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;
use zc_json::utf16;
use zc_schema::schema::{Schema, array, enum_, number, object, string};

use crate::zcode_protocol_v4::core::timestamp_schema;
use crate::zcode_protocol_v4::snapshot::{BackgroundWorkKind, BackgroundWorkSummary};
use crate::zcode_protocol_v4::workflow_runs::{
    WORKFLOW_RUNS_LIMITS, WorkflowRunActorStatus, WorkflowRunHoleState, WorkflowRunNode,
    WorkflowRunNodePhase, WorkflowRunState, WorkflowRunStatus, WorkflowRunStopReason,
    WorkflowRunsState, workflow_run_schema,
};

/// The most runs sent per session: running ones first in start order, then the most recently
/// ended.
pub const SESSION_WORKFLOW_ACTIVITY_MAX_RUNS: usize = 4;

/// The four states of a station light, the same vocabulary as the card timeline
/// (`STATUS_DOT`; `sessionWorkflowPhaseStatusSchema`). Control flow gives the skeleton: while
/// running the current phase is running, entered ones done, the rest pending; completed: entered
/// ones done; errored: the current one failed; stopped: the current one pending.
///
/// Member nodes add one rule: while the run is running, a node **born at this station** that is
/// really running right now lights it. Parallel phases can therefore burn at the same time:
/// control flow only remembers the last marker, while A's subagents keep working after B's
/// marker. Nodes only ever say "still running", never turn done / failed / pending into anything
/// else: the failure word belongs to control flow.
pub fn session_workflow_phase_status_schema() -> Schema {
    enum_(&["pending", "running", "done", "failed"])
}

/// The type inferred from [`session_workflow_phase_status_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionWorkflowPhaseStatus {
    /// Not reached.
    Pending,
    /// Running.
    Running,
    /// Done.
    Done,
    /// Failed.
    Failed,
}

/// The hole state of a station.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionWorkflowPhaseHole {
    /// Not reached yet.
    Open,
    /// The run waits here for the main agent's fill.
    Waiting,
}

/// One station (`sessionWorkflowPhaseSummarySchema`).
pub fn session_workflow_phase_summary_schema() -> Schema {
    object([
        (
            "name",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_phase_name_length),
        ),
        ("status", session_workflow_phase_status_schema()),
        (
            "alongside",
            array(number().int().nonnegative())
                .max(WORKFLOW_RUNS_LIMITS.max_phases)
                .optional(),
        ),
        ("hole", enum_(&["open", "waiting"]).optional()),
    ])
}

/// The type inferred from [`session_workflow_phase_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWorkflowPhaseSummary {
    /// The station name.
    pub name: String,
    /// The light.
    pub status: SessionWorkflowPhaseStatus,
    /// The **indices** (into this `phases` array) of other stations still running when this one
    /// was entered, from `run.phaseAlongside`. The side bar draws a double line between two
    /// parallel stations from it. Only the declared-table path has this fact; the degraded path
    /// (entered phases) is assembled in entry order and has no parallelism, so the key is then
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alongside: Option<Vec<u64>>,
    /// This station is a **hole still open** (docs/dynamic-workflow/presentation.md "Holes on
    /// the timeline"): `open` = not reached yet, `waiting` = the run stops here waiting for the
    /// main agent's fill. The side bar draws the light dashed (warning color while waiting).
    /// After the fill it is an ordinary station and the key is absent. Only the declared-table
    /// path has this fact (`run.phaseHoles`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole: Option<SessionWorkflowPhaseHole>,
}

fn shape_field(schema: &Schema, key: &str) -> Schema {
    schema
        .shape()
        .and_then(|shape| shape.iter().find(|(name, _)| name == key))
        .map(|(_, field)| field.clone())
        .expect("the workflow run schema is an object with this field")
}

/// One run line (`sessionWorkflowRunSummarySchema`).
pub fn session_workflow_run_summary_schema() -> Schema {
    let run = workflow_run_schema();
    object([
        ("runId", string().min(1)),
        ("toolCallId", string().min(1).optional()),
        ("name", string().min(1).optional()),
        ("status", shape_field(&run, "status")),
        ("stopReason", shape_field(&run, "stopReason")),
        ("startedAt", timestamp_schema().optional()),
        (
            "phases",
            array(session_workflow_phase_summary_schema()).max(WORKFLOW_RUNS_LIMITS.max_phases),
        ),
        (
            "currentPhase",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_phase_name_length)
                .optional(),
        ),
        ("agentsWorking", number().int().nonnegative()),
        (
            "waitingHole",
            string()
                .min(1)
                .max(WORKFLOW_RUNS_LIMITS.max_phase_name_length)
                .optional(),
        ),
    ])
}

/// The type inferred from [`session_workflow_run_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionWorkflowRunSummary {
    /// The run.
    pub run_id: String,
    /// The tool call id of the starting row: the key that opens the run pane when the run line
    /// is clicked; directly launched runs have one too (`launch-` prefix).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The title of the workflow background work (= the run's display name); absent when the
    /// projection has no matching background work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The run status.
    pub status: WorkflowRunStatus,
    /// The stop reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// When the background work started, for the elapsed time of the tooltip; absent without a
    /// background work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// The stations, in declaration order: `run.phaseNames` (the declared table run-launched
    /// brings) when present, otherwise the entered phases + the current phase (entry order).
    /// With neither, empty, and the UI draws one implicit station "Workflow".
    pub phases: Vec<SessionWorkflowPhaseSummary>,
    /// The current phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_phase: Option<String>,
    /// The number of subagents with status === "running" (the tooltip's "{n} agents working").
    pub agents_working: u64,
    /// The name of the hole waiting for the main agent's fill (the `name` of the first waiting
    /// entry of `run.holes`): the side bar run line writes "{name} - waiting for a fill"
    /// ("The sidebar" of "Holes on the timeline", docs/dynamic-workflow/presentation.md). Absent
    /// without a parked hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_hole: Option<String>,
}

/// The workflow activity of a session (`sessionWorkflowActivitySchema`).
pub fn session_workflow_activity_schema() -> Schema {
    object([(
        "runs",
        array(session_workflow_run_summary_schema()).max(SESSION_WORKFLOW_ACTIVITY_MAX_RUNS),
    )])
}

/// The type inferred from [`session_workflow_activity_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWorkflowActivity {
    /// The run lines.
    pub runs: Vec<SessionWorkflowRunSummary>,
}

/// `pending` or `running`.
pub fn is_session_workflow_run_live(status: WorkflowRunStatus) -> bool {
    matches!(
        status,
        WorkflowRunStatus::Pending | WorkflowRunStatus::Running
    )
}

/// "This node is really running right now": arm for arm the running arm of packages/ui's
/// `statusOfRunNode`, and the same set the reducer uses for the actor three-state status
/// (workflow-runs-reducer.ts), so the station lights and "{n} agents working" always call the
/// same thing running.
///
/// `dispatched` / `waiting` do not count: the first is the short phase "session ready, first
/// request not admitted yet", the second waits for a slot or backs off; `node-executing` says
/// when it really went out.
fn is_run_node_running(node: &WorkflowRunNode) -> bool {
    matches!(
        node.phase,
        WorkflowRunNodePhase::Executing
            | WorkflowRunNodePhase::Repairing
            | WorkflowRunNodePhase::Nudged
    )
}

/// The rule joining a station name with an instance's birth stamp. Rule for rule the same as
/// packages/ui's `phaseNameMatches` (workflow-graph/phase-name.ts): an exact match, with a
/// prefix fallback only when the station name **reaches the bound exactly**; the prefix only
/// opens when a truncation really happened, otherwise "Plan" would claim "Plan repair". That
/// helper lives in the ui layer and shared cannot depend back on it, so the same rule is inlined
/// here.
fn phase_name_matches(station_name: &str, stamp: &str) -> bool {
    station_name == stamp
        || (utf16::len(station_name) >= WORKFLOW_RUNS_LIMITS.max_phase_name_length
            && stamp.starts_with(station_name))
}

/// The single derivation of the station table. The side bar run line (through `summarizeRun`)
/// and the task island's run line both read it, so the lights of both always say the same
/// thing; the task island writes no second version.
pub fn derive_session_workflow_phases(run: &WorkflowRunState) -> Vec<SessionWorkflowPhaseSummary> {
    let entered: HashSet<&str> = run
        .phases
        .iter()
        .flatten()
        .map(|phase| phase.name.as_str())
        .collect();
    let current = run.current_phase.as_deref();
    // The "running at the same time" indices speak of positions in the **declared table**, so
    // they only mean something on the declared-table path; the degraded path (entered phases +
    // the current phase) is another index space, and then the whole table is left out.
    let mut alongside: Option<&[Vec<u64>]> = None;
    // Holes still open (indices of the declared table); waiting ones are recognised by name
    // from `run.holes` (hole names are unique by rule 9012).
    let mut hole_indexes: HashSet<u64> = HashSet::new();
    let waiting_names: HashSet<&str> = run
        .holes
        .iter()
        .flatten()
        .filter(|hole| hole.state == WorkflowRunHoleState::Waiting)
        .map(|hole| hole.name.as_str())
        .collect();
    let names: Vec<&str> = match run.phase_names.as_deref() {
        Some(declared) if !declared.is_empty() => {
            alongside = run.phase_alongside.as_deref();
            hole_indexes = run.phase_holes.iter().flatten().copied().collect();
            declared.iter().map(String::as_str).collect()
        }
        _ => {
            let mut names: Vec<&str> = run
                .phases
                .iter()
                .flatten()
                .map(|phase| phase.name.as_str())
                .collect();
            if let Some(current) = current
                && !entered.contains(current)
            {
                names.push(current);
            }
            names
        }
    };
    let live = is_session_workflow_run_live(run.status);
    // The birth stamps of running nodes. When the run is not running the table is empty: nobody
    // is still working in a terminal run, even if some settled event did not land in time (the
    // same stance as "terminal beats everything" of the actor three-state status).
    let burning: Vec<&str> = if live {
        run.nodes
            .iter()
            .filter(|node| is_run_node_running(node))
            .filter_map(|node| node.phase_name.as_deref())
            .collect()
    } else {
        Vec::new()
    };
    let emitted = names.len().min(WORKFLOW_RUNS_LIMITS.max_phases);
    names
        .iter()
        .take(WORKFLOW_RUNS_LIMITS.max_phases)
        .enumerate()
        .map(|(index, &name)| {
            let is_current = Some(name) == current;
            let was_entered = entered.contains(name) || is_current;
            // A node born at this station still runs -> this station still burns, even if
            // control flow long moved on to the next marker.
            let burning_here = burning.iter().any(|stamp| phase_name_matches(name, stamp));
            let status = if live {
                if is_current || burning_here {
                    SessionWorkflowPhaseStatus::Running
                } else if was_entered {
                    SessionWorkflowPhaseStatus::Done
                } else {
                    SessionWorkflowPhaseStatus::Pending
                }
            } else if run.status == WorkflowRunStatus::Completed {
                if was_entered {
                    SessionWorkflowPhaseStatus::Done
                } else {
                    SessionWorkflowPhaseStatus::Pending
                }
            } else if run.status == WorkflowRunStatus::Errored {
                if is_current {
                    SessionWorkflowPhaseStatus::Failed
                } else if was_entered {
                    SessionWorkflowPhaseStatus::Done
                } else {
                    SessionWorkflowPhaseStatus::Pending
                }
            } else if !is_current && was_entered {
                // stopped: control flow stopped at the current phase, which neither completed
                // nor failed: it keeps a hollow light.
                SessionWorkflowPhaseStatus::Done
            } else {
                SessionWorkflowPhaseStatus::Pending
            };
            // After cutting the table the index space narrows with it: references to cut
            // stations are dropped too, and an empty remainder creates no key.
            let beside: Vec<u64> = alongside
                .and_then(|table| table.get(index))
                .map(|others| {
                    others
                        .iter()
                        .copied()
                        .filter(|&other| other < emitted as u64 && other != index as u64)
                        .collect()
                })
                .unwrap_or_default();
            // Hole stations: waiting ones by `run.holes` (unique names), the rest named by the
            // index table are holes not reached yet.
            let hole = if waiting_names.contains(name) {
                Some(SessionWorkflowPhaseHole::Waiting)
            } else if hole_indexes.contains(&(index as u64)) {
                Some(SessionWorkflowPhaseHole::Open)
            } else {
                None
            };
            SessionWorkflowPhaseSummary {
                name: name.to_string(),
                status,
                alongside: if beside.is_empty() {
                    None
                } else {
                    Some(beside)
                },
                hole,
            }
        })
        .collect()
}

fn summarize_run(
    run: &WorkflowRunState,
    work: Option<&BackgroundWorkSummary>,
) -> SessionWorkflowRunSummary {
    let name = work
        .map(|work| work.title.trim_matches(is_js_whitespace))
        .filter(|name| !name.is_empty());
    // Only a running run can be "waiting for a fill": the reducer already stripped the waiting
    // records of terminal runs, this guards once more.
    let waiting_hole = if is_session_workflow_run_live(run.status) {
        run.holes
            .iter()
            .flatten()
            .find(|hole| hole.state == WorkflowRunHoleState::Waiting)
            .map(|hole| hole.name.clone())
    } else {
        None
    };
    SessionWorkflowRunSummary {
        run_id: run.run_id.clone(),
        tool_call_id: run.tool_call_id.clone(),
        name: name.map(str::to_string),
        status: run.status,
        stop_reason: run.stop_reason,
        started_at: work.map(|work| work.started_at),
        phases: derive_session_workflow_phases(run),
        current_phase: run.current_phase.clone(),
        agents_working: run
            .actors
            .iter()
            .filter(|actor| actor.status == WorkflowRunActorStatus::Running)
            .count() as u64,
        waiting_hole,
    }
}

/// The input of [`derive_session_workflow_activity`].
#[derive(Debug, Clone, Copy)]
pub struct SessionWorkflowActivityInput<'a> {
    /// The workflow runs of the snapshot.
    pub workflow_runs: Option<&'a WorkflowRunsState>,
    /// The background works of the snapshot.
    pub background_works: &'a [BackgroundWorkSummary],
}

/// Derives a session's workflow run summary from the `workflowRuns` + `backgroundWorks` of the
/// same snapshot. Running runs (pending / running) come first in `runs[]` order (= start
/// order); then the ended ones, by the background work's `endedAt` descending, and by `runs[]`
/// order descending without endedAt (later created = newer). The total is cut to 4. A session
/// without any run gives `None` (the key is absent entirely, so old CLIs change nothing).
pub fn derive_session_workflow_activity(
    input: SessionWorkflowActivityInput<'_>,
) -> Option<SessionWorkflowActivity> {
    let runs = &input.workflow_runs?.runs;
    if runs.is_empty() {
        return None;
    }
    let mut work_by_run_id: HashMap<&str, &BackgroundWorkSummary> = HashMap::new();
    for work in input.background_works {
        if work.kind == BackgroundWorkKind::Workflow {
            work_by_run_id.insert(work.work_id.as_str(), work);
        }
    }
    let mut live: Vec<SessionWorkflowRunSummary> = Vec::new();
    let mut settled: Vec<(SessionWorkflowRunSummary, i64, usize)> = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        let work = work_by_run_id.get(run.run_id.as_str()).copied();
        let summary = summarize_run(run, work);
        if is_session_workflow_run_live(run.status) {
            live.push(summary);
        } else {
            settled.push((
                summary,
                work.and_then(|work| work.ended_at).unwrap_or(0),
                index,
            ));
        }
    }
    settled.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
    let runs = live
        .into_iter()
        .chain(settled.into_iter().map(|(summary, _, _)| summary))
        .take(SESSION_WORKFLOW_ACTIVITY_MAX_RUNS)
        .collect();
    Some(SessionWorkflowActivity { runs })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::zcode_protocol_v4::workflow_runs::WorkflowRunNodeOutcome;

    fn run(overrides: Value) -> WorkflowRunState {
        let mut base = json!({
            "status": "running",
            "usage": {"spentTokens": 0, "nodesUsed": 0},
            "actors": [],
            "nodes": [],
            "lastEventSequence": 0
        });
        if let (Value::Object(base), Value::Object(extra)) = (&mut base, overrides) {
            base.extend(extra);
        }
        serde_json::from_value(base).expect("a run")
    }

    fn work(overrides: Value) -> BackgroundWorkSummary {
        let mut base = json!({
            "kind": "workflow", "title": "Deep research", "status": "running",
            "startedAt": 1000, "anchorRowId": null
        });
        if let (Value::Object(base), Value::Object(extra)) = (&mut base, overrides) {
            base.extend(extra);
        }
        serde_json::from_value(base).expect("a work")
    }

    fn activity(
        runs: Vec<WorkflowRunState>,
        works: &[BackgroundWorkSummary],
    ) -> Option<SessionWorkflowActivity> {
        let state = WorkflowRunsState { revision: 1, runs };
        derive_session_workflow_activity(SessionWorkflowActivityInput {
            workflow_runs: Some(&state),
            background_works: works,
        })
    }

    fn statuses(summary: &SessionWorkflowRunSummary) -> Vec<SessionWorkflowPhaseStatus> {
        summary.phases.iter().map(|phase| phase.status).collect()
    }

    use SessionWorkflowPhaseStatus::{Done, Failed, Pending, Running};

    #[test]
    fn absent_without_runs() {
        assert_eq!(
            derive_session_workflow_activity(SessionWorkflowActivityInput {
                workflow_runs: None,
                background_works: &[]
            }),
            None
        );
        assert_eq!(activity(Vec::new(), &[]), None);
    }

    #[test]
    fn parallel_stations_burn_together() {
        let phases = |node: Value| {
            let r = run(json!({
                "runId": "r1", "phaseNames": ["A", "B", "C"], "phaseAlongside": [[], [0], []],
                "phases": [{"name": "A", "rounds": 1}, {"name": "B", "rounds": 1}],
                "currentPhase": "B", "nodes": [node]
            }));
            statuses(&activity(vec![r], &[]).expect("activity").runs[0])
        };
        let node = |phase: &str, stamp: Option<&str>| {
            let mut n = json!({"siteId": "ask#1", "ordinal": 0, "phase": phase});
            if let Some(stamp) = stamp {
                n["phaseName"] = json!(stamp);
            }
            n
        };
        assert_eq!(
            phases(node("executing", Some("A"))),
            [Running, Running, Pending]
        );
        assert_eq!(phases(node("repairing", Some("A")))[0], Running);
        assert_eq!(phases(node("nudged", Some("A")))[0], Running);
        assert_eq!(phases(node("dispatched", Some("A")))[0], Done);
        let mut failed = node("settled", Some("A"));
        failed["outcome"] =
            serde_json::to_value(WorkflowRunNodeOutcome::Failed).unwrap_or_default();
        assert_eq!(phases(failed), [Done, Running, Pending]);
        assert_eq!(phases(node("executing", None)), [Done, Running, Pending]);
        assert_eq!(
            phases(node("executing", Some("Z"))),
            [Done, Running, Pending]
        );
    }

    #[test]
    fn terminal_runs_light_nothing_from_nodes() {
        let r = run(json!({
            "runId": "r1", "status": "stopped", "stopReason": "user", "phaseNames": ["A", "B"],
            "phases": [{"name": "A", "rounds": 1}], "currentPhase": "B",
            "nodes": [{"siteId": "ask#1", "ordinal": 1, "phase": "executing", "phaseName": "A"}]
        }));
        assert_eq!(
            statuses(&activity(vec![r], &[]).expect("activity").runs[0]),
            [Done, Pending]
        );
    }

    #[test]
    fn terminal_lights() {
        let make = |id: &str, extra: Value| {
            let mut r = json!({
                "runId": id, "phaseNames": ["a", "b", "c"],
                "phases": [{"name": "a", "rounds": 1}, {"name": "b", "rounds": 1}],
                "currentPhase": "b"
            });
            if let (Value::Object(r), Value::Object(extra)) = (&mut r, extra) {
                r.extend(extra);
            }
            run(r)
        };
        let result = activity(
            vec![
                make("done", json!({"status": "completed"})),
                make("err", json!({"status": "errored"})),
                make("stop", json!({"status": "stopped", "stopReason": "user"})),
            ],
            &[],
        )
        .expect("activity");
        let by_id = |id: &str| {
            result
                .runs
                .iter()
                .find(|r| r.run_id == id)
                .expect("run")
                .clone()
        };
        assert_eq!(statuses(&by_id("done")), [Done, Done, Pending]);
        assert_eq!(statuses(&by_id("err")), [Done, Failed, Pending]);
        assert_eq!(statuses(&by_id("stop")), [Done, Pending, Pending]);
        assert_eq!(by_id("stop").stop_reason, Some(WorkflowRunStopReason::User));
        assert_eq!(by_id("done").stop_reason, None);
    }

    #[test]
    fn ordering_and_the_cap() {
        let result = activity(
            vec![
                run(json!({"runId": "old-done", "status": "completed"})),
                run(json!({"runId": "live-1", "status": "pending"})),
                run(json!({"runId": "new-done", "status": "errored"})),
                run(json!({"runId": "live-2"})),
                run(json!({"runId": "no-work-done", "status": "stopped"})),
                run(json!({"runId": "live-3"})),
            ],
            &[
                work(json!({"workId": "old-done", "status": "resultPending", "endedAt": 10})),
                work(json!({"workId": "new-done", "status": "failed", "endedAt": 20})),
            ],
        )
        .expect("activity");
        let ids: Vec<&str> = result.runs.iter().map(|r| r.run_id.as_str()).collect();
        assert_eq!(ids, ["live-1", "live-2", "live-3", "new-done"]);
    }

    #[test]
    fn alongside_is_cut_with_the_table_and_holes_are_marked() {
        let r = run(json!({
            "runId": "r1", "phaseNames": ["A", "B", "H"], "phaseAlongside": [[], [0, 7, 1], []],
            "phaseHoles": [2], "currentPhase": "A",
            "holes": [{"siteId": "hole#00000001", "ordinal": 0, "name": "B", "state": "waiting"}]
        }));
        let summary = activity(
            vec![r],
            &[work(json!({"workId": "r1", "title": "  Research "}))],
        )
        .expect("activity")
        .runs
        .remove(0);
        assert_eq!(summary.name.as_deref(), Some("Research"));
        assert_eq!(summary.started_at, Some(1000));
        assert_eq!(summary.waiting_hole.as_deref(), Some("B"));
        assert_eq!(summary.phases[1].alongside, Some(vec![0]));
        assert_eq!(
            summary.phases[1].hole,
            Some(SessionWorkflowPhaseHole::Waiting)
        );
        assert_eq!(summary.phases[2].hole, Some(SessionWorkflowPhaseHole::Open));
        let schema_ok = session_workflow_activity_schema()
            .parse(
                &serde_json::to_value(SessionWorkflowActivity {
                    runs: vec![summary],
                })
                .unwrap_or_default(),
            )
            .is_ok();
        assert!(schema_ok);
    }
}
