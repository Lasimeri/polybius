//! Port of `packages/services/src/cua-permission-broker/cuaAgentAdmissionGate.ts` (96 lines).
//!
//! Deprecated in the original: the default assembly no longer puts this barrier in front of an
//! agent's start. It is kept for older callers. A recovery of the helper affects later admissions
//! alone; it neither blocks nor recycles an agent that runs. The gate holds no state of a
//! workspace or a session.
//!
//! The original's `signal` of the context is the cancel token of
//! [`CuaAgentAdmissionGate::wait_for_spawn_admission`]. A token always has a reason, so the
//! original's text for a signal without one (lines 40 and 49) has no counterpart. Whatever comes
//! first settles a waiter: a cancel after the commit changes nothing, a failure after the cancel
//! neither.
//!
//! No Debug: [`CuaAgentSpawnAdmissionContext`], because the identity of a remote workspace holds an
//! address, and the gate.
//!
//! Proven by the 11 `gate` rows of lanes/t26/group_i_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured).

use std::sync::{Mutex, MutexGuard};

use zc_rt::CancelToken;
use zc_rt::latch::{Resolver, deferred};
use zc_shared::errors::SharedError;

/// Who asks for the start of an agent. The gate reads none of it, as in the original.
#[derive(Clone, PartialEq, Eq)]
pub struct CuaAgentSpawnAdmissionContext {
    /// The key of the workspace.
    pub workspace_key: String,
    /// Its path.
    pub workspace_path: Option<String>,
    /// Its identity.
    pub workspace_identity: Option<String>,
}

type Admission = Result<(), SharedError>;

#[derive(Default)]
struct GateState {
    last_epoch: u64,
    active_epoch: Option<u64>,
    last_waiter: u64,
    waiters: Vec<(u64, Resolver<Admission>)>,
}

/// Holds back the start of agents while a helper recovers.
#[derive(Default)]
pub struct CuaAgentAdmissionGate {
    state: Mutex<GateState>,
}

impl CuaAgentAdmissionGate {
    /// An open gate.
    pub fn new() -> CuaAgentAdmissionGate {
        CuaAgentAdmissionGate::default()
    }

    fn state(&self) -> MutexGuard<'_, GateState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Closes the gate and answers the epoch of the recovery; a recovery that runs keeps its epoch.
    pub fn begin_recovery(&self) -> u64 {
        let mut state = self.state();
        if let Some(epoch) = state.active_epoch {
            return epoch;
        }
        state.last_epoch += 1;
        state.active_epoch = Some(state.last_epoch);
        state.last_epoch
    }

    /// Whether a recovery runs.
    pub fn is_recovering(&self) -> bool {
        self.state().active_epoch.is_some()
    }

    /// Returns when the gate is open, with the recovery's error when it failed, or with
    /// `Cancelled` when the token fires first.
    pub fn wait_for_spawn_admission(
        &self,
        _context: &CuaAgentSpawnAdmissionContext,
        cancel: &CancelToken,
    ) -> Result<(), SharedError> {
        cancel.check()?;
        let (resolver, admission) = deferred::<Admission>();
        // The cancel settles the waiter itself, so that whatever comes after it changes nothing;
        // it is heard before the waiter stands in the list.
        let cancelled = resolver.clone();
        let _guard = cancel.on_cancel(move |reason| {
            cancelled.resolve(Err(SharedError::Cancelled(reason.clone())));
        });
        let waiter = {
            let mut state = self.state();
            if state.active_epoch.is_none() {
                return Ok(());
            }
            state.last_waiter += 1;
            let waiter = state.last_waiter;
            state.waiters.push((waiter, resolver));
            waiter
        };
        let end = admission.wait(&CancelToken::new());
        self.state().waiters.retain(|(id, _)| *id != waiter);
        end?
    }

    /// Opens the gate and admits all who wait. False when `epoch` is not the one that runs.
    pub fn commit_recovery(&self, epoch: u64) -> bool {
        self.end_recovery(epoch, &Ok(()))
    }

    /// Opens the gate and gives `error` to all who wait. False when `epoch` is not the one that
    /// runs.
    pub fn fail_recovery(&self, epoch: u64, error: SharedError) -> bool {
        self.end_recovery(epoch, &Err(error))
    }

