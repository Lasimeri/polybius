//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-holes.ts`: the hole branch of
//! the `workflowRuns` reduction (`hole-reached` / `hole-filled`) and the hole indices on the
//! phase table.
//!
//! Split out of workflow-runs-reducer.ts (the max-lines gate, the same precedent as phases /
//! started). The contract is "The model" in "Holes on the timeline" of
//! docs/dynamic-workflow/presentation.md and "Holes" of
//! apps/zcode-cli/packages/dynamic-workflow/docs/execution-engine.md.
//!
//! Differences from the TypeScript:
//! - Event payloads are `serde_json::Map`s; reducers take the run by reference and return a new
//!   run (`Clone`), which equals the input when nothing changed.
//! - `nonEmptyString` / `boundedPhaseName` come from workflow-runs-entries.ts, which no lane of
//!   this wave ports; the two one-line helpers are private functions of this file with the same
//!   behaviour.
//! - `WORKFLOW_HOLE_SITE_ID_PATTERN` is the pattern source plus `is_workflow_hole_site_id`
//!   (the regex is ASCII only, so the `u` flag changes nothing).
//! - An `instance.ordinal` that is a negative integer reads as 0 (the TypeScript would store the
//!   negative value, which the schema then rejects).

use serde_json::{Map, Value};
use zc_json::utf16;

use super::workflow_runs::{
    WORKFLOW_RUNS_LIMITS, WorkflowRunHole, WorkflowRunHoleState, WorkflowRunState,
};

/// The site id of a hole: `hole#` plus 8 hex digits, keyed by the hole's **name**, independent
/// of nesting depth (minted by the CLI's analysis/hole-id.ts;
/// apps/zcode-cli/packages/dynamic-workflow/docs/analysis.md "Sites"). The id no longer encodes
/// nesting: which hole a hole sits in is told by its own phase / the `fill` on its station.
pub const WORKFLOW_HOLE_SITE_ID_PATTERN: &str = "^hole#[0-9a-f]{8}$";

/// Tests a site id against [`WORKFLOW_HOLE_SITE_ID_PATTERN`].
pub fn is_workflow_hole_site_id(site_id: &str) -> bool {
    match site_id.strip_prefix("hole#") {
        Some(hex) => {
            hex.len() == 8
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        None => false,
    }
}

/// An empty string counts as absent: the protocol wire only has "key present" and "key
/// absent" (`nonEmptyString` of workflow-runs-entries.ts).
fn non_empty_string(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text),
        _ => None,
    }
}

/// The wire bound of a birth phase name, cut without an ellipsis (`boundedPhaseName` of
/// workflow-runs-entries.ts).
fn bounded_phase_name(name: Option<&str>) -> Option<String> {
    name.map(|name| utf16::slice(name, 0, WORKFLOW_RUNS_LIMITS.max_phase_name_length as i64))
}

/// A finite non-negative number, floored; anything else is absent.
fn read_epoch(value: Option<&Value>) -> Option<i64> {
    let number = value?.as_f64()?;
    if number.is_finite() && number >= 0.0 {
        Some(number.floor() as i64)
    } else {
        None
    }
}

/// An integer-valued JSON number (`Number.isInteger`).
fn integer_of(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    zc_json::number::is_integer(number).then_some(number)
}

