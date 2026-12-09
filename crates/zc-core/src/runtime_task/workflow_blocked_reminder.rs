//! Port of `apps/zcode-cli/packages/core/src/runtime-task/workflow-blocked-reminder.ts` (211
//! lines): the clock that reminds an idle main agent that a run still waits on a decision
//! (docs/dynamic-workflow/transcript-and-notifications.md, "Reminding an idle main agent").
//!
//! An escalated question and a hole each send one notification and wake one turn. That turn can
//! be wasted: the request fails, the app quits, the model ends without answering, or one turn
//! carries several notifications and misses one; none of this leaves a trace on the run, and a
//! parked branch has no timeout. So the clock does not ask whether a notification arrived, only
//! about state: **the session is idle and one of its live runs still has an open decision**;
//! when the time is up, the main agent is told once more.
//!
//! Three rules:
//! - It measures **idle time** (from the moment the command queue drains, reset by the start of
//!   any turn), not how long a decision has been open: while a turn runs, the original
//!   notification is either in front of the model or queued behind that turn, and one more
//!   beside it is only a duplicate.
//! - What is open is **read when the time is up** (the host's `read_open`: the run snapshot's
//!   pending questions and waiting holes). No copy of the open set is kept; the only memory is
//!   how many times each run was reminded, and open-set events only serve to forget that count.
//! - Each run gets at most as many reminders as [`WORKFLOW_BLOCKED_REMINDER_DELAYS_MS`] has
//!   entries, **counted when enqueued**: a provider that keeps failing costs two reminder turns
//!   and then silence, never a retry loop.
//!
//! This file is a pure state machine: the clock, the timers and "who is live / what is open /
//! how to send" all come from the host (the runtime's host is
//! runtime/methods/dynamic_workflow_blocked_reminder.rs).
//!
//! Differences from the original:
//! - The host object literal is [`WorkflowBlockedReminderHost`], a struct of closures; its
//!   optional members are `Option`s. `readOpen` blocks and returns `Err` where the original
//!   throws.
//! - The defaults of the host's optional `now` and `setTimer` (`Date.now`, `setTimeout`) come
//!   from the `Arc<dyn Clock>` the constructor is given; the default timer runs its callback on
//!   a thread of its own (a registry thread), so that the snapshot reads never hold the clock's
//!   timer thread, and like the original's `unref`'d timer it never keeps the process alive.
//! - The methods take `&self`; the state sits behind one mutex that is never held while a host
//!   callback runs, and a timer callback holds a weak reference to the clock.
//! - Durations are `u64` milliseconds, times `i64` milliseconds.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use zc_contracts::interfaces::dynamic_workflow_run_hole_port::DynamicWorkflowRunHole;
use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunPendingQuestion;
use zc_rt::Clock;

const MINUTE_MS: u64 = 60_000;

/// The idle time each reminder needs: the first after 15 minutes; the second after another 30
/// idle minutes once the turn the first one woke has ended. Index = how many reminders the run
/// already had; past the end means "no more reminders".
pub const WORKFLOW_BLOCKED_REMINDER_DELAYS_MS: [u64; 2] = [15 * MINUTE_MS, 30 * MINUTE_MS];

/// `WorkflowOpenDecisions`: the decisions a run has open right now. `holes` holds only the
/// `waiting` ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowOpenDecisions {
    /// `questions`
    pub questions: Vec<DynamicWorkflowRunPendingQuestion>,
    /// `holes`
    pub holes: Vec<DynamicWorkflowRunHole>,
    /// The run's draft file (the snapshot's `scriptPath`); the reminder text tells the model to
    /// read the context of the holes there.
    pub draft_path: Option<String>,
}

/// `WorkflowBlockedReminder`: one reminder to send. `ordinal` counts from 1, `total` is the
/// limit; `now` is the moment the time was up (the same clock measures the waiting time).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowBlockedReminder {
    /// `runId`
    pub run_id: String,
    /// `open`
    pub open: WorkflowOpenDecisions,
    /// `ordinal`
    pub ordinal: usize,
    /// `total`
    pub total: usize,
    /// `now`
    pub now: i64,
}

