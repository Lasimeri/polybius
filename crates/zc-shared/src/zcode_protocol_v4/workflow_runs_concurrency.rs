//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-concurrency.ts`: the adaptive
//! concurrency part of the `workflowRuns` reduction.
//!
//! Split out of workflow-runs-reducer.ts (the max-lines gate): the main reduction keeps only the
//! dispatch of the switch, and the rules of `concurrency-changed` live here. The same discipline
//! as the main reduction: pure functions, no clock: the event's `cooldownMs` is relative, and the
//! UI computes the deadline from the moment it received the state.
//!
//! Difference from the TypeScript: the run is taken and returned by value, the payload is a
//! `serde_json::Map`.

use serde_json::{Map, Value};
use zc_json::utf16;

use super::workflow_runs::{WORKFLOW_RUNS_LIMITS, WorkflowRunConcurrency, WorkflowRunState};

/// The `reason` value of the event: the bucket idled back to the default concurrency; it is not
/// a cooldown, and receiving it clears the old cooldown.
const CONCURRENCY_IDLE_RESET_REASON: &str = "idle_reset";

/// `concurrency-changed` to `run.concurrency`.
///
/// `ceiling` is the default concurrency D (docs/dynamic-workflow/concurrency.md "Protocol
/// state"): when `run-started` recorded it in `run.concurrencyCeiling`, that one is always taken.
/// The shared bucket's automatic growth can reach 2D and a raised run can go higher still, so "the
/// largest previous / next seen" has long stopped being D: it is only the fallback for an **old
/// CLI** (which does not send `concurrencyCeiling`); then the bucket starts at the ceiling and
/// only falls, so the maximum is exactly the ceiling. `cooldownMs` is only present on rate limits
/// with Retry-After; `idle_reset` clears it. When `next` is unreadable (absent / not a positive
/// integer) nothing changes: without a cap there is nothing to show.
///
/// `limit` is copied over: it is this run's own bound (brought by `run-started`), unrelated to the
/// rise and fall of the shared bucket: the governor lowering or releasing a provider key does not
/// change the bound the user set for this run.
pub fn reduce_concurrency_changed(
    mut run: WorkflowRunState,
    payload: &Map<String, Value>,
) -> WorkflowRunState {
    let Some(next) = positive_integer(payload.get("next")) else {
        return run;
    };
    let previous = positive_integer(payload.get("previous")).unwrap_or(next);
    let ceiling = run.concurrency_ceiling.unwrap_or_else(|| {
        run.concurrency
            .as_ref()
            .map_or(0, |concurrency| concurrency.ceiling)
            .max(previous)
            .max(next)
    });
    let key = non_empty_string(payload.get("key"))
        .filter(|key| utf16::len(key) <= WORKFLOW_RUNS_LIMITS.max_concurrency_key_length);
    let limit = run.concurrency.as_ref().and_then(|concurrency| concurrency.limit);
    let cooldown_ms =
        if payload.get("reason").and_then(Value::as_str) == Some(CONCURRENCY_IDLE_RESET_REASON) {
            None
        } else {
            non_negative_integer(payload.get("cooldownMs"))
        };
    run.concurrency = Some(WorkflowRunConcurrency {
        key,
        cap: next,
        ceiling,
        limit,
        cooldown_ms,
    });
    run
}

fn read_ceiling(payload: &Map<String, Value>) -> Option<u64> {
    positive_integer(payload.get("concurrencyCeiling"))
        .filter(|ceiling| *ceiling <= WORKFLOW_RUNS_LIMITS.max_concurrency_ceiling as u64)
}

fn read_max_concurrency(payload: &Map<String, Value>) -> Option<u64> {
    match payload.get("caps") {
        Some(Value::Object(caps)) => positive_integer(caps.get("maxConcurrency")),
        _ => None,
    }
}