/// Carries `run-launched.holes` / `hole-filled.holes`: the indices point into the **accepted**
/// `phaseNames`, so out-of-range, non-integer and duplicate values are all dropped (an
/// out-of-range index would make the side bar draw a dashed light on a station that does not
/// exist). With nothing left the result is `None`: the key is not created.
pub fn read_phase_holes(raw: &Value, count: usize) -> Option<Vec<u64>> {
    let items = raw.as_array()?;
    let mut out: Vec<u64> = Vec::new();
    for value in items {
        let Some(number) = integer_of(value) else {
            continue;
        };
        if number < 0.0 || number >= count as f64 {
            continue;
        }
        let index = number as u64;
        if out.contains(&index) {
            continue;
        }
        out.push(index);
        if out.len() >= WORKFLOW_RUNS_LIMITS.max_phases {
            break;
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

/// The declared phase table of a payload (`run-launched` and `hole-filled` have the same
/// shape): in declaration order, clipped to the same pair of bounds as `phases`. An empty table
/// gives `None`, and the caller then leaves the existing table alone.
pub fn read_phase_names(raw: &Value) -> Option<Vec<String>> {
    let items = raw.as_array()?;
    let mut names: Vec<String> = Vec::new();
    for value in items {
        let Value::String(text) = value else {
            continue;
        };
        let name = utf16::slice(text, 0, WORKFLOW_RUNS_LIMITS.max_phase_name_length as i64);
        if name.is_empty() {
            continue;
        }
        names.push(name);
        if names.len() >= WORKFLOW_RUNS_LIMITS.max_phases {
            break;
        }
    }
    if names.is_empty() { None } else { Some(names) }
}

/// Cuts a prompt to the bound: when too long it keeps 499 characters plus `...` (U+2026), so
/// the total is still 500.
fn bounded_hole_prompt(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let max = WORKFLOW_RUNS_LIMITS.max_hole_prompt_length;
    if utf16::len(raw) <= max {
        Some(raw.to_string())
    } else {
        Some(format!("{}\u{2026}", utf16::slice(raw, 0, max as i64 - 1)))
    }
}

/// `hole-reached`: the run reached an open hole and that branch parks. Upserted by **site
/// id**: one site in a loop parks a second ordinal, and the table keeps only the newest; replaying
/// the same event changes nothing byte for byte (the top-level structural comparison then
/// returns null). `name` is the whole reason this record exists (every surface labels it by
/// name); without it only the water mark moves. Hitting the bound is the same family as nodes /
/// actors: new entries are rejected, existing entries keep updating, truncated is set.
pub fn reduce_hole_reached(
    run: &WorkflowRunState,
    payload: &Map<String, Value>,
) -> WorkflowRunState {
    let Some(Value::Object(instance)) = payload.get("instance") else {
        return run.clone();
    };
    let site_id = non_empty_string(instance.get("siteId"));
    let ordinal = instance
        .get("ordinal")
        .and_then(integer_of)
        .map_or(0, |number| if number < 0.0 { 0 } else { number as u64 });
    let name = bounded_phase_name(non_empty_string(payload.get("name")));
    let (Some(site_id), Some(name)) = (site_id, name) else {
        return run.clone();
    };
    let type_ = non_empty_string(payload.get("type"))
        .map(|text| utf16::slice(text, 0, WORKFLOW_RUNS_LIMITS.max_hole_type_length as i64));
    let prompt = bounded_hole_prompt(non_empty_string(payload.get("prompt")));
    // The arrival time can only be carried by the event (this module has no clock); both key
    // names are accepted: `reachedAt` is the word of the notification payload, `since` the word
    // of the projection.
    let since = read_epoch(payload.get("reachedAt")).or_else(|| read_epoch(payload.get("since")));
    let entry = WorkflowRunHole {
        site_id: site_id.to_string(),
        ordinal,
        name,
        type_,
        prompt,
        state: WorkflowRunHoleState::Waiting,
        since,
        filled_at: None,
        filled_by: None,
    };
    let existing: &[WorkflowRunHole] = run.holes.as_deref().unwrap_or(&[]);
    if let Some(index) = existing.iter().position(|hole| hole.site_id == site_id) {
        // An existing record (including one filled before and reached again: a resume replaying
        // up to a station not filled yet): switch it to waiting, keeping the recorded type when
        // the new one is absent.
        let previous = &existing[index];
        let merged = WorkflowRunHole {
            type_: entry.type_.clone().or_else(|| previous.type_.clone()),
            prompt: entry.prompt.clone().or_else(|| previous.prompt.clone()),
            ..entry
        };
        let mut holes = existing.to_vec();
        holes[index] = merged;
        return WorkflowRunState {
            holes: Some(holes),
            ..run.clone()
        };
    }
    if existing.len() >= WORKFLOW_RUNS_LIMITS.max_holes {
        return WorkflowRunState {
            truncated: Some(true),
            ..run.clone()
        };
    }
    let mut holes = existing.to_vec();
    holes.push(entry);
    WorkflowRunState {
        holes: Some(holes),
        ..run.clone()
    }
}

/// `hole-filled`: the main agent's fill was wired into the run. Three things in one step: the
/// record turns filled, the phase table is replaced by the declared table after the fill (a
/// superset: the hole's body unfolds at the hole's position), and the hole index table is
/// replaced whole. The "running at the same time" table shifts right at the insertion point: a
/// fill only inserts k stations after the hole's station, so every old index > h gets +k; if
/// the table's shape does not fit (not this kind of insertion) it is dropped. Better the side
/// bar draws one double segment fewer than connecting it to the wrong station.
pub fn reduce_hole_filled(
    run: &WorkflowRunState,
    payload: &Map<String, Value>,
) -> WorkflowRunState {
    let Some(site_id) = non_empty_string(payload.get("siteId")) else {
        return run.clone();
    };
    let filled_at = read_epoch(payload.get("filledAt"));
    let filled_by =
        non_empty_string(payload.get("filledBy")).map(|text| utf16::slice(text, 0, 128));
    let mut next = run.clone();

    if let Some(existing) = run.holes.as_deref()
        && let Some(index) = existing.iter().position(|hole| hole.site_id == site_id)
    {
        // The prompt only exists for the waiting body: it is dropped after the fill, and the
        // settled run state does not carry it.
        let reached = &existing[index];
        let filled = WorkflowRunHole {
            prompt: None,
            state: WorkflowRunHoleState::Filled,
            filled_at: filled_at.or(reached.filled_at),
            filled_by: filled_by.or_else(|| reached.filled_by.clone()),
            ..reached.clone()
        };
        let mut holes = existing.to_vec();
        holes[index] = filled;
        next.holes = Some(holes);
    }

    let Some(phase_names) = payload.get("phaseNames").and_then(read_phase_names) else {
        return next;
    };
    let phase_holes = payload
        .get("holes")
        .and_then(|raw| read_phase_holes(raw, phase_names.len()));
    let phase_alongside = shift_phase_alongside(run, &phase_names);
    next.phase_names = Some(phase_names);
    next.phase_alongside = phase_alongside;
    next.phase_holes = phase_holes;
    next
}

/// The old table plus "k stations inserted after the hole's position" gives the "running at
/// the same time" indices on the new table; `None` when the shape does not fit.
fn shift_phase_alongside(run: &WorkflowRunState, names: &[String]) -> Option<Vec<Vec<u64>>> {
    let old = run.phase_names.as_deref()?;
    let alongside = run.phase_alongside.as_deref()?;
    if names.len() < old.len() {
        return None;
    }
    let inserted = names.len() - old.len();
    // Find the insertion point h: the prefix old[0..=h] and the suffix old[h+1..] both match
    // word for word.
    let mut h: Option<usize> = None;
    for (i, name) in old.iter().enumerate() {
        if names.get(i) != Some(name) {
            break;
        }
        h = Some(i);
    }
    let h = h?;
    for (i, name) in old.iter().enumerate().skip(h + 1) {
        if names.get(i + inserted) != Some(name) {
            return None;
        }
    }
    let shift = |index: u64| -> u64 {
        if index <= h as u64 {
            index
        } else {
            index + inserted as u64
        }
    };
    let mut out: Vec<Vec<u64>> = Vec::with_capacity(names.len());
    for i in 0..names.len() {
        let entry: &[u64] = if i > h && i <= h + inserted {
            &[]
        } else {
            let source = if i <= h { i } else { i - inserted };
            alongside.get(source).map_or(&[], Vec::as_slice)
        };
        out.push(entry.iter().copied().map(shift).collect());
    }
    if out.iter().any(|entry| !entry.is_empty()) {
        Some(out)
    } else {
        None
    }
}

/// Strips waiting records (a new life / the terminal state): the truth is the parked deferred
/// inside the process, the same reason as pendingQuestions: a stopped run has nobody waiting
/// for a fill, and a resume re-running up to that station sends another `hole-reached`. Filled
/// records are kept across lives: that is code wired into the run, not an afterimage. With
/// nothing left the whole key is removed.
pub fn without_waiting_holes(run: &WorkflowRunState) -> WorkflowRunState {
    let Some(holes) = run.holes.as_deref() else {
        return run.clone();
    };
    let kept: Vec<WorkflowRunHole> = holes
        .iter()
        .filter(|hole| hole.state == WorkflowRunHoleState::Filled)
        .cloned()
        .collect();
    if kept.len() == holes.len() {
        return run.clone();
    }
    WorkflowRunState {
        holes: if kept.is_empty() { None } else { Some(kept) },
        ..run.clone()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::zcode_protocol_v4::workflow_runs::{WorkflowRunStatus, WorkflowRunUsage};

    fn base_run() -> WorkflowRunState {
        serde_json::from_value(json!({
            "runId": "r1",
            "status": "running",
            "usage": {"spentTokens": 0, "nodesUsed": 0},
            "actors": [],
            "nodes": [],
            "lastEventSequence": 0
        }))
        .expect("the base run deserializes")
    }

    fn payload(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }

    #[test]
    fn the_site_id_pattern() {
        assert!(is_workflow_hole_site_id("hole#0123abcd"));
        assert!(!is_workflow_hole_site_id("hole#0123ABCD"));
        assert!(!is_workflow_hole_site_id("hole#0123abc"));
        assert!(!is_workflow_hole_site_id("agent#0123abcd"));
    }

    #[test]
    fn phase_holes_drop_bad_indices() {
        assert_eq!(
            read_phase_holes(&json!([2, 0, 0, 5, -1, 1.5, "1", 1]), 3),
            Some(vec![2, 0, 1])
        );
        assert_eq!(read_phase_holes(&json!([7]), 3), None);
        assert_eq!(read_phase_holes(&json!("x"), 3), None);
    }

    #[test]
    fn phase_names_clip_and_skip() {
        let long = "n".repeat(200);
        let names = read_phase_names(&json!(["A", "", 3, long])).unwrap_or_default();
        assert_eq!(names.len(), 2);
        assert_eq!(names[1].len(), 128);
        assert_eq!(read_phase_names(&json!([""])), None);
    }

    #[test]
    fn reaching_upserts_by_site_and_keeps_the_type() {
        let run = base_run();
        let reached = reduce_hole_reached(
            &run,
            &payload(json!({
                "instance": {"siteId": "hole#00000001", "ordinal": 0},
                "name": "Plan", "type": "Plan", "prompt": "write it", "reachedAt": 12.7
            })),
        );
        let holes = reached.holes.clone().unwrap_or_default();
        assert_eq!(holes.len(), 1);
        assert_eq!(holes[0].since, Some(12));
        let again = reduce_hole_reached(
            &reached,
            &payload(
                json!({"instance": {"siteId": "hole#00000001", "ordinal": 1}, "name": "Plan"}),
            ),
        );
        let holes = again.holes.unwrap_or_default();
        assert_eq!(holes.len(), 1);
        assert_eq!(holes[0].ordinal, 1);
        assert_eq!(holes[0].type_.as_deref(), Some("Plan"));
        assert_eq!(holes[0].prompt.as_deref(), Some("write it"));
        assert_eq!(holes[0].since, None);
        let unnamed = reduce_hole_reached(
            &run,
            &payload(json!({"instance": {"siteId": "hole#00000001"}})),
        );
        assert_eq!(unnamed, run);
    }

    #[test]
    fn long_prompts_end_with_an_ellipsis() {
        let prompt = "p".repeat(600);
        let reached = reduce_hole_reached(
            &base_run(),
            &payload(
                json!({"instance": {"siteId": "hole#00000001"}, "name": "H", "prompt": prompt}),
            ),
        );
        let stored = reached.holes.unwrap_or_default()[0]
            .prompt
            .clone()
            .unwrap_or_default();
        assert_eq!(utf16::len(&stored), 500);
        assert!(stored.ends_with('\u{2026}'));
    }

    #[test]
    fn the_hole_table_is_bounded() {
        let mut run = base_run();
        for i in 0..WORKFLOW_RUNS_LIMITS.max_holes {
            run = reduce_hole_reached(
                &run,
                &payload(json!({"instance": {"siteId": format!("hole#{i:08x}")}, "name": "H"})),
            );
        }
        assert_eq!(run.truncated, None);
        let over = reduce_hole_reached(
            &run,
            &payload(json!({"instance": {"siteId": "hole#ffffffff"}, "name": "H"})),
        );
        assert_eq!(over.truncated, Some(true));
        assert_eq!(
            over.holes.map(|h| h.len()),
            Some(WORKFLOW_RUNS_LIMITS.max_holes)
        );
    }

    #[test]
    fn filling_flips_the_record_and_shifts_the_tables() {
        let mut run = base_run();
        run.phase_names = Some(vec!["A".into(), "H".into(), "C".into()]);
        run.phase_alongside = Some(vec![vec![], vec![], vec![1]]);
        run.phase_holes = Some(vec![1]);
        let run = reduce_hole_reached(
            &run,
            &payload(json!({"instance": {"siteId": "hole#00000001"}, "name": "H", "prompt": "x"})),
        );
        let filled = reduce_hole_filled(
            &run,
            &payload(json!({
                "siteId": "hole#00000001", "filledAt": 9, "filledBy": "main",
                "phaseNames": ["A", "H", "H1", "H2", "C"], "holes": []
            })),
        );
        let hole = &filled.holes.clone().unwrap_or_default()[0];
        assert_eq!(hole.state, WorkflowRunHoleState::Filled);
        assert_eq!(hole.prompt, None);
        assert_eq!(hole.filled_at, Some(9));
        assert_eq!(hole.filled_by.as_deref(), Some("main"));
        assert_eq!(filled.phase_names.as_ref().map(Vec::len), Some(5));
        assert_eq!(
            filled.phase_alongside,
            Some(vec![vec![], vec![], vec![], vec![], vec![1]])
        );
        assert_eq!(filled.phase_holes, None);
    }

    #[test]
    fn a_mismatched_shape_drops_the_alongside_table() {
        let mut run = base_run();
        run.phase_names = Some(vec!["A".into(), "B".into()]);
        run.phase_alongside = Some(vec![vec![], vec![0]]);
        let filled = reduce_hole_filled(
            &run,
            &payload(json!({"siteId": "hole#00000001", "phaseNames": ["X", "A", "B"]})),
        );
        assert_eq!(filled.phase_alongside, None);
        assert_eq!(filled.phase_names.as_ref().map(Vec::len), Some(3));
    }

    #[test]
    fn waiting_holes_are_stripped() {
        let run = reduce_hole_reached(
            &base_run(),
            &payload(json!({"instance": {"siteId": "hole#00000001"}, "name": "H"})),
        );
        let stripped = without_waiting_holes(&run);
        assert_eq!(stripped.holes, None);
        assert_eq!(stripped.status, WorkflowRunStatus::Running);
        assert_eq!(stripped.usage, WorkflowRunUsage::default());
        let untouched = base_run();
        assert_eq!(without_waiting_holes(&untouched), untouched);
    }
}
