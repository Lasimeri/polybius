//! Port of `packages/services/src/setting/settingsWriteQueue.ts` (53 lines): the limit of time of
//! one write of the settings file, and the name of the file that the write goes through.
//!
//! WHY `enter_commit_phase` ANSWERS HERE AND NOT IN THE ORIGINAL. The original has one thread: its
//! update asks whether its write still counts and enters the commit phase with nothing in between.
//! Here the limit can run out between the two, and an old write would land over a newer one. So
//! "the time has run out" and "the commit begins" are ONE step under ONE lock, and an update that
//! is answered `false` MUST NOT COMMIT. The original's update runs on into its commit phase after
//! the limit (rows `too-long-before-the-commit` and others) and is stopped by its caller's count of
//! generations (settingService.ts, lines 248 to 266); that count is still the caller's.
//!
//! Differences, accepted by the coordinator:
//! - The update runs on a named thread of the registry. After a limit that ran out it is left to
//!   end there, as the original's promise is.
//! - The wait takes a cancel token. One that fires before the commit phase counts as a limit that
//!   has run out, with an answer of its own; one that fires in the commit phase is not heeded, for
//!   a commit is not torn. A write whose token has fired already does not start its update.
//! - The clock and the limit are handed in; the original reads the limit itself.
//!
//! The expiry is called on the caller's thread before the answer is given. An update can therefore
//! be refused its commit a moment before the caller has counted its write as expired.
//!
//! No type of this file derives Debug: the update's own error can hold text of the settings.
//!
//! Proven by the 30 `limit`, `temp` and `queue` rows of lanes/t26/group_m_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). Read, not probed: a limit with a fraction
//! above 1 waits its whole milliseconds; the variable read from the process.

use std::any::Any;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use zc_json::number::{parse_js_number, to_js_string};
use zc_libs::ids::random_hex;
use zc_rt::registry::Registry;
use zc_rt::{CancelReason, CancelToken, Clock, RtError};
use zc_shared::port_env;

const SETTINGS_WRITE_QUEUE_TIMEOUT_MS: f64 = 30_000.0;
const SETTINGS_WRITE_QUEUE_TIMEOUT_ENV: &str = "ZCODE_SETTING_WRITE_QUEUE_TIMEOUT_MS";
/// The longest time node's timers keep; one outside 1 to this fires after a millisecond.
const LONGEST_TIMER_MS: f64 = 2_147_483_647.0;

/// Why a write of the settings did not end well.
pub enum SettingsWriteQueueError<E> {
    /// The limit ran out before the commit phase; the limit in milliseconds.
    TimedOut(f64),
    /// The caller's token fired before the commit phase.
    Cancelled(CancelReason),
    /// The update's own error.
    Update(E),
    /// The update's thread could not be started; nothing was run.
    NotStarted(RtError),
}

impl<E: fmt::Display> fmt::Display for SettingsWriteQueueError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TimedOut(limit) => write!(
                f,
                "settingService update timed out after {}ms",
                to_js_string(*limit)
            ),
            Self::Cancelled(reason) => reason.fmt(f),
            Self::Update(error) => error.fmt(f),
            Self::NotStarted(error) => error.fmt(f),
        }
    }
}

/// The limit of a write, read from this program's own variable.
pub fn get_settings_write_queue_timeout_ms() -> f64 {
    settings_write_queue_timeout_ms(
        port_env::process_var(SETTINGS_WRITE_QUEUE_TIMEOUT_ENV).as_deref(),
    )
}

/// The limit in milliseconds that the variable's text names; 30 seconds when it names no positive
/// finite number.
pub fn settings_write_queue_timeout_ms(raw_value: Option<&str>) -> f64 {
    raw_value
        .map(parse_js_number)
        .filter(|limit| limit.is_finite() && *limit > 0.0)
        .unwrap_or(SETTINGS_WRITE_QUEUE_TIMEOUT_MS)
}

/// Names the file that a write fills before it takes the place of `settings_file`. Nothing is
/// created.
pub fn build_settings_temp_file(clock: &dyn Clock, settings_file: &Path) -> PathBuf {
    let mut name = settings_file.as_os_str().to_owned();
    name.push(format!(
        ".tmp-{}-{}-{}",
        std::process::id(),
        clock.wall_ms(),
        random_hex(7)
    ));
    PathBuf::from(name)
}

/// Where a write stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The update runs and has not begun its commit: the limit and the token count.
    Open,
    /// The commit has begun: only the update's end counts.
    Committing,
    /// The answer stands.
    Over,
}

