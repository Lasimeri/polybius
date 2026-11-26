//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-phases.ts`: the phase part of the
//! `workflowRuns` reduction (`run-launched` and `phase-entered`).
//!
//! Difference from the TypeScript: the run is taken and returned by value, the payload is a
//! `serde_json::Map`.

use serde_json::{Map, Value};
use zc_json::utf16;

use super::workflow_runs::{WORKFLOW_RUNS_LIMITS, WorkflowRunPhase, WorkflowRunState};
use super::workflow_runs_holes::read_phase_holes;

/// `Number.isInteger(value)` for a JSON number.
fn integer(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    (number.is_finite() && number.fract() == 0.0).then_some(number)
}

fn bounded_phase_name(raw: &str) -> String {
    utf16::slice(raw, 0, WORKFLOW_RUNS_LIMITS.max_phase_name_length as i64)
}

/// The reduction of `run-launched`: the anchor (inputId) is a matter of event attribution and the
/// state does not hold it; only the phase table the script declares, `phaseNames`, is carried
/// here, in declaration order, clipped to the same pair of bounds as `phases`. Absent or an empty
/// table: returned as is (only the water mark rises) and the key is not created; the UI draws an
/// implicit station from the absence. Recorded once per life, so the `run-started` of a resume
/// does not clear it and replays change nothing event by event.
///
/// The "running at the same time" table `phaseAlongside` rides along (its indexes point exactly
/// into the accepted `phaseNames`), so it is only read once the name table stands, and clipped to
/// that table's length; see [`read_phase_alongside`].
pub fn reduce_run_launched(
    mut run: WorkflowRunState,
    payload: &Map<String, Value>,
) -> WorkflowRunState {
    let Some(Value::Array(raw_names)) = payload.get("phaseNames") else {
        return run;
    };
    let mut phase_names: Vec<String> = Vec::new();
    for raw in raw_names {
        let Value::String(raw) = raw else {
            continue;
        };
        let name = bounded_phase_name(raw);
        if name.is_empty() {
            continue;
        }
        phase_names.push(name);
        if phase_names.len() >= WORKFLOW_RUNS_LIMITS.max_phases {
            break;
        }
    }
    if phase_names.is_empty() {
        return run;
    }
    let phase_alongside = read_phase_alongside(payload.get("phaseAlongside"), phase_names.len());
    // The hole index table (docs/dynamic-workflow/presentation.md "Holes on the timeline") takes
    // the same stance as the "running at the same time" table: it rides on the declared table,
    // and its indexes are clipped to the accepted table.
    let phase_holes = read_phase_holes(
        payload.get("holes").unwrap_or(&Value::Null),
        phase_names.len(),
    );
    run.phase_names = Some(phase_names);
    if phase_alongside.is_some() {
        run.phase_alongside = phase_alongside;
    }
    if phase_holes.is_some() {
        run.phase_holes = phase_holes;
    }
    run
}

/// Carries the "running at the same time" table, only called after `phaseNames` was accepted.
///
/// The indexes point into the **accepted** name table, so the whole table is clipped to its
/// length (padded with empty arrays when the payload is shorter), and every item is checked once
/// more: an integer, inside `[0, count)`, not itself (a phase does not run alongside itself),
/// deduplicated in order, the count within the same bound. An index out of range would make the
/// side bar draw a double line to a station that does not exist, so better to draw less.
///
/// When nothing is left, `None`: the key is not created and the UI draws a straight line from the
/// absence, the same stance as an empty `phaseNames`.
fn read_phase_alongside(raw: Option<&Value>, count: usize) -> Option<Vec<Vec<u64>>> {
    let Some(Value::Array(raw)) = raw else {
        return None;
    };
    let mut out: Vec<Vec<u64>> = Vec::new();
    let mut any = false;
    for index in 0..count {
        let mut indexes: Vec<u64> = Vec::new();
        if let Some(Value::Array(entry)) = raw.get(index) {
            for value in entry {
                let Some(value) = integer(value) else {
                    continue;
                };
                if value < 0.0 || value >= count as f64 || value == index as f64 {
                    continue;
                }
                let value = value as u64;
                if indexes.contains(&value) {
                    continue;
                }
                indexes.push(value);
                if indexes.len() >= WORKFLOW_RUNS_LIMITS.max_phases {
                    break;
                }
            }
        }
        if !indexes.is_empty() {
            any = true;
        }
        out.push(indexes);
    }
    any.then_some(out)
}