/// A timer callback (`() => void`).
pub type WorkflowBlockedReminderTimerCallback = Box<dyn FnOnce() + Send>;
/// The cancel function a timer returns (`() => void`).
pub type WorkflowBlockedReminderTimerCancel = Box<dyn FnOnce() + Send>;

/// `WorkflowBlockedReminderHost`.
pub struct WorkflowBlockedReminderHost {
    /// The workflow runs of this session that are live right now (read at every evaluation,
    /// never cached).
    pub live_run_ids: Box<dyn Fn() -> Vec<String> + Send + Sync>,
    /// Whether the session is idle right now (no running, queued or reserved turn). The last
    /// check when the time is up.
    pub is_idle: Box<dyn Fn() -> bool + Send + Sync>,
    /// The decisions this run has open right now; `None` when there are none. May fail: the
    /// clock skips the run.
    pub read_open: WorkflowBlockedReminderReadOpen,
    /// Sends one reminder. Synchronous, never fails.
    pub remind: Box<dyn Fn(WorkflowBlockedReminder) + Send + Sync>,
    /// Where a failed snapshot read goes (absent means silent).
    pub on_read_error: Option<WorkflowBlockedReminderOnReadError>,
    /// `now?()`
    pub now: Option<Box<dyn Fn() -> i64 + Send + Sync>>,
    /// Schedules a timer and returns its cancel function. The default is the clock's timer,
    /// which never keeps the process alive.
    pub set_timer: Option<WorkflowBlockedReminderSetTimer>,
}

/// The failure of a snapshot read (`readOpen` may throw anything).
pub type WorkflowBlockedReminderReadError = Box<dyn Error + Send + Sync>;
/// `WorkflowBlockedReminderHost["readOpen"]`.
pub type WorkflowBlockedReminderReadOpen = Box<
    dyn Fn(&str) -> Result<Option<WorkflowOpenDecisions>, WorkflowBlockedReminderReadError>
        + Send
        + Sync,
>;
/// `WorkflowBlockedReminderHost["onReadError"]`.
pub type WorkflowBlockedReminderOnReadError =
    Box<dyn Fn(&str, &(dyn Error + Send + Sync)) + Send + Sync>;
/// `WorkflowBlockedReminderHost["setTimer"]`.
pub type WorkflowBlockedReminderSetTimer = Box<
    dyn Fn(WorkflowBlockedReminderTimerCallback, u64) -> WorkflowBlockedReminderTimerCancel
        + Send
        + Sync,
>;

fn default_set_timer(
    clock: &Arc<dyn Clock>,
    callback: WorkflowBlockedReminderTimerCallback,
    delay_ms: u64,
) -> WorkflowBlockedReminderTimerCancel {
    // A 15-minute reminder clock must not be the reason a headless process is slow to exit: the
    // clock's timers never hold the process. The callback reads snapshots, so it runs on a
    // thread of its own instead of the shared timer thread.
    let scheduled = clock.schedule(
        Duration::from_millis(delay_ms),
        Box::new(move || {
            drop(zc_rt::registry::spawn(
                "workflow-blocked-reminder",
                callback,
            ));
        }),
    );
    Box::new(move || drop(scheduled))
}

/// The clock's state (`sent`, `idleSince`, `cancelTimer`, `epoch`, `stopped`).
#[derive(Default)]
struct ClockState {
    /// How many reminders each run already had (absent = 0). The only state that survives an
    /// idle stretch.
    sent: HashMap<String, usize>,
    /// The start of the current idle stretch; `None` = the session is not idle (a turn runs,
    /// or it was never idle).
    idle_since: Option<i64>,
    cancel_timer: Option<WorkflowBlockedReminderTimerCancel>,
    /// Bumped by every stop or rearm; a due callback and the continuation of a snapshot read
    /// use it to tell whether they are stale.
    epoch: u64,
    stopped: bool,
}

struct ClockInner {
    host: WorkflowBlockedReminderHost,
    delays: Vec<u64>,
    clock: Arc<dyn Clock>,
    state: Mutex<ClockState>,
    this: Weak<ClockInner>,
}

/// `WorkflowBlockedReminderClock`.
pub struct WorkflowBlockedReminderClock {
    inner: Arc<ClockInner>,
}