enum Outcome<E> {
    Ended(Result<(), E>),
    Panicked(Box<dyn Any + Send>),
    TimedOut,
    Cancelled(CancelReason),
}

struct Progress<E> {
    phase: Phase,
    outcome: Option<Outcome<E>>,
}

/// One write, shared by the caller, the update's thread, the timer and the token.
struct Write<E> {
    progress: Mutex<Progress<E>>,
    over: Condvar,
}

impl<E> Write<E> {
    fn lock(&self) -> MutexGuard<'_, Progress<E>> {
        self.progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whether the commit may begin; from here on neither the limit nor the token counts.
    fn enter_commit_phase(&self) -> bool {
        let mut progress = self.lock();
        if progress.phase == Phase::Over {
            return false;
        }
        progress.phase = Phase::Committing;
        true
    }

    /// Ends the write from outside, unless its commit has begun or its answer stands.
    fn expire(&self, outcome: Outcome<E>) {
        let mut progress = self.lock();
        if progress.phase == Phase::Open {
            self.settle(&mut progress, outcome);
        }
    }

    /// The update's own end, which is dropped when the answer stands.
    fn end(&self, outcome: Outcome<E>) {
        let mut progress = self.lock();
        if progress.phase != Phase::Over {
            self.settle(&mut progress, outcome);
        }
    }

    fn settle(&self, progress: &mut Progress<E>, outcome: Outcome<E>) {
        progress.phase = Phase::Over;
        progress.outcome = Some(outcome);
        self.over.notify_all();
    }

