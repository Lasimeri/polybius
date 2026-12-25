//! Port of `packages/services/src/zcode-agent/zcodeStorageStartupGate.ts` (116 lines).
//!
//! One protocol client stands for one generation of the agent's process, and the state of its
//! database start comes only from the valid control frames of that connection. The gate keeps the
//! state, lets the requests wait for `ready`, and opens no database itself.
//!
//! What the rows show and a caller has to know:
//! - Any frame that is taken ends the limit for the first status for good. Behind it only another
//!   frame or [`ZCodeStorageStartupGate::dispose`] ends a wait.
//! - The event of the limit and of `dispose` goes out BEFORE the error is set. A listener that
//!   disposes the gate inside the limit's event ends the open waits with `transport_closed`, while
//!   every later wait gets `startup_status_timeout`.
//! - A gate that is disposed while nothing has failed still takes frames, without an event, and a
//!   later wait at an open one has no end but its token or a second `dispose`.
//!
//! THE RULE OF crates/zc-rpc/src/foundation.rs: the gate offers one event and listens to none. It
//! fires with no lock held, so a listener may call every method of the gate but `wait`, which
//! would block the thread that has to bring the next state. The timer holds a `Weak` of the
//! gate's state.
//!
//! Differences:
//! - The clock is handed in. [`ZCodeStorageStartupGate::wait`] blocks and takes a cancel token,
//!   whose firing is an answer of its own. When the start is settled before a cancelled wait wakes
//!   up, the start's outcome is the answer.
//! - A wait can return on its thread before the listeners of the same frame have been called; the
//!   original's waits go on after them. Frames are taken from one thread, the connection's reader:
//!   two threads that call `accept` at once could swap their events (read, not probed).
//! - Read, not probed: node makes a limit of 0, or of more than 2147483647 ms, one of 1 ms; here a
//!   limit is taken as it is given. The original's one caller gives none.
//! - A whole number that is written as `1.0` is refused, because [`ZCodeStorageStartupState`] holds
//!   integers; `JSON.stringify`, which writes the frames, never writes one so (read, not probed).
//!
//! No Debug: the gate and its state. A state names its database by an opaque id, never by a path.
//!
//! Proven by the 51 `script` rows of lanes/t26/storage_startup_gate_probe.out, the cases of the
//! original's own test among them (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use std::fmt;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::Value;
use zc_libs::ids::uuid_v4;
use zc_rpc::foundation::{Emitter, Event, IDisposable};
use zc_rt::clock::Scheduled;
use zc_rt::{CancelReason, CancelToken, Clock};
use zc_schema::typed::parse_as;
use zc_shared::database_startup::DatabaseStartupErrorCode;
use zc_shared::zcode_protocol::{
    One, ZCodeStorageDatabaseKind, ZCodeStorageStartupPhase, ZCodeStorageStartupState,
    zcode_storage_startup_state_schema,
};

const FIRST_STATUS_TIMEOUT: Duration = Duration::from_secs(30);

/// Why a wait for the database ended without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZCodeStorageStartupError {
    /// The start failed.
    Failed(DatabaseStartupErrorCode),
    /// The caller gave up; the start goes on.
    Cancelled(CancelReason),
}

impl fmt::Display for ZCodeStorageStartupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ZCodeStorageStartupError::Failed(code) => {
                write!(f, "SQLite startup failed: {}", code.as_str())
            }
            ZCodeStorageStartupError::Cancelled(_) => {
                f.write_str("the wait for the database was cancelled")
            }
        }
    }
}

impl std::error::Error for ZCodeStorageStartupError {}

/// What the waits of a gate hang on. Once it is settled it stays as it is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    NotNeeded,
    Open,
    Ready,
    Failed(DatabaseStartupErrorCode),
}

struct State {
    current: Option<ZCodeStorageStartupState>,
    terminal_error: Option<DatabaseStartupErrorCode>,
    pending: Pending,
    /// Whether the limit for the first status still counts.
    first_status_due: bool,
    timer: Option<Scheduled>,
    #[cfg(test)]
    asleep: usize,
}

impl State {
    fn is_at(&self, phase: ZCodeStorageStartupPhase) -> bool {
        self.current
            .as_ref()
            .is_some_and(|current| current.phase == phase)
    }

    fn settle(&mut self, outcome: Pending) {
        if self.pending == Pending::Open {
            self.pending = outcome;
        }
    }

    /// Ends the limit for the first status. The timer is dropped by the caller, without the lock.
    fn stop_timer(&mut self) -> Option<Scheduled> {
        self.first_status_due = false;
        self.timer.take()
    }