impl WorkflowBlockedReminderClock {
    /// `new WorkflowBlockedReminderClock(host, delays)`; `delays` defaults to
    /// [`WORKFLOW_BLOCKED_REMINDER_DELAYS_MS`], `clock` gives the defaults of the host's
    /// optional `now` and `set_timer`.
    pub fn new(
        host: WorkflowBlockedReminderHost,
        delays: Option<Vec<u64>>,
        clock: Arc<dyn Clock>,
    ) -> WorkflowBlockedReminderClock {
        WorkflowBlockedReminderClock {
            inner: Arc::new_cyclic(|this| ClockInner {
                host,
                delays: delays.unwrap_or_else(|| WORKFLOW_BLOCKED_REMINDER_DELAYS_MS.to_vec()),
                clock,
                state: Mutex::new(ClockState::default()),
                this: this.clone(),
            }),
        }
    }

    /// `sessionBusy`: a turn starts (from any source): the clock stops, the idle time is void.
    pub fn session_busy(&self) {
        self.inner.state().idle_since = None;
        self.inner.disarm();
    }

    /// `sessionIdle`: the command queue drained. A no-op inside an idle stretch: draining an
    /// empty queue is not a turn and must not reset the idle time.
    pub fn session_idle(&self) {
        {
            let state = self.inner.state();
            if state.stopped || state.idle_since.is_some() {
                return;
            }
        }
        let now = self.inner.now();
        self.inner.state().idle_since = Some(now);
        self.inner.arm(0);
    }

    /// `userSpoke`: the user sent a message (a prompt, or a steer into the running turn):
    /// every run gets a fresh pair of reminders.
    pub fn user_spoke(&self) {
        self.inner.state().sent.clear();
    }

    /// `openSetChanged`: this run's open set changed (raised / resolved / reached / filled): it
    /// gets a fresh pair of reminders. If the session is idle, the idle clock restarts now too;
    /// otherwise, on a session idle for three hours, the new pair would never be scheduled
    /// because "15 minutes passed long ago".
    pub fn open_set_changed(&self, run_id: &str) {
        {
            let mut state = self.inner.state();
            state.sent.remove(run_id);
            if state.stopped || state.idle_since.is_none() {
                return;
            }
        }
        let now = self.inner.now();
        self.inner.state().idle_since = Some(now);
        self.inner.arm(0);
    }

    /// `stop`: the session closes; from now on no entry schedules or sends anything.
    pub fn stop(&self) {
        {
            let mut state = self.inner.state();
            state.stopped = true;
            state.idle_since = None;
        }
        self.inner.disarm();
    }
}