    fn wait(&self) -> Outcome<E> {
        let mut progress = self.lock();
        loop {
            if let Some(outcome) = progress.outcome.take() {
                return outcome;
            }
            progress = self
                .over
                .wait(progress)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

fn timer_delay(timeout_ms: f64) -> Duration {
    if (1.0..=LONGEST_TIMER_MS).contains(&timeout_ms) {
        Duration::from_millis(timeout_ms as u64)
    } else {
        Duration::from_millis(1)
    }
}

/// Runs one write of the settings under a limit of time and waits for its end.
///
/// `run_update` is given `enter_commit_phase`: it calls that directly before its commit and does
/// not commit when the answer is `false`. `expire_current_write` is called, before this function
/// answers, when the limit ran out or `cancel` fired before the commit phase.
///
/// # Panics
///
/// With the update's own panic, when the update panics before its time has run out.
pub fn with_settings_write_queue_timeout<E, U>(
    clock: &dyn Clock,
    cancel: &CancelToken,
    timeout_ms: f64,
    run_update: U,
    expire_current_write: impl FnOnce(),
) -> Result<(), SettingsWriteQueueError<E>>
where
    E: Send + 'static,
    U: FnOnce(&dyn Fn() -> bool) -> Result<(), E> + Send + 'static,
{
    if let Some(reason) = cancel.reason() {
        expire_current_write();
        return Err(SettingsWriteQueueError::Cancelled(reason));
    }
    let write = Arc::new(Write {
        progress: Mutex::new(Progress {
            phase: Phase::Open,
            outcome: None,
        }),
        over: Condvar::new(),
    });
    // Both are dropped, and with that taken back, when this function returns.
    let _timer = {
        let write = Arc::clone(&write);
        clock.schedule(
            timer_delay(timeout_ms),
            Box::new(move || write.expire(Outcome::TimedOut)),
        )
    };
    let _cancelled = {
        let write = Arc::clone(&write);
        cancel.on_cancel(move |reason| write.expire(Outcome::Cancelled(reason.clone())))
    };
    let update = {
        let write = Arc::clone(&write);
        move || {
            let run = AssertUnwindSafe(|| run_update(&|| write.enter_commit_phase()));
            write.end(match panic::catch_unwind(run) {
                Ok(result) => Outcome::Ended(result),
                Err(payload) => Outcome::Panicked(payload),
            });
        }
    };
    Registry::global()
        .try_spawn("settings-write", update)
        .map_err(SettingsWriteQueueError::NotStarted)?;
    match write.wait() {
        Outcome::Ended(result) => result.map_err(SettingsWriteQueueError::Update),
        Outcome::Panicked(payload) => panic::resume_unwind(payload),
        Outcome::TimedOut => {
            expire_current_write();
            Err(SettingsWriteQueueError::TimedOut(timeout_ms))
        }
        Outcome::Cancelled(reason) => {
            expire_current_write();
            Err(SettingsWriteQueueError::Cancelled(reason))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use serde_json::{Value, json};
    use zc_rt::registry::{self, Handle};
    use zc_rt::{Deferred, FakeClock, Latch, deferred};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_m_probe.out");
    /// The limit of every wait of these tests.
    const PATIENCE: Duration = Duration::from_secs(5);

    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count);
        rows
    }

    /// What the update of a case does.
    #[derive(Clone, Copy, Default)]
    struct Plan {
        hold_before: bool,
        commit: bool,
        hold_after: bool,
        fail: bool,
    }

    /// One write on a thread of its own. The update stops at `door` where its plan holds it, and
    /// says so by `at_door`.
    struct Case {
        clock: FakeClock,
        cancel: CancelToken,
        events: Arc<Mutex<Vec<&'static str>>>,
        at_door: Arc<Latch>,
        door: Arc<Latch>,
        ended: Arc<Latch>,
        answer: Deferred<Option<String>>,
        caller: Handle<()>,
    }

    fn wait_for(latch: &Latch) {
        let set = latch.wait_timeout(PATIENCE, &CancelToken::new());
        assert!(matches!(set, Ok(true)), "a latch was not set in time");
    }

    impl Case {
        fn start(limit: f64, plan: Plan) -> Case {
            let clock = FakeClock::new(1_766_000_000_000);
            let cancel = CancelToken::new();
            let events = Arc::new(Mutex::new(Vec::new()));
            let [at_door, door, ended] = [(); 3].map(|()| Arc::new(Latch::new()));
            let (resolver, answer) = deferred();
            let update = {
                let (events, at_door) = (Arc::clone(&events), Arc::clone(&at_door));
                let (door, ended) = (Arc::clone(&door), Arc::clone(&ended));
                move |enter_commit_phase: &dyn Fn() -> bool| {
                    let push = |event| events.lock().expect("the events").push(event);
                    let hold = || {
                        at_door.set();
                        wait_for(&door);
                    };
                    push("run");
                    if plan.hold_before {
                        hold();
                    }
                    if plan.commit {
                        push(if enter_commit_phase() {
                            "enter"
                        } else {
                            "refused"
                        });
                    }
                    if plan.hold_after {
                        hold();
                    }
                    push("end");
                    ended.set();
                    if plan.fail {
                        Err("the update failed")
                    } else {
                        Ok(())
                    }
                }
            };
            let caller = {
                let (clock, cancel) = (clock.clone(), cancel.clone());
                let events = Arc::clone(&events);
                registry::spawn("settings-write-caller", move || {
                    let expire = || events.lock().expect("the events").push("expire");
                    let answer =
                        with_settings_write_queue_timeout(&clock, &cancel, limit, update, expire);
                    resolver.resolve(answer.err().map(|error| error.to_string()));
                })
            };
            Case {
                clock,
                cancel,
                events,
                at_door,
                door,
                ended,
                answer,
                caller,
            }
        }

        fn advance(&self, ms: u64) {
            self.clock.advance(Duration::from_millis(ms));
        }

        fn answer(&self) -> Option<String> {
            match self.answer.wait_timeout(PATIENCE, &CancelToken::new()) {
                Ok(Some(answer)) => answer,
                _ => panic!("the write gave no answer in time"),
            }
        }

        fn events(&self) -> Vec<&'static str> {
            self.events.lock().expect("the events").clone()
        }

        fn end(self) {
            assert!(self.caller.join().is_ok(), "the caller ended by a panic");
        }
    }

    #[test]
    fn limits_are_as_the_rows_say() {
        for (index, row) in rows("limit", 18).iter().enumerate() {
            let limit = settings_write_queue_timeout_ms(row["value"].as_str());
            assert_eq!(Some(limit), row["limit"].as_f64(), "limit row {index}");
        }
    }

    #[test]
    fn a_temp_file_is_named_and_not_made() {
        assert_eq!(rows("temp", 1)[0]["form"], true);
        let clock = FakeClock::new(1_766_000_000_000);
        let settings = Path::new("/invented/setting.json");
        let temp = build_settings_temp_file(&clock, settings);
        assert!(!temp.exists());
        let start = format!(
            "/invented/setting.json.tmp-{}-1766000000000-",
            std::process::id()
        );
        let text = temp.to_str().expect("the name is text");
        let random = text.strip_prefix(&start).expect("the name's start");
        assert!((1..=14).contains(&random.len()));
        assert!(
            random
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        );
        assert_ne!(temp, build_settings_temp_file(&clock, settings));
    }

    /// The original's update runs on into its commit after the limit; the port's is refused there.
    #[test]
    fn writes_end_as_the_rows_say_and_none_commits_after_its_limit() {
        for row in rows("queue", 11) {
            let name = row["name"].as_str().expect("a name");
            let limit = settings_write_queue_timeout_ms(row["limit"].as_str());
            let plan = Plan {
                hold_before: row["before"] == "long",
                commit: row["commit"] == true,
                hold_after: row["after"] == "long",
                fail: row["fail"] == true,
            };
            let case = Case::start(limit, plan);
            if plan.hold_before || plan.hold_after {
                wait_for(&case.at_door);
                if limit == 50.0 {
                    case.advance(49);
                    assert!(!case.answer.is_resolved(), "{name}: too early");
                }
                case.advance(1);
            }
            if plan.hold_after {
                assert!(!case.answer.is_resolved(), "{name}: a commit was left");
                case.door.set();
            }
            let answer = case.answer();
            case.door.set();
            wait_for(&case.ended);
            assert_eq!(json!(answer), row["answer"], "{name}");
            let mut expected = row["events"].clone();
            let events = expected.as_array_mut().expect("events");
            if let Some(expired) = events.iter().position(|event| event == "expire") {
                for event in &mut events[expired..] {
                    if event == "enter" {
                        *event = json!("refused");
                    }
                }
            }
            assert_eq!(json!(case.events()), expected, "{name}");
            case.end();
        }
    }

    #[test]
    fn a_cancel_before_the_commit_ends_the_wait_and_refuses_the_commit() {
        let case = Case::start(
            50.0,
            Plan {
                hold_before: true,
                commit: true,
                ..Plan::default()
            },
        );
        wait_for(&case.at_door);
        case.cancel.cancel(CancelReason::User);
        assert_eq!(case.answer(), Some(CancelReason::User.to_string()));
        assert_eq!(case.events(), ["run", "expire"]);
        case.door.set();
        wait_for(&case.ended);
        assert_eq!(case.events(), ["run", "expire", "refused", "end"]);
        case.end();
    }

    #[test]
    fn a_cancel_in_the_commit_is_not_heeded() {
        let case = Case::start(
            50.0,
            Plan {
                commit: true,
                hold_after: true,
                ..Plan::default()
            },
        );
        wait_for(&case.at_door);
        case.cancel.cancel(CancelReason::User);
        case.advance(100);
        assert!(!case.answer.is_resolved());
        case.door.set();
        assert_eq!(case.answer(), None);
        assert_eq!(case.events(), ["run", "enter", "end"]);
        case.end();
    }

    #[test]
    fn a_write_that_is_cancelled_already_does_not_run() {
        let cancel = CancelToken::new();
        cancel.cancel(CancelReason::Shutdown);
        let mut expired = 0;
        let ran = Arc::new(Latch::new());
        let update = {
            let ran = Arc::clone(&ran);
            move |_: &dyn Fn() -> bool| -> Result<(), String> {
                ran.set();
                Ok(())
            }
        };
        let clock = FakeClock::new(0);
        let answer =
            with_settings_write_queue_timeout(&clock, &cancel, 50.0, update, || expired += 1);
        assert!(matches!(
            answer,
            Err(SettingsWriteQueueError::Cancelled(CancelReason::Shutdown))
        ));
        assert_eq!((expired, ran.is_set()), (1, false));
        assert_eq!(clock.pending_tasks(), 0);
    }

    #[test]
    fn a_panic_in_the_commit_reaches_the_caller() {
        let (resolver, answer) = deferred();
        registry::spawn("settings-write-caller", move || {
            let update = |enter_commit_phase: &dyn Fn() -> bool| -> Result<(), String> {
                assert!(enter_commit_phase());
                panic::resume_unwind(Box::new(7_u8))
            };
            let clock = FakeClock::new(0);
            let cancel = CancelToken::new();
            let payload = panic::catch_unwind(AssertUnwindSafe(|| {
                with_settings_write_queue_timeout(&clock, &cancel, 50.0, update, || {}).is_ok()
            }));
            resolver.resolve(payload.map_err(|payload| payload.downcast_ref::<u8>().copied()));
        });
        let answer = answer.wait_timeout(PATIENCE, &CancelToken::new());
        assert!(matches!(answer, Ok(Some(Err(Some(7))))));
    }
}