    /// How a wait that has begun ends, if it does.
    fn outcome(&self, cancel: &CancelToken) -> Option<Result<(), ZCodeStorageStartupError>> {
        match self.pending {
            Pending::NotNeeded | Pending::Ready => Some(Ok(())),
            Pending::Failed(code) => Some(Err(ZCodeStorageStartupError::Failed(code))),
            Pending::Open => cancel
                .reason()
                .map(|reason| Err(ZCodeStorageStartupError::Cancelled(reason))),
        }
    }
}

struct Shared {
    state: Mutex<State>,
    settled: Condvar,
    changed: Emitter<ZCodeStorageStartupState>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Ends the start with a failure that no frame has brought. A failure before the first frame
    /// makes a snapshot too, and a database that is not known yet must not pass for a path that
    /// was resolved. The event goes out before the error is set, as in the original.
    fn fail(&self, mut state: MutexGuard<'_, State>, code: DatabaseStartupErrorCode) {
        let mut event = None;
        if !state.is_at(ZCodeStorageStartupPhase::Failed) {
            let failed = match state.current.take() {
                Some(current) => ZCodeStorageStartupState {
                    phase: ZCodeStorageStartupPhase::Failed,
                    error_code: Some(code),
                    sequence: current.sequence + 1,
                    ..current
                },
                None => ZCodeStorageStartupState {
                    schema_version: One,
                    attempt_id: uuid_v4(),
                    sequence: 1,
                    database_id: format!("unresolved:{}", uuid_v4()),
                    database_kind: ZCodeStorageDatabaseKind::Session,
                    phase: ZCodeStorageStartupPhase::Failed,
                    migration: None,
                    elapsed_ms: 0.0,
                    completed: None,
                    total: None,
                    error_code: Some(code),
                    sqlite_code: None,
                    system_code: None,
                    migration_id: None,
                },
            };
            state.current = Some(failed.clone());
            event = Some(failed);
        }
        drop(state);
        if let Some(event) = event {
            self.changed.fire(&event);
        }
        let mut state = self.lock();
        state.terminal_error = Some(code);
        state.settle(Pending::Failed(code));
        drop(state);
        self.settled.notify_all();
    }
}

/// The state of one database start, and the door that the requests of its connection wait at.
pub struct ZCodeStorageStartupGate {
    shared: Arc<Shared>,
}