/// `run-started` to `run.concurrency.limit`: this run's **own** bound
/// (docs/dynamic-workflow/concurrency.md "Two bounds on a run"). The payload carries the engine's
/// `caps.maxConcurrency` and the `concurrencyCeiling` the CLI computed when it minted the payload:
/// the default concurrency D (the wire key name predates the "default concurrency" concept and is
/// kept for old ends). D is a process fact, not an engine fact, so the CLI adds it to the payload,
/// the same precedent as `resumedFrom`.
///
/// Recorded only when `maxConcurrency != D`, **above or below** alike: D is a starting point, not
/// an upper bound, and a user can make a run more parallel than the default. A run on the default
/// is byte-identical to before, not a key more. An old CLI does not send `concurrencyCeiling`;
/// without D there is no telling whether this run has its own bound, and nothing changes.
///
/// The shared-bucket side (`cap` / `key` / `cooldownMs`) is left as is: a resume sends another
/// `run-started` for the same runId, and by then the process has quite possibly learned a cap
/// pressed down by rate limiting; overwriting it with D would lift the reading back to a false
/// value.
pub fn reduce_run_started_concurrency(
    run: WorkflowRunState,
    payload: &Map<String, Value>,
) -> WorkflowRunState {
    let limit = read_max_concurrency(payload);
    let ceiling = read_ceiling(payload);
    // D itself is recorded separately (`run.concurrencyCeiling`): the "configure" popover writes
    // "default N" and judges "equal to the default = no own bound" from it, and a run on the
    // default has no `concurrency` to hang it on. When unreadable the known value stays, the same
    // degradation rule as subagentModel.
    let mut with_ceiling = run;
    if let Some(ceiling) = ceiling {
        with_ceiling.concurrency_ceiling = Some(ceiling);
    }
    let (Some(limit), Some(ceiling)) = (limit, ceiling) else {
        return with_ceiling;
    };
    if limit == ceiling {
        return with_ceiling;
    }
    // Without a shared-bucket reading the cap starts at D: that is where the bucket starts.
    let mut concurrency = with_ceiling
        .concurrency
        .take()
        .unwrap_or(WorkflowRunConcurrency {
            key: None,
            cap: ceiling,
            ceiling,
            limit: None,
            cooldown_ms: None,
        });
    concurrency.ceiling = ceiling;
    concurrency.limit = Some(limit);
    with_ceiling.concurrency = Some(concurrency);
    with_ceiling
}

/// `run-caps-changed` to `run.concurrency.limit`: this run's own bound was changed **while it is
/// in flight** (docs/dynamic-workflow/concurrency.md). A revision that only changes
/// `max_concurrency` takes effect in place (this run is not stopped and no other one started);
/// the engine sends this event after changing the caps, with a payload of the same shape as
/// `run-started` (the engine's `caps.maxConcurrency` plus the CLI's `concurrencyCeiling`, the
/// default concurrency D). So this reads the same two fields as `reduce_run_started_concurrency`
/// and keeps the same "record only when != D": one number arriving by two paths must not give two
/// readings.
///
/// D is taken as "payload, then this run's known value". It is a process fact, constant for the
/// whole run, and `run-started` already recorded it in `run.concurrencyCeiling`, so this event has
/// one more fallback than `run-started`; only when neither exists is there no telling whether the
/// number is the default, and nothing changes. The same when `caps` cannot be read.
///
/// Going back to D must **remove** `limit` rather than write D: a run on the default has no own
/// bound by protocol. If after that the shared-bucket side has nothing to say either (cap not
/// below D, no cooldown; a cap grown above D says nothing for a default run either, the reading is
/// `min(cap, D)`), the whole `concurrency` key goes away, byte-identical to a run whose bound was
/// never adjusted. Without a `limit` in the first place nothing changes (the pivot of
/// idempotence).
pub fn reduce_run_caps_changed(
    run: WorkflowRunState,
    payload: &Map<String, Value>,
) -> WorkflowRunState {
    let max_concurrency = read_max_concurrency(payload);
    let payload_ceiling = read_ceiling(payload);
    let mut with_ceiling = run;
    if let Some(ceiling) = payload_ceiling {
        with_ceiling.concurrency_ceiling = Some(ceiling);
    }
    let ceiling = payload_ceiling.or(with_ceiling.concurrency_ceiling);
    let (Some(max_concurrency), Some(ceiling)) = (max_concurrency, ceiling) else {
        return with_ceiling;
    };
    if max_concurrency != ceiling {
        // Without a shared-bucket reading the cap starts at D, the same basis as
        // reduce_run_started_concurrency.
        let mut concurrency =
            with_ceiling
                .concurrency
                .take()
                .unwrap_or(WorkflowRunConcurrency {
                    key: None,
                    cap: ceiling,
                    ceiling,
                    limit: None,
                    cooldown_ms: None,
                });
        concurrency.ceiling = ceiling;
        concurrency.limit = Some(max_concurrency);
        with_ceiling.concurrency = Some(concurrency);
        return with_ceiling;
    }
    let Some(existing) = with_ceiling.concurrency.take() else {
        return with_ceiling;
    };
    if existing.limit.is_none() {
        with_ceiling.concurrency = Some(existing);
        return with_ceiling;
    }
    let shared = WorkflowRunConcurrency {
        limit: None,
        ceiling,
        ..existing
    };
    if shared.cooldown_ms.is_none() && shared.cap >= shared.ceiling {
        without_concurrency(with_ceiling)
    } else {
        with_ceiling.concurrency = Some(shared);
        with_ceiling
    }
}