    fn end_recovery(&self, epoch: u64, end: &Admission) -> bool {
        let waiters = {
            let mut state = self.state();
            if state.active_epoch != Some(epoch) {
                return false;
            }
            state.active_epoch = None;
            std::mem::take(&mut state.waiters)
        };
        for (_, waiter) in waiters {
            waiter.resolve(end.clone());
        }
        true
    }

    #[cfg(test)]
    fn waiting(&self) -> usize {
        self.state().waiters.len()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use zc_rt::CancelReason;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_i_probe.out");
    const LIMIT: Duration = Duration::from_secs(10);

    fn until(done: impl Fn() -> bool, what: &str) {
        let end = Instant::now() + LIMIT;
        while !done() {
            assert!(Instant::now() < end, "{what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn sorted(lines: &[Value]) -> Vec<String> {
        let mut lines: Vec<String> = lines.iter().map(Value::to_string).collect();
        lines.sort();
        lines
    }

    #[test]
    fn agents_are_admitted_as_in_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "gate" {
                continue;
            }
            count += 1;
            let gate = Arc::new(CuaAgentAdmissionGate::new());
            let log = Arc::new(Mutex::new(Vec::new()));
            let mut signals: HashMap<String, CancelToken> = HashMap::new();
            let mut threads = Vec::new();
            let steps = row["steps"].as_array().expect("steps");
            for (at, step) in steps.iter().enumerate() {
                let case = format!("row {count}, step {at}");
                let expected = row["lines"][at].as_array().expect("lines");
                let epoch = step["epoch"].as_u64().unwrap_or_default();
                let answer = match step["op"].as_str().expect("an op") {
                    "begin" => json!(gate.begin_recovery()),
                    "recovering" => json!(gate.is_recovering()),
                    "commit" => json!(gate.commit_recovery(epoch)),
                    "fail" => {
                        let text = step["error"].as_str().expect("a text");
                        json!(gate.fail_recovery(epoch, SharedError::message(text)))
                    }
                    "abort" => {
                        let name = step["signal"].as_str().expect("a name").to_owned();
                        let signal = signals.entry(name).or_default();
                        signal.cancel(CancelReason::Shutdown);
                        Value::Null
                    }
                    _ => {
                        let signal = match step["signal"].as_str() {
                            Some(name) => signals.entry(name.to_owned()).or_default().clone(),
                            None => CancelToken::new(),
                        };
                        let (waiting, settled) = (gate.waiting(), log.lock().expect("ok").len());
                        let (own, lines) = (Arc::clone(&gate), Arc::clone(&log));
                        let id = step["id"].clone();
                        threads.push(thread::spawn(move || {
                            let context = CuaAgentSpawnAdmissionContext {
                                workspace_key: "key".to_owned(),
                                workspace_path: None,
                                workspace_identity: None,
                            };
                            let end = match own.wait_for_spawn_admission(&context, &signal) {
                                Ok(()) => "admitted".to_owned(),
                                Err(SharedError::Cancelled(CancelReason::Shutdown)) => {
                                    "cancelled".to_owned()
                                }
                                Err(error) => error.to_string(),
                            };
                            lines.lock().expect("ok").push(json!([id, end]));
                        }));
                        until(
                            || gate.waiting() > waiting || log.lock().expect("ok").len() > settled,
                            &format!("{case}: nobody waits"),
                        );
                        Value::Null
                    }
                };
                let mut lines = Vec::new();
                if !answer.is_null() {
                    lines.push(json!(["answer", answer]));
                }
                let ends = expected.len().saturating_sub(lines.len());
                until(
                    || log.lock().expect("ok").len() >= ends,
                    &format!("{case}: a waiter is not settled"),
                );
                lines.append(&mut log.lock().expect("ok"));
                assert_eq!(sorted(&lines), sorted(expected), "{case}");
            }
            gate.commit_recovery(gate.begin_recovery());
            for thread in threads {
                until(|| thread.is_finished(), "a waiter hangs");
                thread.join().expect("a waiter ends well");
            }
            assert_eq!(gate.waiting(), 0, "row {count}");
        }
        assert_eq!(count, 11);
    }
}