impl ZCodeStorageStartupGate {
    /// A gate that is closed from the beginning when `required` is true: then the first frame has
    /// to come within `first_status_timeout`, 30 s where none is given.
    pub fn new(
        required: bool,
        first_status_timeout: Option<Duration>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                current: None,
                terminal_error: None,
                pending: if required {
                    Pending::Open
                } else {
                    Pending::NotNeeded
                },
                first_status_due: required,
                timer: None,
                #[cfg(test)]
                asleep: 0,
            }),
            settled: Condvar::new(),
            changed: Emitter::new(),
        });
        if required {
            let gate = Arc::downgrade(&shared);
            let timer = clock.schedule(
                first_status_timeout.unwrap_or(FIRST_STATUS_TIMEOUT),
                Box::new(move || {
                    let Some(gate) = gate.upgrade() else {
                        return;
                    };
                    let mut state = gate.lock();
                    if std::mem::take(&mut state.first_status_due) {
                        gate.fail(state, DatabaseStartupErrorCode::StartupStatusTimeout);
                    }
                }),
            );
            shared.lock().timer = Some(timer);
        }
        ZCodeStorageStartupGate { shared }
    }

    /// Fires with each new state, with no lock held.
    pub fn on_did_change(&self) -> Event<ZCodeStorageStartupState> {
        self.shared.changed.event()
    }

    /// Whether requests have to wait, or can no longer be served at all.
    pub fn is_waiting(&self) -> bool {
        let state = self.shared.lock();
        state.terminal_error.is_some()
            || (state.pending != Pending::NotNeeded
                && !state.is_at(ZCodeStorageStartupPhase::Ready))
    }

    /// The last state, if there is one.
    pub fn snapshot(&self) -> Option<ZCodeStorageStartupState> {
        self.shared.lock().current.clone()
    }

    /// Takes a control frame. The answer is false for one that the schema refuses, one of another
    /// attempt or another database, one that is not newer, and any behind the end of the start.
    pub fn accept(&self, value: &Value) -> bool {
        let Ok(next) =
            parse_as::<ZCodeStorageStartupState>(&zcode_storage_startup_state_schema(), value)
        else {
            return false;
        };
        let mut state = self.shared.lock();
        if state.terminal_error.is_some() {
            return false;
        }
        if let Some(current) = &state.current
            && (next.attempt_id != current.attempt_id
                || next.database_id != current.database_id
                || next.sequence <= current.sequence
                || state.is_at(ZCodeStorageStartupPhase::Ready)
                || state.is_at(ZCodeStorageStartupPhase::Failed))
        {
            return false;
        }
        let timer = state.stop_timer();
        state.current = Some(next.clone());
        match next.phase {
            ZCodeStorageStartupPhase::Ready => state.settle(Pending::Ready),
            ZCodeStorageStartupPhase::Failed => {
                // The schema refuses a failed frame without a code.
                let code = next
                    .error_code
                    .unwrap_or(DatabaseStartupErrorCode::SqlFailed);
                state.terminal_error = Some(code);
                state.settle(Pending::Failed(code));
            }
            _ if state.pending == Pending::NotNeeded => state.pending = Pending::Open,
            _ => {}
        }
        drop(state);
        drop(timer);
        self.shared.settled.notify_all();
        self.shared.changed.fire(&next);
        true
    }

    /// The part of a wait that the original does at the call: whether there is anything to wait for.
    fn must_wait(&self, cancel: &CancelToken) -> Result<bool, ZCodeStorageStartupError> {
        if let Some(reason) = cancel.reason() {
            return Err(ZCodeStorageStartupError::Cancelled(reason));
        }
        let state = self.shared.lock();
        if let Some(code) = state.terminal_error {
            return Err(ZCodeStorageStartupError::Failed(code));
        }
        Ok(state.pending != Pending::NotNeeded && !state.is_at(ZCodeStorageStartupPhase::Ready))
    }

    /// Blocks until the database is ready, the start has failed or `cancel` fires. It answers at
    /// once where nothing has to be waited for.
    pub fn wait(&self, cancel: &CancelToken) -> Result<(), ZCodeStorageStartupError> {
        if !self.must_wait(cancel)? {
            return Ok(());
        }
        let shared = Arc::clone(&self.shared);
        let _wake = cancel.on_cancel(move |_| {
            // Under the lock, so that a wait between its check and its sleep does not miss it.
            drop(shared.lock());
            shared.settled.notify_all();
        });
        let mut state = self.shared.lock();
        loop {
            if let Some(outcome) = state.outcome(cancel) {
                return outcome;
            }
            #[cfg(test)]
            {
                state.asleep += 1;
            }
            state = self
                .shared
                .settled
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    /// The connection is closed: a start that is still open fails with `transport_closed`, and no
    /// listener is called any more.
    pub fn dispose(&self) {
        let mut state = self.shared.lock();
        let timer = state.stop_timer();
        if state.pending != Pending::NotNeeded
            && !state.is_at(ZCodeStorageStartupPhase::Ready)
            && state.terminal_error.is_none()
        {
            self.shared
                .fail(state, DatabaseStartupErrorCode::TransportClosed);
        } else {
            drop(state);
        }
        drop(timer);
        self.shared.changed.dispose();
    }

    #[cfg(test)]
    fn outcome(&self, cancel: &CancelToken) -> Option<Result<(), ZCodeStorageStartupError>> {
        self.shared.lock().outcome(cancel)
    }

    #[cfg(test)]
    fn asleep(&self) -> usize {
        self.shared.lock().asleep
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard, OnceLock, mpsc};
    use std::thread;
    use std::time::Instant;

    use zc_rt::clock::FakeClock;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/storage_startup_gate_probe.out");
    const LIMIT: Duration = Duration::from_secs(10);

    #[derive(Default)]
    struct Log {
        events: Vec<(ZCodeStorageStartupState, bool)>,
        inside: Vec<Option<bool>>,
        ended: Vec<(String, Option<String>)>,
        reactions: Vec<Value>,
        open: Vec<(String, CancelToken)>,
        tokens: Vec<(String, CancelToken)>,
        ids: Vec<String>,
    }

    struct Player {
        clock: FakeClock,
        gate: OnceLock<ZCodeStorageStartupGate>,
        log: Mutex<Log>,
    }

    fn is_uuid_v4(text: &str) -> bool {
        text.len() == 36
            && text.bytes().enumerate().all(|(at, byte)| match at {
                8 | 13 | 18 | 23 => byte == b'-',
                14 => byte == b'4',
                19 => matches!(byte, b'8' | b'9' | b'a' | b'b'),
                _ => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
            })
    }

    fn ending(result: Result<(), ZCodeStorageStartupError>) -> Option<String> {
        match result {
            Ok(()) => None,
            Err(ZCodeStorageStartupError::Cancelled(CancelReason::Other(reason))) => Some(reason),
            Err(error) => Some(error.to_string()),
        }
    }

    fn stopped() -> CancelReason {
        CancelReason::Other("stopped".to_string())
    }

    impl Player {
        fn log(&self) -> MutexGuard<'_, Log> {
            self.log.lock().expect("no step panics with the log")
        }

        fn gate(&self) -> &ZCodeStorageStartupGate {
            self.gate.get().expect("the first step makes the gate")
        }

        /// The state with each random id as its form and the number of its first appearance.
        fn masked(&self, mut state: ZCodeStorageStartupState) -> ZCodeStorageStartupState {
            let ids = &mut self.log().ids;
            let mut mask = |text: &str| {
                if !is_uuid_v4(text) {
                    return text.to_string();
                }
                let at = ids.iter().position(|id| id == text).unwrap_or_else(|| {
                    ids.push(text.to_string());
                    ids.len() - 1
                });
                format!("UUID-{}", at + 1)
            };
            state.attempt_id = mask(&state.attempt_id);
            if let Some(id) = state.database_id.strip_prefix("unresolved:") {
                state.database_id = format!("unresolved:{}", mask(id));
            }
            state
        }

        fn wait(&self, label: &str, cancel: CancelToken) {
            let answer = self.gate().must_wait(&cancel);
            let mut log = self.log();
            match answer {
                Ok(true) => log.open.push((label.to_string(), cancel)),
                Ok(false) => log.ended.push((label.to_string(), None)),
                Err(error) => log.ended.push((label.to_string(), ending(Err(error)))),
            }
        }

        fn take(self: &Arc<Self>, step: &Value) -> Option<bool> {
            let label = step[1].as_str().unwrap_or_default();
            match step[0].as_str().expect("a step has a name") {
                "new" => {
                    let gate = ZCodeStorageStartupGate::new(
                        step[1].as_bool().expect("a flag"),
                        step[2].as_u64().map(Duration::from_millis),
                        Arc::new(self.clock.clone()),
                    );
                    let player = Arc::downgrade(self);
                    gate.on_did_change().listen(move |state| {
                        let Some(player) = player.upgrade() else {
                            return;
                        };
                        let state = player.masked(state.clone());
                        let waiting = player.gate().is_waiting();
                        player.log().events.push((state, waiting));
                        let reactions = std::mem::take(&mut player.log().reactions);
                        for step in &reactions {
                            let answer = player.take(step);
                            player.log().inside.push(answer);
                        }
                    });
                    assert!(self.gate.set(gate).is_ok(), "one gate for each script");
                }
                "accept" => return Some(self.gate().accept(&step[1])),
                "wait" => {
                    let cancel = CancelToken::new();
                    self.log().tokens.push((label.to_string(), cancel.clone()));
                    self.wait(label, cancel);
                }
                "wait-without-a-signal" => self.wait(label, CancelToken::new()),
                "aborted-wait" => {
                    let cancel = CancelToken::new();
                    cancel.cancel(stopped());
                    self.wait(label, cancel);
                }
                "abort" => {
                    let tokens = self.log().tokens.clone();
                    let (_, token) = tokens
                        .iter()
                        .find(|(name, _)| name == label)
                        .expect("a wait of that name");
                    token.cancel(stopped());
                }
                "tick" => self
                    .clock
                    .advance(Duration::from_millis(step[1].as_u64().expect("a time"))),
                "dispose" => self.gate().dispose(),
                "react" => self.log().reactions = step[1].as_array().expect("steps").clone(),
                other => panic!("no such step: {other}"),
            }
            None
        }

        /// The waits that have ended since the last step, by their names.
        fn ended(&self) -> Vec<(String, Option<String>)> {
            let mut log = self.log();
            let open = std::mem::take(&mut log.open);
            for (label, cancel) in open {
                match self.gate().outcome(&cancel) {
                    Some(result) => log.ended.push((label, ending(result))),
                    None => log.open.push((label, cancel)),
                }
            }
            let mut ended = std::mem::take(&mut log.ended);
            ended.sort();
            ended
        }
    }

    fn state_of(value: &Value) -> Option<ZCodeStorageStartupState> {
        (!value.is_null()).then(|| {
            serde_json::from_value(value.clone()).expect("a state of the record has the type")
        })
    }

    fn play(row: &Value) -> Result<(), String> {
        let player = Arc::new(Player {
            clock: FakeClock::new(1_000_000),
            gate: OnceLock::new(),
            log: Mutex::default(),
        });
        for (at, wanted) in row["answers"].as_array().expect("steps").iter().enumerate() {
            let fault = |what: &str| Err(format!("step {at}: {what}"));
            let answer = player.take(&wanted["step"]);
            if answer != wanted["answer"].as_bool() {
                return fault("answer");
            }
            let events: Vec<(ZCodeStorageStartupState, bool)> = wanted["events"]
                .as_array()
                .expect("events")
                .iter()
                .map(|event| {
                    (
                        state_of(&event["state"]).expect("an event has a state"),
                        event["waiting"] == true,
                    )
                })
                .collect();
            if std::mem::take(&mut player.log().events) != events {
                return fault("events");
            }
            let inside: Vec<Option<bool>> = wanted["inside"]
                .as_array()
                .expect("answers")
                .iter()
                .map(Value::as_bool)
                .collect();
            if std::mem::take(&mut player.log().inside) != inside {
                return fault("answers inside the event");
            }
            let ended: Vec<(String, Option<String>)> = wanted["ended"]
                .as_array()
                .expect("waits")
                .iter()
                .map(|wait| {
                    (
                        wait[0].as_str().expect("a name").to_string(),
                        wait[1].as_str().map(str::to_string),
                    )
                })
                .collect();
            if player.ended() != ended {
                return fault("ended waits");
            }
            let snapshot = player.gate().snapshot().map(|state| player.masked(state));
            if snapshot != state_of(&wanted["snapshot"]) {
                return fault("snapshot");
            }
            if Some(player.gate().is_waiting()) != wanted["waiting"].as_bool() {
                return fault("is_waiting");
            }
        }
        Ok(())
    }

    #[test]
    fn the_scripts_of_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == "script")
            .collect();
        assert_eq!(rows.len(), 51);
        let faults: Vec<String> = rows
            .iter()
            .filter_map(|row| Some(format!("{}: {}", row["name"], play(row).err()?)))
            .collect();
        assert!(
            faults.is_empty(),
            "{} of 51 failed: {faults:#?}",
            faults.len()
        );
    }

    fn frame(phase: &str, sequence: u64) -> Value {
        serde_json::json!({
            "schemaVersion": 1,
            "attemptId": "attempt-1",
            "sequence": sequence,
            "databaseId": "opaque-db",
            "databaseKind": "session",
            "phase": phase,
            "elapsedMs": 0,
        })
    }

    /// How a wait on a thread of its own ends, when `end` comes while that thread sleeps.
    fn blocked_until(
        end: impl FnOnce(&ZCodeStorageStartupGate, &CancelToken, &FakeClock),
    ) -> Result<(), ZCodeStorageStartupError> {
        let clock = FakeClock::new(0);
        let gate = Arc::new(ZCodeStorageStartupGate::new(
            true,
            None,
            Arc::new(clock.clone()),
        ));
        let cancel = CancelToken::new();
        let (sender, receiver) = mpsc::channel();
        let (its_gate, its_cancel) = (Arc::clone(&gate), cancel.clone());
        let waiter = thread::spawn(move || sender.send(its_gate.wait(&its_cancel)));
        let begun = Instant::now();
        while gate.asleep() == 0 {
            assert!(begun.elapsed() < LIMIT, "the wait never began");
            thread::yield_now();
        }
        end(&gate, &cancel, &clock);
        let result = receiver.recv_timeout(LIMIT).expect("the wait ends");
        waiter
            .join()
            .expect("the waiter ends")
            .expect("its result is taken");
        result
    }

    #[test]
    fn ready_wakes_a_blocked_wait() {
        let mut accepted = false;
        let result = blocked_until(|gate, _, _| accepted = gate.accept(&frame("ready", 1)));
        assert!(accepted);
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn the_limit_wakes_a_blocked_wait() {
        assert_eq!(
            blocked_until(|_, _, clock| clock.advance(Duration::from_secs(30))),
            Err(ZCodeStorageStartupError::Failed(
                DatabaseStartupErrorCode::StartupStatusTimeout
            ))
        );
    }

    #[test]
    fn a_cancel_wakes_a_blocked_wait() {
        assert_eq!(
            blocked_until(|_, cancel, _| {
                cancel.cancel(CancelReason::User);
            }),
            Err(ZCodeStorageStartupError::Cancelled(CancelReason::User))
        );
    }

    #[test]
    fn the_timer_does_not_keep_a_dropped_gate() {
        let clock = FakeClock::new(0);
        let gate = ZCodeStorageStartupGate::new(true, None, Arc::new(clock.clone()));
        let (sender, receiver) = mpsc::channel();
        gate.on_did_change().listen(move |_| {
            // The receiver outlives every call.
            let _sent = sender.send(());
        });
        drop(gate);
        clock.advance(Duration::from_secs(30));
        assert_eq!(receiver.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
}