/// Removes the whole `concurrency` key (not an empty object): on the protocol, "runs on the
/// default, nothing to say" is exactly this key being absent.
fn without_concurrency(mut run: WorkflowRunState) -> WorkflowRunState {
    run.concurrency = None;
    run
}

/// Removes `concurrency.cooldownMs` (a terminal run dispatches nothing any more, the cooldown has
/// no object). With nothing to remove the run is returned as is, the pivot of idempotent replay,
/// for the same reason as withoutPendingQuestions of the main reduction. cap / ceiling stay: they
/// are the historical fact of the concurrency this run ran under.
pub fn without_cooldown(mut run: WorkflowRunState) -> WorkflowRunState {
    if let Some(concurrency) = run.concurrency.as_mut() {
        concurrency.cooldown_ms = None;
    }
    run
}

/// `Number.isInteger(value) && value > 0`.
fn positive_integer(value: Option<&Value>) -> Option<u64> {
    non_negative_integer(value).filter(|number| *number > 0)
}

/// `Number.isInteger(value) && value >= 0`.
fn non_negative_integer(value: Option<&Value>) -> Option<u64> {
    let number = value?.as_f64()?;
    (number.is_finite() && number.fract() == 0.0 && number >= 0.0).then_some(number as u64)
}

fn non_empty_string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn run(extra: Value) -> WorkflowRunState {
        let mut value = json!({
            "runId": "r", "status": "running", "usage": {"spentTokens": 0, "nodesUsed": 0},
            "actors": [], "nodes": [], "lastEventSequence": 1
        });
        if let (Some(target), Value::Object(extra)) = (value.as_object_mut(), extra) {
            target.extend(extra);
        }
        serde_json::from_value(value).expect("run")
    }

    fn payload(value: Value) -> Map<String, Value> {
        value.as_object().expect("object").clone()
    }

    #[test]
    fn concurrency_changed_and_started() {
        let changed = reduce_concurrency_changed(
            run(json!({})),
            &payload(json!({"next": 2, "previous": 4, "key": "k", "cooldownMs": 500})),
        );
        let concurrency = changed.concurrency.clone().expect("present");
        assert_eq!((concurrency.cap, concurrency.ceiling), (2, 4));
        assert_eq!(concurrency.cooldown_ms, Some(500));
        let reset = reduce_concurrency_changed(
            changed,
            &payload(json!({"next": 4, "reason": "idle_reset", "cooldownMs": 9})),
        );
        assert_eq!(reset.concurrency.as_ref().and_then(|c| c.cooldown_ms), None);
        let unchanged = reduce_concurrency_changed(run(json!({})), &payload(json!({"next": 0})));
        assert_eq!(unchanged.concurrency, None);

        let started = reduce_run_started_concurrency(
            run(json!({})),
            &payload(json!({"caps": {"maxConcurrency": 8}, "concurrencyCeiling": 4})),
        );
        assert_eq!(started.concurrency_ceiling, Some(4));
        let concurrency = started.concurrency.clone().expect("own bound");
        assert_eq!((concurrency.cap, concurrency.limit), (4, Some(8)));
        let default_run = reduce_run_started_concurrency(
            run(json!({})),
            &payload(json!({"caps": {"maxConcurrency": 4}, "concurrencyCeiling": 4})),
        );
        assert_eq!(default_run.concurrency, None);

        let lifted = reduce_run_caps_changed(
            started,
            &payload(json!({"caps": {"maxConcurrency": 4}})),
        );
        assert_eq!(lifted.concurrency, None);
        let cooled = without_cooldown(run(json!({"concurrency": {"cap": 1, "ceiling": 4,
            "cooldownMs": 7}})));
        assert_eq!(cooled.concurrency.and_then(|c| c.cooldown_ms), None);
    }
}