impl ClockInner {
    fn state(&self) -> MutexGuard<'_, ClockState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn now(&self) -> i64 {
        match &self.host.now {
            Some(now) => now(),
            None => self.clock.wall_ms(),
        }
    }

    fn disarm(&self) {
        let cancel_timer = {
            let mut state = self.state();
            state.epoch += 1;
            state.cancel_timer.take()
        };
        if let Some(cancel_timer) = cancel_timer {
            cancel_timer();
        }
    }

    /// The idle time this run's next reminder needs; `None` once the reminders are used up.
    fn delay_for(&self, state: &ClockState, run_id: &str) -> Option<u64> {
        self.delays
            .get(state.sent.get(run_id).copied().unwrap_or(0))
            .copied()
    }

    /// The live runs; forgets the counts of runs that are no longer live on the way (the same
    /// id rearmed later by a resume is a new life and starts from the first reminder).
    fn live_runs(&self) -> Vec<String> {
        let live = (self.host.live_run_ids)();
        let mut state = self.state();
        if !state.sent.is_empty() {
            let alive: HashSet<&str> = live.iter().map(String::as_str).collect();
            state
                .sent
                .retain(|run_id, _| alive.contains(run_id.as_str()));
        }
        live
    }

    /// Schedules the next due time: the smallest delay above `reached` among the live runs.
    /// Nothing is scheduled when there is none.
    fn arm(&self, reached: u64) {
        self.disarm();
        let Some(idle_since) = self.state().idle_since else {
            return;
        };
        let live_runs = self.live_runs();
        let (next, epoch) = {
            let state = self.state();
            let mut next: Option<u64> = None;
            for run_id in &live_runs {
                let Some(delay) = self.delay_for(&state, run_id) else {
                    continue;
                };
                if delay <= reached {
                    continue;
                }
                if next.is_none_or(|next| delay < next) {
                    next = Some(delay);
                }
            }
            (next, state.epoch)
        };
        let Some(target) = next else {
            return;
        };
        let wait = u64::try_from(idle_since + target as i64 - self.now()).unwrap_or(0);
        let this = self.this.clone();
        let callback: WorkflowBlockedReminderTimerCallback = Box::new(move || {
            if let Some(inner) = this.upgrade() {
                inner.expire(epoch, target);
            }
        });
        let cancel_timer = match &self.host.set_timer {
            Some(set_timer) => set_timer(callback, wait),
            None => default_set_timer(&self.clock, callback, wait),
        };
        self.state().cancel_timer = Some(cancel_timer);
    }

    /// The idle time reached `reached`: reads the open set of every due run and sends one
    /// reminder for each that is still open.
    fn expire(&self, epoch: u64, reached: u64) {
        let fired_timer = {
            let mut state = self.state();
            if epoch != state.epoch || state.stopped {
                return;
            }
            state.cancel_timer.take()
        };
        drop(fired_timer);
        // The last check: the start of that turn should already have stopped the clock; this
        // only guards against one missing wire.
        if !(self.host.is_idle)() {
            return;
        }

        let mut due: Vec<(String, WorkflowOpenDecisions)> = Vec::new();
        for run_id in self.live_runs() {
            let delay = self.delay_for(&self.state(), &run_id);
            if delay.is_none_or(|delay| delay > reached) {
                continue;
            }
            match (self.host.read_open)(&run_id) {
                Ok(Some(open)) => {
                    if open.questions.len() + open.holes.len() > 0 {
                        due.push((run_id, open));
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    if let Some(on_read_error) = &self.host.on_read_error {
                        on_read_error(&run_id, error.as_ref());
                    }
                }
            }
        }
        // A turn came (or the session closed) while the snapshots were read: this due time is
        // void. That turn either carries the notification itself or restarts the clock when it
        // ends.
        if epoch != self.state().epoch {
            return;
        }

        let now = self.now();
        for (run_id, open) in due {
            // Counted when enqueued, recorded before sending: `remind` wakes a turn
            // synchronously and stops the clock through `session_busy`.
            let ordinal = {
                let mut state = self.state();
                let ordinal = state.sent.get(&run_id).copied().unwrap_or(0) + 1;
                state.sent.insert(run_id.clone(), ordinal);
                ordinal
            };
            (self.host.remind)(WorkflowBlockedReminder {
                run_id,
                open,
                ordinal,
                total: self.delays.len(),
                now,
            });
        }
        // No turn started because of it (nothing due was still open, or the entry dropped the
        // notification): schedule the later delay, if any.
        if epoch == self.state().epoch {
            self.arm(reached);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};

    use serde_json::json;

    use super::*;

    const MIN: u64 = 60_000;
    // The clock is advanced by the specified times; the expectations are not read from the
    // implementation, so that a wrong delay cannot make the tests follow it.
    const FIRST: u64 = 15 * MIN;
    const SECOND: u64 = 30 * MIN;

    fn question(qid: &str) -> DynamicWorkflowRunPendingQuestion {
        serde_json::from_value(json!({
            "qid": qid, "actor": "actor#1@1", "question": format!("q {qid}"), "askedAt": 0,
        }))
        .expect("a test question parses")
    }

    fn hole(site_id: &str) -> DynamicWorkflowRunHole {
        serde_json::from_value(json!({
            "siteId": site_id, "ordinal": 1, "name": site_id, "type": "Plan",
            "state": "waiting", "since": 0,
        }))
        .expect("a test hole parses")
    }

    fn open(
        questions: Vec<DynamicWorkflowRunPendingQuestion>,
        holes: Vec<DynamicWorkflowRunHole>,
    ) -> WorkflowOpenDecisions {
        WorkflowOpenDecisions {
            questions,
            holes,
            draft_path: None,
        }
    }

    struct Timer {
        id: u64,
        at: u64,
        callback: WorkflowBlockedReminderTimerCallback,
    }

    /// The test's hand-written host: a manual clock and manual timers, never a real wait.
    #[derive(Default)]
    struct Shared {
        now: AtomicU64,
        next_timer_id: AtomicU64,
        timers: Mutex<Vec<Timer>>,
        open: Mutex<HashMap<String, WorkflowOpenDecisions>>,
        live: Mutex<Vec<String>>,
        sent: Mutex<Vec<WorkflowBlockedReminder>>,
        reads: Mutex<Vec<String>>,
        idle: AtomicBool,
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    struct Harness {
        clock: WorkflowBlockedReminderClock,
        shared: Arc<Shared>,
    }

    fn harness() -> Harness {
        let shared = Arc::new(Shared::default());
        shared.idle.store(true, Ordering::SeqCst);
        let (s1, s2, s3, s4, s5, s6) = (
            Arc::clone(&shared),
            Arc::clone(&shared),
            Arc::clone(&shared),
            Arc::clone(&shared),
            Arc::clone(&shared),
            Arc::clone(&shared),
        );
        let host = WorkflowBlockedReminderHost {
            is_idle: Box::new(move || s1.idle.load(Ordering::SeqCst)),
            live_run_ids: Box::new(move || lock(&s2.live).clone()),
            now: Some(Box::new(move || s3.now.load(Ordering::SeqCst) as i64)),
            read_open: Box::new(move |run_id| {
                lock(&s4.reads).push(run_id.to_string());
                Ok(lock(&s4.open).get(run_id).cloned())
            }),
            remind: Box::new(move |reminder| lock(&s5.sent).push(reminder)),
            on_read_error: None,
            set_timer: Some(Box::new(move |callback, delay_ms| {
                let id = s6.next_timer_id.fetch_add(1, Ordering::SeqCst);
                let at = s6.now.load(Ordering::SeqCst) + delay_ms;
                lock(&s6.timers).push(Timer { id, at, callback });
                let timers = Arc::clone(&s6);
                Box::new(move || lock(&timers.timers).retain(|timer| timer.id != id))
            })),
        };
        Harness {
            clock: WorkflowBlockedReminderClock::new(
                host,
                None,
                Arc::new(zc_rt::FakeClock::new(0)),
            ),
            shared,
        }
    }

    impl Harness {
        /// Advances the manual clock and fires the due timers (including those their callbacks
        /// schedule).
        fn advance(&self, ms: u64) {
            let target = self.shared.now.load(Ordering::SeqCst) + ms;
            loop {
                let due = {
                    let mut timers = lock(&self.shared.timers);
                    let next = timers
                        .iter()
                        .enumerate()
                        .filter(|(_, timer)| timer.at <= target)
                        .min_by_key(|(_, timer)| (timer.at, timer.id))
                        .map(|(index, _)| index);
                    next.map(|index| timers.remove(index))
                };
                let Some(timer) = due else {
                    break;
                };
                self.shared.now.store(timer.at, Ordering::SeqCst);
                (timer.callback)();
            }
            self.shared.now.store(target, Ordering::SeqCst);
        }

        /// A turn starts and ends: the clock stops first, then the idle edge starts it again.
        fn turn(&self, duration_ms: u64) {
            self.shared.idle.store(false, Ordering::SeqCst);
            self.clock.session_busy();
            self.advance(duration_ms);
            self.shared.idle.store(true, Ordering::SeqCst);
            self.clock.session_idle();
        }

        fn live(&self, run_id: &str) {
            lock(&self.shared.live).push(run_id.to_string());
        }

        fn set_open(&self, run_id: &str, decisions: WorkflowOpenDecisions) {
            lock(&self.shared.open).insert(run_id.to_string(), decisions);
        }

        fn sent(&self) -> Vec<WorkflowBlockedReminder> {
            lock(&self.shared.sent).clone()
        }

        fn ordinals(&self) -> Vec<usize> {
            self.sent()
                .iter()
                .map(|reminder| reminder.ordinal)
                .collect()
        }

        fn labels(&self) -> Vec<String> {
            self.sent()
                .iter()
                .map(|reminder| format!("{}:{}", reminder.run_id, reminder.ordinal))
                .collect()
        }

        fn reads(&self) -> Vec<String> {
            lock(&self.shared.reads).clone()
        }

        fn pending_timers(&self) -> usize {
            lock(&self.shared.timers).len()
        }
    }

    // tests/workflow-blocked-reminder-clock.test.ts, every case.
    #[test]
    fn no_live_run_schedules_nothing_on_the_idle_edge() {
        let h = harness();
        h.clock.session_idle();
        assert_eq!(h.pending_timers(), 0);
        h.advance(2 * 60 * MIN);
        assert!(h.sent().is_empty());
        assert!(h.reads().is_empty());
    }

    #[test]
    fn fifteen_idle_minutes_with_an_open_decision_send_exactly_one_reminder() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("q1")], vec![hole("hole#1")]));
        h.clock.session_idle();

        h.advance(FIRST - 1);
        assert!(h.sent().is_empty());
        // No snapshot is read before the time is up: the clock does not poll.
        assert!(h.reads().is_empty());

        h.advance(1);
        let sent = h.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(
            (
                sent[0].run_id.as_str(),
                sent[0].ordinal,
                sent[0].total,
                sent[0].now
            ),
            ("run-a", 1, 2, FIRST as i64)
        );
        assert_eq!(sent[0].open.questions[0].qid, "q1");
        assert_eq!(sent[0].open.holes[0].site_id, "hole#1");
    }

    #[test]
    fn nothing_open_when_due_sends_nothing_and_keeps_the_count() {
        let h = harness();
        h.live("run-a");
        h.clock.session_idle();
        h.advance(FIRST);
        assert_eq!(h.reads(), ["run-a"]);
        assert!(h.sent().is_empty());

        h.set_open("run-a", open(vec![question("q1")], Vec::new()));
        h.turn(0);
        h.advance(FIRST);
        assert_eq!(h.ordinals(), [1]);
    }

    #[test]
    fn idle_time_is_measured_and_any_turn_resets_it() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("q1")], Vec::new()));
        h.clock.session_idle();

        h.advance(FIRST - MIN);
        h.turn(40 * MIN);
        assert!(h.sent().is_empty());

        h.advance(FIRST - 1);
        assert!(h.sent().is_empty());
        h.advance(1);
        assert_eq!(h.sent().len(), 1);
    }

    #[test]
    fn the_second_comes_thirty_idle_minutes_after_the_first_turn_and_then_none() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("q1")], Vec::new()));
        h.clock.session_idle();
        h.advance(FIRST);
        assert_eq!(h.ordinals(), [1]);

        h.turn(MIN);
        h.advance(SECOND - 1);
        assert_eq!(h.sent().len(), 1);
        h.advance(1);
        assert_eq!(h.ordinals(), [1, 2]);

        h.turn(MIN);
        h.advance(24 * 60 * MIN);
        assert_eq!(h.sent().len(), 2);
        // With both used up not even a timer is scheduled.
        assert_eq!(h.pending_timers(), 0);
    }

    #[test]
    fn a_turn_woken_by_another_notification_does_not_reset_the_count() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("q1")], Vec::new()));
        h.clock.session_idle();
        h.advance(FIRST);
        h.turn(0);
        h.advance(SECOND);
        assert_eq!(h.sent().len(), 2);

        for _ in 0..5 {
            h.turn(MIN);
            h.advance(SECOND);
        }
        assert_eq!(h.sent().len(), 2);
    }

    #[test]
    fn the_user_speaking_gives_every_run_a_fresh_pair() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("q1")], Vec::new()));
        h.clock.session_idle();
        h.advance(FIRST);
        h.turn(0);
        h.advance(SECOND);
        assert_eq!(h.sent().len(), 2);

        h.clock.user_spoke();
        h.turn(MIN);
        h.advance(FIRST);
        assert_eq!(h.ordinals(), [1, 2, 1]);
    }

    #[test]
    fn an_open_set_change_gives_only_that_run_a_fresh_pair() {
        let h = harness();
        h.live("run-a");
        h.live("run-b");
        h.set_open(
            "run-a",
            open(vec![question("a1"), question("a2")], Vec::new()),
        );
        h.set_open("run-b", open(Vec::new(), vec![hole("hole#b")]));
        h.clock.session_idle();
        h.advance(FIRST);
        h.turn(0);
        h.advance(SECOND);
        assert_eq!(h.labels(), ["run-a:1", "run-b:1", "run-a:2", "run-b:2"]);

        h.shared.idle.store(false, Ordering::SeqCst);
        h.clock.session_busy();
        h.set_open("run-a", open(vec![question("a2")], Vec::new()));
        h.clock.open_set_changed("run-a");
        h.shared.idle.store(true, Ordering::SeqCst);
        h.clock.session_idle();

        h.advance(FIRST);
        assert_eq!(h.labels()[4..], ["run-a:1"]);
    }

    #[test]
    fn an_open_set_change_while_idle_restarts_the_idle_clock() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("q1")], Vec::new()));
        h.clock.session_idle();
        h.advance(FIRST);
        h.turn(0);
        h.advance(SECOND);
        assert_eq!(h.sent().len(), 2);
        h.turn(0);

        h.advance(180 * MIN);
        h.clock.open_set_changed("run-a");
        h.advance(FIRST - 1);
        assert_eq!(h.sent().len(), 2);
        h.advance(1);
        assert_eq!(h.ordinals(), [1, 2, 1]);
    }

    #[test]
    fn counts_are_per_run_and_each_run_follows_its_own_delay() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("a1")], Vec::new()));
        h.clock.session_idle();
        h.advance(FIRST);
        assert_eq!(h.labels(), ["run-a:1"]);

        h.shared.idle.store(false, Ordering::SeqCst);
        h.clock.session_busy();
        h.live("run-b");
        h.set_open("run-b", open(Vec::new(), vec![hole("hole#b")]));
        h.clock.open_set_changed("run-b");
        h.shared.idle.store(true, Ordering::SeqCst);
        h.clock.session_idle();

        h.advance(FIRST);
        assert_eq!(h.labels()[1..], ["run-b:1"]);
    }

    #[test]
    fn a_session_that_is_not_idle_when_due_neither_reads_nor_sends() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("q1")], Vec::new()));
        h.clock.session_idle();
        h.shared.idle.store(false, Ordering::SeqCst);
        h.advance(FIRST);
        assert!(h.reads().is_empty());
        assert!(h.sent().is_empty());
    }

    /// A host whose only timer is fired by hand, and whose reads can call back into the clock.
    fn manual_host(
        read_open: impl Fn(
            &str,
        )
            -> Result<Option<WorkflowOpenDecisions>, WorkflowBlockedReminderReadError>
        + Send
        + Sync
        + 'static,
        live: Vec<String>,
        now: Arc<AtomicI64>,
        fire: Arc<Mutex<Option<WorkflowBlockedReminderTimerCallback>>>,
        sent: Arc<Mutex<Vec<WorkflowBlockedReminder>>>,
    ) -> WorkflowBlockedReminderHost {
        WorkflowBlockedReminderHost {
            is_idle: Box::new(|| true),
            live_run_ids: Box::new(move || live.clone()),
            now: Some(Box::new(move || now.load(Ordering::SeqCst))),
            read_open: Box::new(read_open),
            remind: Box::new(move |reminder| lock(&sent).push(reminder)),
            on_read_error: None,
            set_timer: Some(Box::new(move |callback, _delay_ms| {
                *lock(&fire) = Some(callback);
                Box::new(|| {})
            })),
        }
    }

    #[test]
    fn a_turn_during_the_snapshot_read_voids_this_due_time() {
        let now = Arc::new(AtomicI64::new(0));
        let fire = Arc::new(Mutex::new(None));
        let sent = Arc::new(Mutex::new(Vec::new()));
        // The read is where the turn comes in: it marks the session busy before it answers.
        let clock_slot: Arc<OnceLock<Weak<ClockInner>>> = Arc::new(OnceLock::new());
        let slot = Arc::clone(&clock_slot);
        let host = manual_host(
            move |_run_id| {
                if let Some(inner) = slot.get().and_then(Weak::upgrade) {
                    inner.state().idle_since = None;
                    inner.disarm();
                }
                Ok(Some(open(vec![question("q1")], Vec::new())))
            },
            vec!["run-a".to_string()],
            Arc::clone(&now),
            Arc::clone(&fire),
            Arc::clone(&sent),
        );
        let clock =
            WorkflowBlockedReminderClock::new(host, None, Arc::new(zc_rt::FakeClock::new(0)));
        clock_slot
            .set(Arc::downgrade(&clock.inner))
            .expect("the slot is set once");
        clock.session_idle();
        now.store(FIRST as i64, Ordering::SeqCst);
        let callback = lock(&fire).take().expect("the idle edge scheduled a timer");
        callback();
        assert!(lock(&sent).is_empty());
    }

    #[test]
    fn a_failing_snapshot_read_skips_only_that_run() {
        let now = Arc::new(AtomicI64::new(FIRST as i64));
        let fire = Arc::new(Mutex::new(None));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let host = manual_host(
            |run_id| {
                if run_id == "run-bad" {
                    return Err("journal closed".into());
                }
                Ok(Some(open(vec![question("q1")], Vec::new())))
            },
            vec!["run-bad".to_string(), "run-ok".to_string()],
            now,
            Arc::clone(&fire),
            Arc::clone(&sent),
        );
        let clock =
            WorkflowBlockedReminderClock::new(host, None, Arc::new(zc_rt::FakeClock::new(0)));
        clock.session_idle();
        let callback = lock(&fire).take().expect("the idle edge scheduled a timer");
        callback();
        let runs: Vec<String> = lock(&sent)
            .iter()
            .map(|reminder| reminder.run_id.clone())
            .collect();
        assert_eq!(runs, ["run-ok"]);
    }

    #[test]
    fn a_run_that_is_no_longer_live_is_skipped_and_its_count_forgotten() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("q1")], Vec::new()));
        h.clock.session_idle();
        h.advance(FIRST);
        assert_eq!(h.sent().len(), 1);

        lock(&h.shared.live).clear();
        h.turn(0);
        h.advance(SECOND);
        assert_eq!(h.sent().len(), 1);

        h.live("run-a");
        h.turn(0);
        h.advance(FIRST);
        assert_eq!(h.ordinals(), [1, 1]);
    }

    #[test]
    fn after_stop_everything_is_silent() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("q1")], Vec::new()));
        h.clock.session_idle();
        h.clock.stop();
        assert_eq!(h.pending_timers(), 0);
        h.advance(FIRST);
        h.clock.session_busy();
        h.clock.session_idle();
        h.advance(FIRST);
        assert!(h.sent().is_empty());
    }

    #[test]
    fn a_repeated_idle_edge_does_not_reset_the_idle_time() {
        let h = harness();
        h.live("run-a");
        h.set_open("run-a", open(vec![question("q1")], Vec::new()));
        h.clock.session_idle();
        h.advance(FIRST - MIN);
        h.clock.session_idle();
        h.advance(MIN);
        assert_eq!(h.sent().len(), 1);
    }

    // The default timer (no host `set_timer`): the clock's timer fires the callback on a thread
    // of its own; the reminder arrives through it.
    #[test]
    fn the_default_timer_reminds_through_the_given_clock() {
        let fake = zc_rt::FakeClock::new(1_000);
        let (sender, receiver) = std::sync::mpsc::channel();
        let sender = Mutex::new(sender);
        let host = WorkflowBlockedReminderHost {
            is_idle: Box::new(|| true),
            live_run_ids: Box::new(|| vec!["run-a".to_string()]),
            now: None,
            read_open: Box::new(|_| Ok(Some(open(vec![question("q1")], Vec::new())))),
            remind: Box::new(move |reminder| {
                let _ = lock(&sender).send(reminder);
            }),
            on_read_error: None,
            set_timer: None,
        };
        let clock = WorkflowBlockedReminderClock::new(host, None, Arc::new(fake.clone()));
        clock.session_idle();
        fake.advance(Duration::from_millis(FIRST));
        let reminder = receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("the reminder arrives");
        assert_eq!((reminder.ordinal, reminder.now), (1, 1_000 + FIRST as i64));
        clock.stop();
    }
}