/// The reduction of `phase-entered`: control flow passed a `phase("...")` marker. It lives outside
/// the main reducer file for the same reason as the concurrency observation: the main file's
/// max-lines gate.
///
/// Nodes / actors are not touched: a marker is not a step of work. `rounds` takes the **max**
/// rather than +1: on a resume re-run the engine sends the prefix again (a marker has no journal
/// row to deduplicate by), and the monotonic reduction makes replays change nothing event by
/// event; an absent ordinal (old CLI / damaged payload) counts as 1. The bound semantics are the
/// same family as actors / nodes: refuse new entries, update existing ones as usual, the facts
/// beyond the bound stay in the journal; `currentPhase` is not bounded: "where control flow is" is
/// a fact and is said even when it cannot enter the table.
pub fn reduce_phase_entered(
    mut run: WorkflowRunState,
    payload: &Map<String, Value>,
) -> WorkflowRunState {
    let Some(Value::String(raw)) = payload.get("name") else {
        return run;
    };
    let name = bounded_phase_name(raw);
    if name.is_empty() {
        return run;
    }
    let ordinal = payload
        .get("ordinal")
        .and_then(integer)
        .filter(|ordinal| *ordinal > 0.0)
        .map_or(1, |ordinal| ordinal as u64);
    let mut phases = run.phases.take().unwrap_or_default();
    let mut truncated = run.truncated == Some(true);
    if let Some(current) = phases.iter_mut().find(|phase| phase.name == name) {
        if current.rounds < ordinal {
            current.rounds = ordinal;
        }
    } else if phases.len() >= WORKFLOW_RUNS_LIMITS.max_phases {
        truncated = true;
    } else {
        phases.push(WorkflowRunPhase {
            name: name.clone(),
            rounds: ordinal,
        });
    }
    run.phases = Some(phases);
    run.current_phase = Some(name);
    if truncated {
        run.truncated = Some(true);
    }
    run
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn run() -> WorkflowRunState {
        serde_json::from_value(json!({
            "runId": "r", "status": "running", "usage": {"spentTokens": 0, "nodesUsed": 0},
            "actors": [], "nodes": [], "lastEventSequence": 1
        }))
        .expect("run")
    }

    fn payload(value: Value) -> Map<String, Value> {
        value.as_object().expect("object").clone()
    }

    #[test]
    fn launched_and_entered() {
        let launched = reduce_run_launched(
            run(),
            &payload(json!({"phaseNames": ["a", "", 3, "b"],
                "phaseAlongside": [[1, 1, 0, 5], []]})),
        );
        assert_eq!(
            launched.phase_names,
            Some(vec!["a".to_string(), "b".to_string()])
        );
        assert_eq!(launched.phase_alongside, Some(vec![vec![1], vec![]]));
        let unchanged = reduce_run_launched(run(), &payload(json!({"phaseNames": []})));
        assert_eq!(unchanged.phase_names, None);

        let entered = reduce_phase_entered(run(), &payload(json!({"name": "a", "ordinal": 3})));
        let entered = reduce_phase_entered(entered, &payload(json!({"name": "a", "ordinal": 2})));
        assert_eq!(
            entered.phases,
            Some(vec![WorkflowRunPhase {
                name: "a".to_string(),
                rounds: 3
            }])
        );
        assert_eq!(entered.current_phase.as_deref(), Some("a"));
    }
}
