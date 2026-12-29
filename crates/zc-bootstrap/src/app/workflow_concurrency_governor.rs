//! Port of `apps/zcode-cli/packages/bootstrap/src/app/workflow-concurrency-governor.ts` (468 lines).
//!
//! NOTHING IN THE PROGRAM CALLS THIS FILE: line 560 of create-app.ts is not ported.
//!
//! The governor of the workflows' concurrency: ONE for the process, with one bucket for each
//! `provider/model`, because all runs and the main agent share one quota of the provider. The gate
//! stands before EACH ATTEMPT of a model request: the ticket is the sink of that attempt's status
//! events, and no place is held while a retry sleeps. This is the only file that meets a clock and
//! a timer: the controller (`zc_dwf::engine::concurrency`) is handed the time.
//!
//! The clock and the timer are the two functions of the original's options, not an
//! `Arc<dyn Clock>`: a delay is a number that can hold a fraction, and the end of a timer and its
//! firing are what the rows record. `clock_functions` makes the two from a `Clock`.
//!
//! THE LOCK. The original has one thread, the port has one lock (`mod state`). Under it stand the
//! controllers' signals, the counts, the queues and the grants. Behind it, in this order: the
//! changes, told by one thread at a time; the old timer's end; the new timer; the wakes. The
//! admissions are made in the order of the turns; the wakes of one call go first to the waiters
//! and last to the caller itself. ONE FUNCTION THAT WAS HANDED IN IS CALLED UNDER THE LOCK, `now`,
//! an exception to docs/PORTING.md: read outside, two threads could hand a controller a time that
//! runs backwards. It is read first, and only by a call that hands a time to a controller.
//!
//! RECORDED DEVIATIONS, each with its row where there is one:
//! - NO TIMER OF ZERO. Where a cooldown is over and waiters still wait, the original sets a timer
//!   of zero at every drain (its lines 324 to 335), which fires at once, admits nobody and sets the
//!   next. The port sets none while an attempt is in flight, whose end drains, and one for the
//!   moment of the controller's idle reset where none is. The waiters are admitted as in the
//!   original; the number of timers differs ("a second waiter sets the timer anew").
//! - A waiter that leaves by its cancel drains. The original's only tells the controller and sets
//!   the timer anew (its lines 369 to 379): where that signal makes the idle reset, the cooldown
//!   is gone, no timer is set and the other waiters stand at an open gate until the next call. No
//!   row; the original's side is read, not probed.
//! - A change made inside a listener is told behind the one that is being told, in the order in
//!   which they were made; the original tells it at once, inside ("a listener that sets a bound").
//! - An unsubscribe removes its own listener alone; the original's, called again, removes a later
//!   one of the same run ("an old unsubscribe called again"). One `Arc` subscribed twice for a run
//!   stands once, and either handle removes it.
//! - A listener that panics leaves no run counted as in flight ("a listener that throws"). The
//!   panic goes to the caller whose thread told the change, and the next call tells the rest.
//! - A refusal by a cancel is always `Cancelled` with the token's reason; the original makes an
//!   error of its own where the reason is none ("by a text").
//! - A ticket dropped unsettled releases itself; the original would leak its place. No row.
//! - A delay that is no finite number sets no timer in the process's governor. No row: what the
//!   engine's own timer does with it was not probed.
//!
//! WHAT A LISTENER MUST KNOW. It may run once more behind its unsubscribe, where another thread had
//! already taken a change for it. One that never returns holds back every change behind it, while
//! the grants that other threads make are still woken.
//!
//! THE PROCESS'S TIMER hands each firing to a thread of its own, made through the registry as
//! `workflow-concurrency-cooldown`: two firings can run side by side under that name, and a
//! listener that never returns keeps its firing's thread until the registry's shutdown gives up on
//! it.
//!
//! Rows: lanes/t23/workflow_concurrency_governor_probe.out, 90 of 90 pass; they
//! go in at `try_ticket` and `enter`. `mod threads` of the tests forces two threads at the lock and
//! goes in at the public `admit`. NOT TESTED: the public `try_admit`; a timer that fires before its
//! end is stored, or that is set late; the process's governor with its default from this machine,
//! its timer and its thread, beyond the test of `clock_functions`.

use std::cell::Cell;
use std::sync::{Arc, Mutex, OnceLock};

use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::model::{
    ModelNetworkStatusEvent, ModelRequestAdmission, ModelRequestAdmissionTicket,
    ModelRequestTarget, ModelRetryReason, ModelStatusSink,
};
use zc_dwf::engine::concurrency::{ConcurrencyControllerSnapshot, ConcurrencyThrottleReason};
use zc_dwf::engine::types::ConcurrencyChange;
use zc_rt::registry::Registry;
use zc_rt::{CancelGuard, CancelReason, CancelToken, Clock, SystemClock};

use super::workflow_default_concurrency::resolve_workflow_default_concurrency;

/// The time in milliseconds. IT IS CALLED UNDER THE GOVERNOR'S LOCK: IT MUST NOT BLOCK AND MUST
/// NOT CALL THE GOVERNOR.
pub type WorkflowConcurrencyNow = Arc<dyn Fn() -> i64 + Send + Sync>;
/// What a timer runs when it fires.
pub type WorkflowConcurrencyTimerTask = Box<dyn FnOnce() + Send>;
/// Ends a timer that has not fired.
pub type WorkflowConcurrencyTimerEnd = Box<dyn FnOnce() + Send>;
/// Sets a timer of a delay in milliseconds, which can hold a fraction.
pub type WorkflowConcurrencySchedule =
    Arc<dyn Fn(WorkflowConcurrencyTimerTask, f64) -> WorkflowConcurrencyTimerEnd + Send + Sync>;
/// Told of each change of a cap that concerns its run.
pub type WorkflowConcurrencyListener = Arc<dyn Fn(&ConcurrencyChange) + Send + Sync>;
/// Ends one subscription; a second call does nothing.
pub type WorkflowConcurrencyUnsubscribe = Box<dyn Fn() + Send + Sync>;

/// Tells a waiter that its answer is there.
type Wake = Box<dyn FnOnce() + Send>;

/// The key of a provider's quota (`workflowConcurrencyKey`).
pub fn workflow_concurrency_key(model: &ModelRequestTarget) -> String {
    format!("{}/{}", model.provider_id, model.model_id)
}

/// The narrow port that the driver sees (`WorkflowConcurrencyPort`), not the whole governor.
pub trait WorkflowConcurrencyPort: Send + Sync {
    /// The fast path: a ticket where the gate is open AND NOBODY WAITS, else `None`. A run with
    /// many requests would pass the queues of the others otherwise.
    fn try_admit(&self, run_id: &str, key: &str) -> Option<Box<dyn ModelRequestAdmissionTicket>>;
    /// Waits, the runs in turn, until a place is free and no cooldown runs. A cancel leaves the
    /// queue and answers `Cancelled` with the token's own reason.
    fn admit(
        &self,
        run_id: &str,
        key: &str,
        cancel: &CancelToken,
    ) -> Result<Box<dyn ModelRequestAdmissionTicket>, PortError>;
    /// Hears the changes of each key on which the run has a request in flight or waiting.
    fn subscribe(
        &self,
        run_id: &str,
        listener: WorkflowConcurrencyListener,
    ) -> WorkflowConcurrencyUnsubscribe;
    /// The run's own bound: it raises the growth limit of the keys that the run used. NOTHING
    /// CHECKS THE NUMBER, as in the original.
    fn set_run_bound(&self, run_id: &str, bound: f64);
    /// Takes the run's bound away.
    fn clear_run_bound(&self, run_id: &str);
}

/// `WorkflowConcurrencyGovernorOptions`.
#[derive(Clone)]
pub struct WorkflowConcurrencyGovernorOptions {
    /// The first cap of a bucket and where an idle reset leads back to; the cap grows by itself to
    /// twice this number.
    pub default_concurrency: i64,
    /// The clock.
    pub now: WorkflowConcurrencyNow,
    /// The timer that wakes the waiters at the end of a cooldown.
    pub schedule: WorkflowConcurrencySchedule,
}

/// The governor. A clone is another handle to the same one.
#[derive(Clone)]
pub struct WorkflowConcurrencyGovernor {
    shared: Arc<state::Shared>,
    observer: Arc<Observer>,
}

/// `createWorkflowConcurrencyGovernor`.
pub fn create_workflow_concurrency_governor(
    options: WorkflowConcurrencyGovernorOptions,
) -> WorkflowConcurrencyGovernor {
    let shared = Arc::new(state::Shared::new(options));
    let observer = Arc::new(Observer {
        shared: shared.clone(),
    });
    WorkflowConcurrencyGovernor { shared, observer }
}

/// The one governor of the process (`getWorkflowConcurrencyGovernor`). Its default is computed
/// once, from this machine; one that does not tell its parallelism counts as one processor, which
/// gives the floor of the default.
pub fn get_workflow_concurrency_governor() -> &'static WorkflowConcurrencyGovernor {
    static GOVERNOR: OnceLock<WorkflowConcurrencyGovernor> = OnceLock::new();
    GOVERNOR.get_or_init(|| {
        let parallelism = std::thread::available_parallelism().map_or(1, |count| count.get());
        let (now, timers) = clock_functions(Arc::new(SystemClock::new()));
        create_workflow_concurrency_governor(WorkflowConcurrencyGovernorOptions {
            default_concurrency: resolve_workflow_default_concurrency(
                i64::try_from(parallelism).unwrap_or(i64::MAX),
            ),
            now,
            schedule: Arc::new(move |task, delay_ms| {
                timers(Box::new(move || run_on_a_thread(task)), delay_ms)
            }),
        })
    })
}

/// Runs the task of a timer that has fired on a thread of its own: a drain calls listeners, which
/// may block, and the clock's one thread must not. Where the system refuses the thread, the task
/// runs here, so that no waiter is stranded.
fn run_on_a_thread(task: WorkflowConcurrencyTimerTask) {
    let task = Arc::new(Mutex::new(Some(task)));
    let run = |task: &Mutex<Option<WorkflowConcurrencyTimerTask>>| {
        let task = task.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(task) = task {
            task();
        }
    };
    let handed = task.clone();
    let thread = Registry::global().try_spawn("workflow-concurrency-cooldown", move || {
        run(&handed);
    });
    if thread.is_err() {
        run(&task);
    }
}

/// The two functions of the options from a `Clock`. A fraction of a millisecond is rounded up, a
/// delay below zero is none, and a delay that is no finite number sets no timer.
fn clock_functions(clock: Arc<dyn Clock>) -> (WorkflowConcurrencyNow, WorkflowConcurrencySchedule) {
    let timers = clock.clone();
    (
        Arc::new(move || clock.wall_ms()),
        Arc::new(move |task, delay_ms| {
            let standing = delay_ms.is_finite().then(|| {
                // `as` takes a number below zero as zero.
                let whole = std::time::Duration::from_millis(delay_ms.ceil() as u64);
                timers.schedule(whole, task)
            });
            // The drop of what stands ends the timer.
            Box::new(move || drop(standing))
        }),
    )
}

/// The one lock and all that stands under it.
mod state {
    use std::collections::{HashMap, VecDeque};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard};

    use zc_adapters::model::workflow_model_failure_policy::{
        WorkflowModelFailurePolicy, resolve_workflow_model_failure_policy,
    };
    use zc_contracts::model::{ModelErrorCode, ModelFailureReason, ModelRequestFailedStatusEvent};
    use zc_dwf::engine::concurrency::{ConcurrencyController, ConcurrencyThrottleReason};
    use zc_dwf::engine::types::ConcurrencyChange;
    use zc_rt::CancelReason;

    use super::super::workflow_default_concurrency::WORKFLOW_CONCURRENCY_AUTO_GROWTH_FACTOR;
    use super::{
        Wake, WorkflowConcurrencyGovernorOptions, WorkflowConcurrencyListener,
        WorkflowConcurrencyTimerEnd,
    };

    /// What all handles of one governor share.
    pub(super) struct Shared {
        options: WorkflowConcurrencyGovernorOptions,
        state: Mutex<State>,
    }

    /// Everything that changes.
    #[derive(Default)]
    pub(super) struct State {
        default_concurrency: i64,
        /// In the order of their making and never removed: an index names a bucket for good.
        pub(super) buckets: Vec<Bucket>,
        /// The listeners by run, the runs in the order of their first subscription.
        listeners: Vec<(String, Vec<WorkflowConcurrencyListener>)>,
        /// What the listeners have not heard yet, in the order in which it was made.
        changes: VecDeque<Told>,
        /// Whether a thread tells the changes now.
        delivering: bool,
        /// The bounds that runs gave themselves.
        bounds: HashMap<String, f64>,
        /// The answers that no waiter has taken yet, by the waiter's id.
        pub(super) answers: HashMap<u64, Result<Grant, CancelReason>>,
        next_waiter: u64,
    }

    /// One change for one listener; its run says where the listener must still stand.
    struct Told {
        run_id: String,
        listener: WorkflowConcurrencyListener,
        change: ConcurrencyChange,
    }

    /// One provider's quota.
    pub(super) struct Bucket {
        key: String,
        pub(super) controller: ConcurrencyController,
        /// The admitted and unsettled attempts of each run.
        in_flight: HashMap<String, i64>,
        /// The waiters by run, so that a run with many cannot starve a later one with few. A run
        /// stands here only while it has a waiter, behind those that stood before it.
        queues: Vec<(String, VecDeque<Waiter>)>,
        /// Whose turn was last.
        last_granted: Option<String>,
        /// The runs that asked for admission here, the main agent apart: their bounds alone count
        /// for this key.
        runs: Vec<String>,
        /// Counts the timers of this key: a timer that fires late finds a newer number.
        timer: u64,
        /// Ends the timer that stands.
        timer_end: Option<WorkflowConcurrencyTimerEnd>,
    }

    pub(super) struct Waiter {
        id: u64,
        pub(super) wake: Wake,
    }

    impl Bucket {
        fn new(key: &str, default_concurrency: i64) -> Self {
            let limit = WORKFLOW_CONCURRENCY_AUTO_GROWTH_FACTOR.saturating_mul(default_concurrency);
            Bucket {
                key: key.to_string(),
                controller: ConcurrencyController::new(
                    key.to_string(),
                    default_concurrency,
                    Some(limit),
                ),
                in_flight: HashMap::new(),
                queues: Vec::new(),
                last_granted: None,
                runs: Vec::new(),
                timer: 0,
                timer_end: None,
            }
        }

        pub(super) fn waiting(&self) -> i64 {
            let count: usize = self.queues.iter().map(|(_, queue)| queue.len()).sum();
            count as i64
        }

        /// The waiter whose turn it is: the first of the run behind the one that was last.
        fn next_waiter(&mut self) -> Option<(String, Waiter)> {
            if self.queues.is_empty() {
                return None;
            }
            let last = self.last_granted.as_ref();
            let last = self.queues.iter().position(|(run, _)| Some(run) == last);
            let turn = last.map_or(0, |last| (last + 1) % self.queues.len());
            let (run_id, queue) = &mut self.queues[turn];
            let next = queue.pop_front().map(|waiter| (run_id.clone(), waiter));
            if queue.is_empty() {
                self.queues.remove(turn);
            }
            next
        }

        /// Takes a waiter out of its queue, `None` where it does not wait any more.
        fn withdraw(&mut self, id: u64) -> Option<Waiter> {
            let place = |queue: &VecDeque<Waiter>| queue.iter().position(|waiter| waiter.id == id);
            let run = self
                .queues
                .iter()
                .position(|(_, queue)| place(queue).is_some())?;
            let queue = &mut self.queues[run].1;
            let waiter = place(queue).and_then(|index| queue.remove(index));
            if queue.is_empty() {
                self.queues.remove(run);
            }
            waiter
        }
    }

    /// What a call owes behind the lock: the old timer's end, the new timer, the wakes. ITS DROP
    /// PAYS IT, so that a listener that panics strands no waiter.
    pub(super) struct After {
        shared: Arc<Shared>,
        ended: Option<WorkflowConcurrencyTimerEnd>,
        timer: Option<Timer>,
        wakes: Vec<Wake>,
    }

    /// A timer to set, with its number among the bucket's.
    struct Timer {
        bucket: usize,
        number: u64,
        delay_ms: f64,
    }

    impl Drop for After {
        fn drop(&mut self) {
            if let Some(end) = self.ended.take() {
                end();
            }
            if let Some(timer) = self.timer.take() {
                self.shared.set_timer(timer);
            }
            for wake in self.wakes.drain(..) {
                wake();
            }
        }
    }

    impl Shared {
        /// Sets a timer. Where another call has armed the bucket anew meanwhile, this one is ended
        /// by its own setter.
        fn set_timer(self: &Arc<Self>, timer: Timer) {
            let Timer {
                bucket,
                number,
                delay_ms,
            } = timer;
            let shared = Arc::downgrade(self);
            let fire = Box::new(move || {
                if let Some(shared) = shared.upgrade() {
                    shared.cooldown_over(bucket, number);
                }
            });
            let end = (self.options.schedule)(fire, delay_ms);
            let mut state = self.lock();
            if state.buckets[bucket].timer == number {
                state.buckets[bucket].timer_end = Some(end);
                return;
            }
            drop(state);
            end();
        }

        /// A timer has fired: it drains, unless a newer one took its place.
        fn cooldown_over(self: &Arc<Self>, bucket: usize, number: u64) {
            // The end of a timer that has fired is dropped behind the lock and not called.
            let _fired = self.call(Shared::now, |state, now, after| {
                if state.buckets[bucket].timer != number {
                    return None;
                }
                let fired = state.buckets[bucket].timer_end.take();
                state.drain(bucket, now, after);
                fired
            });
        }

        fn after(self: &Arc<Self>) -> After {
            After {
                shared: self.clone(),
                ended: None,
                timer: None,
                wakes: Vec::new(),
            }
        }

        pub(super) fn new(options: WorkflowConcurrencyGovernorOptions) -> Self {
            let state = State {
                default_concurrency: options.default_concurrency,
                ..State::default()
            };
            Shared {
                options,
                state: Mutex::new(state),
            }
        }

        fn lock(&self) -> MutexGuard<'_, State> {
            self.state.lock().unwrap_or_else(|p| p.into_inner())
        }

        /// The time, for a call that hands one to a controller.
        pub(super) fn now(&self) -> i64 {
            (self.options.now)()
        }

        /// No time: the call asks no clock.
        pub(super) fn no_time(&self) {}

        /// THE ONE FUNCTION IN WHICH A CALL WORKS UNDER THE LOCK. `time` is read first, before any
        /// change of the state: two threads would hand a controller a time that runs backwards
        /// otherwise. No other function that was handed in is called here.
        pub(super) fn locked<N, T>(
            self: &Arc<Self>,
            time: fn(&Shared) -> N,
            work: impl FnOnce(&mut State, N, &mut After) -> T,
        ) -> (T, After) {
            let mut after = self.after();
            let mut state = self.lock();
            let now = time(self);
            let answer = work(&mut state, now, &mut after);
            drop(state);
            (answer, after)
        }

        /// A whole call: its locked part, then what it owes.
        pub(super) fn call<N, T>(
            self: &Arc<Self>,
            time: fn(&Shared) -> N,
            work: impl FnOnce(&mut State, N, &mut After) -> T,
        ) -> T {
            let (answer, after) = self.locked(time, work);
            after.finish();
            answer
        }

        /// Tells the changes, ONE THREAD AT A TIME AND WITHOUT THE LOCK, in the order in which
        /// they were made. A call that finds a deliverer, also a call of a listener itself, leaves
        /// its changes to that one and returns.
        fn deliver(&self) {
            {
                let mut state = self.lock();
                if state.delivering || state.changes.is_empty() {
                    return;
                }
                state.delivering = true;
            }
            let mut deliverer = Deliverer {
                shared: self,
                over: false,
            };
            loop {
                let mut state = self.lock();
                let Some(told) = state.changes.pop_front() else {
                    // Under the lock that finds the queue empty, so that no change is left behind.
                    state.delivering = false;
                    deliverer.over = true;
                    return;
                };
                let stands = state.listens(&told);
                drop(state);
                if stands {
                    (told.listener)(&told.change);
                }
            }
        }
    }

    impl After {
        /// Tells the changes, unless the thread is panicking (the next call then tells them), and
        /// pays the rest by its drop.
        pub(super) fn finish(self) {
            if !std::thread::panicking() {
                self.shared.deliver();
            }
        }
    }

    /// Gives the deliverer's mark back where a listener panics.
    struct Deliverer<'a> {
        shared: &'a Shared,
        over: bool,
    }

    impl Drop for Deliverer<'_> {
        fn drop(&mut self) {
            if !self.over {
                self.shared.lock().delivering = false;
            }
        }
    }

    /// Knows a listener by the address of its `Arc` without keeping it; while this stands, no other
    /// listener gets that address.
    pub(super) type ListenerId = std::sync::Weak<dyn Fn(&ConcurrencyChange) + Send + Sync>;

    fn is(listener: &WorkflowConcurrencyListener, id: *const ()) -> bool {
        Arc::as_ptr(listener).cast::<()>() == id
    }

    impl State {
        fn listens(&self, told: &Told) -> bool {
            let id = Arc::as_ptr(&told.listener).cast::<()>();
            let mut runs = self.listeners.iter();
            runs.any(|(run, heard)| *run == told.run_id && heard.iter().any(|one| is(one, id)))
        }

        /// The same `Arc` stands once for a run, as in the original's set.
        pub(super) fn subscribe(&mut self, run_id: &str, listener: WorkflowConcurrencyListener) {
            let id = Arc::as_ptr(&listener).cast::<()>();
            match self.listeners.iter_mut().find(|(run, _)| run == run_id) {
                Some((_, heard)) if heard.iter().any(|one| is(one, id)) => {}
                Some((_, heard)) => heard.push(listener),
                None => self.listeners.push((run_id.to_string(), vec![listener])),
            }
        }

        /// The listener goes out with the answer, so that it is not dropped under the lock.
        pub(super) fn unsubscribe(
            &mut self,
            run_id: &str,
            id: &ListenerId,
        ) -> Option<WorkflowConcurrencyListener> {
            let id = id.as_ptr().cast::<()>();
            let run = self.listeners.iter().position(|(run, _)| run == run_id)?;
            let heard = &mut self.listeners[run].1;
            let gone = heard.iter().position(|one| is(one, id));
            let gone = gone.map(|index| heard.remove(index));
            if heard.is_empty() {
                self.listeners.remove(run);
            }
            gone
        }

        /// Gives a waiter its wake BEHIND the drain of its own call. Where that drain admitted it,
        /// it is woken last: the original's caller hears of its own ticket only when its call has
        /// returned, behind the waiters that the call admitted.
        pub(super) fn wake_last(&mut self, place: (usize, u64), wake: Wake, after: &mut After) {
            let queues = self.buckets[place.0].queues.iter_mut();
            let mut waiters = queues.flat_map(|(_, queue)| queue);
            match waiters.find(|waiter| waiter.id == place.1) {
                Some(waiter) => waiter.wake = wake,
                None => after.wakes.push(wake),
            }
        }

        /// Made at the first use; no run's coming or going resets it.
        pub(super) fn bucket_for(&mut self, key: &str) -> usize {
            if let Some(index) = self.buckets.iter().position(|bucket| bucket.key == key) {
                return index;
            }
            self.buckets
                .push(Bucket::new(key, self.default_concurrency));
            self.buckets.len() - 1
        }

        /// Puts the changes of a bucket into the queue for the runs that they concern.
        /// THE RECEIVERS ARE FIXED HERE: the runs with an attempt in flight or waiting now.
        pub(super) fn tell(&mut self, bucket: usize, changes: Vec<ConcurrencyChange>) {
            self.tell_runs(bucket, changes, false);
        }

        /// The bucket of a key for a run that asks for admission there: from its first time on, the
        /// run's bound counts for the key.
        pub(super) fn bucket_of_run(&mut self, key: &str, run_id: &str, now: i64) -> usize {
            let bucket = self.bucket_for(key);
            let runs = &mut self.buckets[bucket].runs;
            if !runs.iter().any(|run| run == run_id) {
                runs.push(run_id.to_string());
                if self.bounds.contains_key(run_id) {
                    self.refresh_growth_limit(bucket, now);
                }
            }
            bucket
        }

        /// A run's own bound, for each key that it used. IT WAKES NOBODY, as in the original: the
        /// waiters are admitted at the next end of an attempt.
        pub(super) fn set_bound(&mut self, run_id: &str, bound: f64, now: i64) {
            self.bounds.insert(run_id.to_string(), bound);
            for bucket in 0..self.buckets.len() {
                if self.buckets[bucket].runs.iter().any(|run| run == run_id) {
                    self.refresh_growth_limit(bucket, now);
                }
            }
        }

        pub(super) fn clear_bound(&mut self, run_id: &str, now: i64) {
            self.bounds.remove(run_id);
            for bucket in 0..self.buckets.len() {
                let runs = &mut self.buckets[bucket].runs;
                if let Some(index) = runs.iter().position(|run| run == run_id) {
                    runs.remove(index);
                    self.refresh_growth_limit(bucket, now);
                }
            }
        }

        /// The growth limit is the larger one of twice the default and the largest bound of the
        /// runs that used the key, and the cap jumps to that bound at once where the controller
        /// lets it. THE CHANGES ALSO GO TO THOSE RUNS: the one that raised its bound has often
        /// nothing in flight at that moment. A bound that is no number is compared as the original
        /// compares it: it hides a later one while it is the first.
        fn refresh_growth_limit(&mut self, bucket: usize, now: i64) {
            let used = &mut self.buckets[bucket];
            let mut largest = None;
            for bound in used.runs.iter().filter_map(|run| self.bounds.get(run)) {
                if largest.is_none_or(|largest| *bound > largest) {
                    largest = Some(*bound);
                }
            }
            let default = self.default_concurrency;
            let base = WORKFLOW_CONCURRENCY_AUTO_GROWTH_FACTOR.saturating_mul(default) as f64;
            let limit = match largest {
                Some(bound) if bound.is_nan() || bound > base => bound,
                _ => base,
            };
            let mut changes = Vec::new();
            if limit != used.controller.snapshot().growth_limit {
                changes = used.controller.set_growth_limit(now, limit);
            }
            if let Some(bound) = largest {
                changes.extend(used.controller.seed(now, bound));
            }
            self.tell_runs(bucket, changes, true);
        }

        fn tell_runs(&mut self, bucket: usize, changes: Vec<ConcurrencyChange>, registered: bool) {
            let used = &self.buckets[bucket];
            for (run_id, heard) in &self.listeners {
                let engaged = used.in_flight.contains_key(run_id)
                    || used.queues.iter().any(|(run, _)| run == run_id)
                    || registered && used.runs.contains(run_id);
                if !engaged {
                    continue;
                }
                for change in &changes {
                    self.changes.extend(heard.iter().map(|listener| Told {
                        run_id: run_id.clone(),
                        listener: listener.clone(),
                        change: change.clone(),
                    }));
                }
            }
        }

        /// Admits one attempt.
        pub(super) fn grant(&mut self, bucket: usize, run_id: &str, now: i64) -> Grant {
            let changes = self.buckets[bucket].controller.observe(now);
            self.tell(bucket, changes);
            let used = &mut self.buckets[bucket];
            let epoch = used.controller.admitted(now);
            *used.in_flight.entry(run_id.to_string()).or_insert(0) += 1;
            used.last_granted = Some(run_id.to_string());
            Grant {
                bucket,
                run_id: run_id.to_string(),
                epoch,
                settled: AtomicBool::new(false),
            }
        }

        /// Ends an attempt, once: the controller's signal, THEN THE RECEIVERS OF ITS CHANGES, then
        /// the count (the run whose only attempt made the change must still hear it), then the
        /// waiters.
        pub(super) fn settle(&mut self, grant: &Grant, end: End, now: i64, after: &mut After) {
            if grant.settled.swap(true, Ordering::SeqCst) {
                return;
            }
            let controller = &mut self.buckets[grant.bucket].controller;
            let changes = match end {
                End::Succeeded => controller.succeeded(now, grant.epoch),
                End::Throttled(reason, retry_after_ms) => {
                    controller.throttled(now, grant.epoch, reason, retry_after_ms)
                }
                End::FailedTransient => controller.failed_transient(now),
                End::Ended => controller.ended(now),
            };
            self.tell(grant.bucket, changes);
            let in_flight = &mut self.buckets[grant.bucket].in_flight;
            if let Some(count) = in_flight.get_mut(&grant.run_id) {
                *count -= 1;
                if *count == 0 {
                    in_flight.remove(&grant.run_id);
                }
            }
            self.drain(grant.bucket, now, after);
        }

        /// Admits as many waiters as the gate lets through, the runs in turn, and sets the timer
        /// where a cooldown keeps the rest.
        pub(super) fn drain(&mut self, bucket: usize, now: i64, after: &mut After) {
            let changes = self.buckets[bucket].controller.observe(now);
            self.tell(bucket, changes);
            loop {
                self.count_waiters(bucket, now);
                let used = &mut self.buckets[bucket];
                if !used.controller.can_admit(now) {
                    break;
                }
                let Some((run_id, waiter)) = used.next_waiter() else {
                    break;
                };
                let grant = self.grant(bucket, &run_id, now);
                self.answers.insert(waiter.id, Ok(grant));
                after.wakes.push(waiter.wake);
            }
            self.count_waiters(bucket, now);
            self.arm(bucket, now, after);
        }

        fn count_waiters(&mut self, bucket: usize, now: i64) {
            let used = &mut self.buckets[bucket];
            let waiting = used.waiting();
            let changes = used.controller.waiters(now, waiting);
            self.tell(bucket, changes);
        }

        /// Ends the timer of a bucket and sets it anew where someone waits for a cooldown's end.
        /// The controller keeps a cooldown that is over until its idle reset. Behind that end an
        /// attempt in flight drains when it ends, and no timer is set; where none is in flight,
        /// one timer waits for the idle reset. NO DELAY OF ZERO IS EVER SET: it would fire, admit
        /// nobody and be set again at once.
        fn arm(&mut self, bucket: usize, now: i64, after: &mut After) {
            let used = &mut self.buckets[bucket];
            used.timer += 1;
            after.ended = used.timer_end.take();
            if used.waiting() == 0 {
                return;
            }
            let held = used.controller.snapshot();
            let Some(until) = held.cooldown_until else {
                return;
            };
            let left = until - now as f64;
            let delay_ms = if left <= 0.0 {
                let Some(last) = held.last_request_at.filter(|_| held.in_flight == 0) else {
                    return;
                };
                // The clock is handed in and may answer any number: no overflow under the lock.
                let reset = last
                    .saturating_add(zc_dwf::engine::concurrency::CONCURRENCY_IDLE_RESET_MS)
                    .saturating_sub(now);
                if reset <= 0 {
                    return;
                }
                reset as f64
            } else {
                // A delay that is no number is handed on, as the original does.
                left
            };
            after.timer = Some(Timer {
                bucket,
                number: used.timer,
                delay_ms,
            });
        }

        /// A new waiter's id.
        pub(super) fn waiter_id(&mut self) -> u64 {
            self.next_waiter += 1;
            self.next_waiter
        }

        /// Puts a waiter behind those of its run.
        pub(super) fn enqueue(&mut self, bucket: usize, run_id: &str, id: u64, wake: Wake) {
            let queues = &mut self.buckets[bucket].queues;
            let waiter = Waiter { id, wake };
            match queues.iter_mut().find(|(run, _)| run == run_id) {
                Some((_, queue)) => queue.push_back(waiter),
                None => queues.push((run_id.to_string(), VecDeque::from([waiter]))),
            }
        }

        /// Refuses a waiter whose token has fired. ONE THAT WAS ADMITTED BEFORE KEEPS ITS TICKET.
        /// It drains, because its signal can make the idle reset that opens the gate for the rest.
        pub(super) fn refuse(
            &mut self,
            (bucket, id): (usize, u64),
            reason: CancelReason,
            now: i64,
            after: &mut After,
        ) {
            if let Some(waiter) = self.buckets[bucket].withdraw(id) {
                self.answers.insert(id, Err(reason));
                after.wakes.push(waiter.wake);
                self.drain(bucket, now, after);
            }
        }

        /// Ends a wait: the answer where one stands, else its place leaves the queue, which drains
        /// as in `refuse`. The waiter goes out with it, so that its wake is not dropped under the
        /// lock.
        pub(super) fn leave(
            &mut self,
            (bucket, id): (usize, u64),
            now: i64,
            after: &mut After,
        ) -> (Option<Result<Grant, CancelReason>>, Option<Waiter>) {
            if let Some(answer) = self.answers.remove(&id) {
                return (Some(answer), None);
            }
            let waiter = self.buckets[bucket].withdraw(id);
            if waiter.is_some() {
                self.drain(bucket, now, after);
            }
            (None, waiter)
        }
    }

    /// An admitted attempt: a plain value, so that none is dropped under the lock with an effect.
    pub(super) struct Grant {
        bucket: usize,
        run_id: String,
        epoch: i64,
        settled: AtomicBool,
    }

    impl Grant {
        pub(super) fn is_settled(&self) -> bool {
            self.settled.load(Ordering::SeqCst)
        }
    }

    /// How an attempt ended, as the controller hears it.
    pub(super) enum End {
        Succeeded,
        Throttled(ConcurrencyThrottleReason, Option<f64>),
        FailedTransient,
        Ended,
    }

    /// The end that a failed request tells of. One that is retried follows the retry's own event,
    /// which was the signal. WHAT STOPS A WORKFLOW (a quota, the authentication) IS NO SIGNAL OF
    /// CONCURRENCY: a quota's Retry-After can lie hours ahead and would freeze the bucket. A rate
    /// limit that is not retried still is one.
    pub(super) fn end_of_failure(event: &ModelRequestFailedStatusEvent) -> Option<End> {
        if event.retryable {
            return None;
        }
        let policy = resolve_workflow_model_failure_policy(
            event
                .error_code
                .unwrap_or(ModelErrorCode::ModelRequestFailed),
            event.reason,
            event.provider_error_code.as_deref(),
        );
        let stops = matches!(policy, WorkflowModelFailurePolicy::Stop(_));
        if !stops && event.reason == ModelFailureReason::RateLimited {
            let after = event.retry_after_ms.map(|after| after as f64);
            return Some(End::Throttled(
                ConcurrencyThrottleReason::RateLimited,
                after,
            ));
        }
        Some(End::Ended)
    }
}

impl WorkflowConcurrencyGovernor {
    /// The admission of the main agent: it passes at once, past queue and cooldown, but counts as
    /// in flight and feeds the signals.
    pub fn observer(&self) -> Arc<dyn ModelRequestAdmission> {
        self.observer.clone()
    }

    /// The controller's snapshot, `None` where nobody used the key.
    pub fn snapshot(&self, key: &str) -> Option<ConcurrencyControllerSnapshot> {
        self.shared.call(state::Shared::no_time, |state, (), _| {
            let mut snapshots = state.buckets.iter().map(|b| b.controller.snapshot());
            snapshots.find(|snapshot| snapshot.key == key)
        })
    }

    fn ticket(&self, grant: state::Grant) -> Ticket {
        Ticket {
            shared: self.shared.clone(),
            grant,
        }
    }

    fn try_ticket(&self, run_id: &str, key: &str) -> Option<Ticket> {
        self.shared.call(state::Shared::now, |state, now, _| {
            let bucket = state.bucket_of_run(key, run_id, now);
            let changes = state.buckets[bucket].controller.observe(now);
            state.tell(bucket, changes);
            let used = &state.buckets[bucket];
            if used.waiting() > 0 || !used.controller.can_admit(now) {
                return None;
            }
            Some(self.ticket(state.grant(bucket, run_id, now)))
        })
    }

    /// The first half of `admit`: enters the queue and answers a handle. `wake` is called once,
    /// behind the lock, when the answer stands.
    fn enter(&self, run_id: &str, key: &str, cancel: &CancelToken, wake: Wake) -> AdmissionWait {
        let wait = |place| AdmissionWait {
            governor: self.clone(),
            place,
            over: Cell::new(false),
            guard: None,
        };
        if let Some(reason) = cancel.reason() {
            let place = self.shared.call(state::Shared::no_time, |state, (), _| {
                let place = (state.bucket_for(key), state.waiter_id());
                state.answers.insert(place.1, Err(reason));
                place
            });
            wake();
            return wait(place);
        }
        let (place, after) = self.shared.locked(state::Shared::now, |state, now, after| {
            let place = (state.bucket_of_run(key, run_id, now), state.waiter_id());
            state.enqueue(place.0, run_id, place.1, Box::new(|| {}));
            state.drain(place.0, now, after);
            state.wake_last(place, wake, after);
            place
        });
        let mut wait = wait(place);
        // Behind the lock: a token that fired meanwhile calls back at once, on this thread.
        let shared = self.shared.clone();
        wait.guard = Some(cancel.on_cancel(move |reason| {
            shared.call(state::Shared::now, |state, now, after| {
                state.refuse(place, reason.clone(), now, after);
            });
        }));
        after.finish();
        wait
    }
}

impl WorkflowConcurrencyPort for WorkflowConcurrencyGovernor {
    fn try_admit(&self, run_id: &str, key: &str) -> Option<Box<dyn ModelRequestAdmissionTicket>> {
        let ticket = self.try_ticket(run_id, key)?;
        Some(Box::new(ticket))
    }

    fn admit(
        &self,
        run_id: &str,
        key: &str,
        cancel: &CancelToken,
    ) -> Result<Box<dyn ModelRequestAdmissionTicket>, PortError> {
        let (sender, told) = zc_rt::mailbox();
        let wake = Box::new(move || {
            let _ = sender.send(());
        });
        let wait = self.enter(run_id, key, cancel, wake);
        // The token wakes this thread itself, whatever its callback still waits for. THE LOCK THEN
        // DECIDES: an answer that stands there is handed out, else the place leaves the queue.
        let woken = told.recv(cancel);
        match wait.leave() {
            Some(answer) => Ok(Box::new(answer?)),
            None => Err(woken.expect_err("a wake follows its answer").into()),
        }
    }

    fn subscribe(
        &self,
        run_id: &str,
        listener: WorkflowConcurrencyListener,
    ) -> WorkflowConcurrencyUnsubscribe {
        let id: state::ListenerId = Arc::downgrade(&listener);
        self.shared.call(state::Shared::no_time, |state, (), _| {
            state.subscribe(run_id, listener);
        });
        let (shared, run_id) = (self.shared.clone(), run_id.to_string());
        Box::new(move || {
            let _gone = shared.call(state::Shared::no_time, |state, (), _| {
                state.unsubscribe(&run_id, &id)
            });
        })
    }

    fn set_run_bound(&self, run_id: &str, bound: f64) {
        self.shared.call(state::Shared::now, |state, now, _| {
            state.set_bound(run_id, bound, now);
        });
    }

    fn clear_run_bound(&self, run_id: &str) {
        self.shared.call(state::Shared::now, |state, now, _| {
            state.clear_bound(run_id, now);
        });
    }
}

/// A place in the queue, or the answer that has come. Dropped before its answer was taken, it
/// leaves the queue, or gives back the ticket that nobody took.
struct AdmissionWait {
    governor: WorkflowConcurrencyGovernor,
    /// The bucket and the waiter's id.
    place: (usize, u64),
    over: Cell<bool>,
    guard: Option<CancelGuard>,
}

impl AdmissionWait {
    /// The answer, once, where it is there.
    #[cfg(test)]
    fn take(&self) -> Option<Result<Ticket, PortError>> {
        let shared = &self.governor.shared;
        shared.call(state::Shared::no_time, |state, (), _| {
            let answer = state.answers.remove(&self.place.1)?;
            Some(self.answered(answer))
        })
    }

    /// Ends the wait: the answer where one stands, else the place is given up.
    fn leave(&self) -> Option<Result<Ticket, PortError>> {
        self.over.set(true);
        let shared = &self.governor.shared;
        let (answer, _waiter) = shared.call(state::Shared::now, |state, now, after| {
            let (answer, waiter) = state.leave(self.place, now, after);
            (answer.map(|answer| self.answered(answer)), waiter)
        });
        answer
    }

    /// The ticket is made while the lock is held, so that a listener that panics behind it finds
    /// a ticket that releases itself.
    fn answered(&self, answer: Result<state::Grant, CancelReason>) -> Result<Ticket, PortError> {
        self.over.set(true);
        answer
            .map(|grant| self.governor.ticket(grant))
            .map_err(PortError::Cancelled)
    }
}

impl Drop for AdmissionWait {
    fn drop(&mut self) {
        self.guard = None;
        if !self.over.get() {
            self.leave();
        }
    }
}

/// The ticket of one admitted attempt. The first event that ends the attempt settles it, whatever
/// comes behind does nothing, AND A TICKET DROPPED UNSETTLED RELEASES ITSELF.
struct Ticket {
    shared: Arc<state::Shared>,
    grant: state::Grant,
}

impl Ticket {
    fn settle(&self, end: state::End) {
        if self.grant.is_settled() {
            return;
        }
        self.shared.call(state::Shared::now, |state, now, after| {
            state.settle(&self.grant, end, now, after);
        });
    }

    /// The throttle behind `publish`; its Retry-After is a number that can hold a fraction, a NaN
    /// or an infinite one, which the events of the port cannot.
    fn throttled(&self, reason: ConcurrencyThrottleReason, retry_after_ms: Option<f64>) {
        self.settle(state::End::Throttled(reason, retry_after_ms));
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.release();
    }
}

impl ModelStatusSink for Ticket {
    fn publish(&self, event: &ModelNetworkStatusEvent) {
        use ConcurrencyThrottleReason as Throttle;
        match event {
            ModelNetworkStatusEvent::ModelRequestCompleted(_) => {
                self.settle(state::End::Succeeded);
            }
            ModelNetworkStatusEvent::ModelRetryScheduled(retry) => {
                let after = retry.retry_after_ms.map(|after| after as f64);
                match retry.reason {
                    // No failure of the provider: neither the cap nor the streak moves.
                    ModelRetryReason::ReasoningSignatureRepair | ModelRetryReason::AuthRefresh => {
                        self.settle(state::End::Ended);
                    }
                    ModelRetryReason::RateLimited => self.throttled(Throttle::RateLimited, after),
                    ModelRetryReason::ProviderOverloaded => {
                        self.throttled(Throttle::ProviderOverloaded, after);
                    }
                    ModelRetryReason::OffpeakQueued => {
                        self.throttled(Throttle::OffpeakQueued, after);
                    }
                    _ => self.settle(state::End::FailedTransient),
                }
            }
            ModelNetworkStatusEvent::ModelRequestFailed(failed) => {
                if let Some(end) = state::end_of_failure(failed) {
                    self.settle(end);
                }
            }
            // The others end no attempt.
            _ => {}
        }
    }
}

impl ModelRequestAdmissionTicket for Ticket {
    fn release(&self) {
        self.settle(state::End::Ended);
    }
}

/// The main agent's name among the runs: it never waits and never listens.
const OBSERVER_RUN_ID: &str = "\0observer";

/// The main agent's admission: a grant at once, without the queue and past a cooldown.
struct Observer {
    shared: Arc<state::Shared>,
}

impl Observer {
    fn grant(&self, model: &ModelRequestTarget) -> Box<dyn ModelRequestAdmissionTicket> {
        let ticket = self.shared.call(state::Shared::now, |state, now, _| {
            let bucket = state.bucket_for(&workflow_concurrency_key(model));
            Ticket {
                shared: self.shared.clone(),
                grant: state.grant(bucket, OBSERVER_RUN_ID, now),
            }
        });
        Box::new(ticket)
    }
}

impl ModelRequestAdmission for Observer {
    fn try_acquire(
        &self,
        model: &ModelRequestTarget,
    ) -> Option<Box<dyn ModelRequestAdmissionTicket>> {
        Some(self.grant(model))
    }

    fn has_try_acquire(&self) -> bool {
        true
    }

    fn acquire(
        &self,
        model: &ModelRequestTarget,
        _cancel: &CancelToken,
    ) -> Result<Box<dyn ModelRequestAdmissionTicket>, PortError> {
        Ok(self.grant(model))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
    use std::time::Duration;

    use serde_json::{Value, json};
    use zc_rt::{CancelReason, FakeClock, mailbox};

    use super::*;

    const T0: i64 = 1_000_000;
    const KEYS: [&str; 2] = ["p/m", "p/n"];

    /// A number as the record writes it.
    fn number(value: f64) -> Value {
        if value.is_nan() {
            json!("NaN")
        } else if value.is_infinite() {
            json!(if value > 0.0 { "Infinity" } else { "-Infinity" })
        } else if value.fract() == 0.0 {
            json!(value as i64)
        } else {
            json!(value)
        }
    }

    fn number_of(value: &Value) -> f64 {
        match value.as_str() {
            Some("NaN") => f64::NAN,
            Some("Infinity") => f64::INFINITY,
            Some("-Infinity") => f64::NEG_INFINITY,
            _ => value.as_f64().expect("a number of the record"),
        }
    }

    /// An object of the members that are there.
    fn object(members: Vec<(&str, Option<Value>)>) -> Value {
        let present = members
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_string(), value?)));
        Value::Object(present.collect())
    }

    fn change_json(change: &ConcurrencyChange) -> Value {
        use zc_dwf::engine::types::ConcurrencyChangeReason as Reason;
        let reason = match change.reason {
            Reason::RateLimited => "rate_limited",
            Reason::ProviderOverloaded => "provider_overloaded",
            Reason::OffpeakQueued => "offpeak_queued",
            Reason::Recovered => "recovered",
            Reason::IdleReset => "idle_reset",
            Reason::LimitLowered => "limit_lowered",
            Reason::Seeded => "seeded",
        };
        object(vec![
            ("key", Some(json!(change.key))),
            ("previous", Some(number(change.previous))),
            ("next", Some(number(change.next))),
            ("reason", Some(json!(reason))),
            ("lastGood", change.last_good.map(number)),
            ("lastBad", change.last_bad.map(number)),
            ("cooldownMs", change.cooldown_ms.map(number)),
        ])
    }

    fn snapshot_json(snapshot: Option<ConcurrencyControllerSnapshot>) -> Value {
        let Some(at) = snapshot else {
            return Value::Null;
        };
        object(vec![
            ("key", Some(json!(at.key))),
            ("initial", Some(json!(at.initial))),
            ("growthLimit", Some(number(at.growth_limit))),
            ("cap", Some(number(at.cap))),
            ("epoch", Some(json!(at.epoch))),
            ("inFlight", Some(json!(at.in_flight))),
            ("waiters", Some(json!(at.waiters))),
            ("successStreak", Some(json!(at.success_streak))),
            ("cooldownUntil", at.cooldown_until.map(number)),
            ("lastRequestAt", at.last_request_at.map(|at| json!(at))),
            ("lastGood", at.last_good.map(number)),
            ("lastBad", at.last_bad.map(number)),
            ("lastThrottledAt", at.last_throttled_at.map(|at| json!(at))),
        ])
    }

    /// An event of the record with the members that the port's type requires. The record's event
    /// of a type that the original does not know stands as one that the governor ignores.
    fn event_of(recorded: &Value) -> ModelNetworkStatusEvent {
        let mut event = json!({
            "timestamp": "2026-01-01T00:00:00.000Z", "traceId": "trace", "requestId": "request",
            "providerId": "p", "modelId": "m", "transport": "http", "attempt": 1,
            "maxAttempts": 1, "message": "", "durationMs": 1, "delayMs": 1, "nextAttempt": 2,
        });
        let members = event.as_object_mut().expect("an object");
        for (name, value) in recorded.as_object().expect("an event of the record") {
            members.insert(name.clone(), value.clone());
        }
        if recorded["type"] == "model_stream_progress" {
            members.insert("type".to_string(), json!("model_request_queued"));
        }
        serde_json::from_value(event).expect("an event of the port")
    }

    enum Held {
        Own(Ticket),
        Main(Box<dyn ModelRequestAdmissionTicket>),
    }

    impl Held {
        fn release(&self) {
            match self {
                Held::Own(ticket) => ticket.release(),
                Held::Main(ticket) => ticket.release(),
            }
        }

        fn publish(&self, recorded: &Value) {
            let after = &recorded["retryAfterMs"];
            match self {
                // No event of the port holds this Retry-After: it goes in behind `publish`.
                Held::Own(ticket) if !after.is_null() && after.as_i64().is_none() => {
                    assert_eq!(recorded["type"], "model_retry_scheduled");
                    assert_eq!(recorded["reason"], "rate_limited");
                    ticket.throttled(
                        ConcurrencyThrottleReason::RateLimited,
                        Some(number_of(after)),
                    );
                }
                Held::Own(ticket) => ticket.publish(&event_of(recorded)),
                Held::Main(ticket) => ticket.publish(&event_of(recorded)),
            }
        }
    }

    type Events = Arc<Mutex<Vec<Value>>>;
    type Timers = Arc<Mutex<Vec<Option<WorkflowConcurrencyTimerTask>>>>;

    /// One governor over the doubles, and what its row holds by label.
    struct World {
        governor: WorkflowConcurrencyGovernor,
        at: Arc<AtomicI64>,
        events: Events,
        /// A timer that stands holds its task.
        timers: Timers,
        tickets: HashMap<String, Held>,
        newest: String,
        waits: HashMap<String, (AdmissionWait, CancelToken)>,
        signals: HashMap<String, CancelToken>,
        listeners: HashMap<String, WorkflowConcurrencyListener>,
        ends: HashMap<String, WorkflowConcurrencyUnsubscribe>,
    }

    fn world(default_concurrency: i64) -> World {
        let at = Arc::new(AtomicI64::new(T0));
        let events = Events::default();
        let timers = Timers::default();
        let clock = at.clone();
        let (told, standing) = (events.clone(), timers.clone());
        let schedule: WorkflowConcurrencySchedule = Arc::new(move |task, delay_ms| {
            let index = {
                let mut standing = standing.lock().unwrap();
                standing.push(Some(task));
                standing.len() - 1
            };
            told.lock()
                .unwrap()
                .push(json!({ "timer": index + 1, "set": number(delay_ms) }));
            let (told, standing) = (told.clone(), standing.clone());
            Box::new(move || {
                let task = standing.lock().unwrap()[index].take();
                drop(task);
                told.lock()
                    .unwrap()
                    .push(json!({ "timer": index + 1, "ended": true }));
            })
        });
        World {
            governor: create_workflow_concurrency_governor(WorkflowConcurrencyGovernorOptions {
                default_concurrency,
                now: Arc::new(move || clock.load(Ordering::SeqCst)),
                schedule,
            }),
            at,
            events,
            timers,
            tickets: HashMap::new(),
            newest: String::new(),
            waits: HashMap::new(),
            signals: HashMap::new(),
            listeners: HashMap::new(),
            ends: HashMap::new(),
        }
    }

    fn text(args: &[Value], index: usize) -> &str {
        args[index].as_str().expect("a text of the record")
    }

    impl World {
        fn keep(&mut self, label: &str, ticket: Held) {
            self.tickets.insert(label.to_string(), ticket);
            self.newest = label.to_string();
        }

        fn listener(&self, label: &str, then: Option<&Value>) -> WorkflowConcurrencyListener {
            let (events, governor) = (self.events.clone(), self.governor.clone());
            let (label, then) = (label.to_string(), then.cloned().unwrap_or(Value::Null));
            let first = AtomicBool::new(true);
            Arc::new(move |change| {
                events
                    .lock()
                    .unwrap()
                    .push(json!({ "change": change_json(change), "to": label }));
                if then == "throws" {
                    resume_unwind(Box::new("the listener refuses"));
                }
                if let Some([run, bound]) = then.as_array().map(Vec::as_slice)
                    && first.swap(false, Ordering::SeqCst)
                {
                    governor.set_run_bound(run.as_str().expect("a run"), number_of(bound));
                }
            })
        }

        /// One step; the answer is written as the record writes it.
        fn step(&mut self, op: &str, args: &[Value]) -> Value {
            match op {
                "look" => {}
                "at" => {
                    let after = args[0].as_i64().expect("a time");
                    self.at.store(T0 + after, Ordering::SeqCst);
                }
                "tryAdmit" => {
                    let Some(ticket) = self.governor.try_ticket(text(args, 1), text(args, 2))
                    else {
                        return json!("none");
                    };
                    self.keep(text(args, 0), Held::Own(ticket));
                    return json!("a ticket");
                }
                "admit" => {
                    let label = text(args, 0).to_string();
                    let name = args[3].as_str().unwrap_or(&label).to_string();
                    let cancel = self.signals.entry(name).or_default().clone();
                    let (events, woken) = (self.events.clone(), label.clone());
                    let wake = Box::new(move || {
                        events.lock().unwrap().push(json!({ "woken": woken }));
                    });
                    let (run, key) = (text(args, 1), text(args, 2));
                    let wait = self.governor.enter(run, key, &cancel, wake);
                    self.waits.insert(label, (wait, cancel));
                    return json!("a promise");
                }
                "abort" => {
                    let reason = match args[1].as_str() {
                        Some("error") => CancelReason::Fault {
                            code: "stopped".to_string(),
                            message: "stopped".to_string(),
                        },
                        Some(_) => CancelReason::Other("a text".to_string()),
                        None => CancelReason::User,
                    };
                    let name = text(args, 0).to_string();
                    self.signals.entry(name).or_default().cancel(reason);
                }
                // A step whose ticket was never granted says so and fails its row alone.
                "publish" => match self.tickets.get(text(args, 0)) {
                    Some(ticket) => ticket.publish(&args[1]),
                    None => return json!("no such ticket"),
                },
                "release" => match self.tickets.get(text(args, 0)) {
                    Some(ticket) => ticket.release(),
                    None => return json!("no such ticket"),
                },
                "releaseNewest" => {
                    let label = self.newest.clone();
                    let Some(ticket) = self.tickets.get(&label) else {
                        return json!("no such ticket");
                    };
                    ticket.release();
                    return json!(label);
                }
                "tryAcquire" | "acquire" => {
                    let label = text(args, 0).to_string();
                    let (provider, model) = text(args, 1).split_once('/').expect("a key");
                    let model = ModelRequestTarget {
                        provider_id: provider.to_string(),
                        model_id: model.to_string(),
                    };
                    let observer = self.governor.observer();
                    if op == "tryAcquire" {
                        let ticket = observer.try_acquire(&model).expect("it always hits");
                        self.keep(&label, Held::Main(ticket));
                        return json!("a ticket");
                    }
                    let ticket = observer.acquire(&model, &CancelToken::new());
                    self.keep(&label, Held::Main(ticket.expect("it always hits")));
                    self.events
                        .lock()
                        .unwrap()
                        .push(json!({ "granted": label }));
                    return json!("a promise");
                }
                "subscribe" => {
                    let label = text(args, 0).to_string();
                    let listener = match self.listeners.get(&label) {
                        Some(listener) => listener.clone(),
                        None => self.listener(&label, args.get(2)),
                    };
                    self.listeners.insert(label.clone(), listener.clone());
                    let end = self.governor.subscribe(text(args, 1), listener);
                    self.ends.insert(label, end);
                }
                "unsubscribe" => self.ends[text(args, 0)](),
                "setRunBound" => {
                    self.governor
                        .set_run_bound(text(args, 0), number_of(&args[1]));
                }
                "clearRunBound" => self.governor.clear_run_bound(text(args, 0)),
                "fire" => {
                    let standing = {
                        let mut timers = self.timers.lock().unwrap();
                        let index = timers.iter().rposition(Option::is_some);
                        index.map(|index| (index, timers[index].take().expect("it stands")))
                    };
                    let Some((index, task)) = standing else {
                        return json!("no timer stands");
                    };
                    self.events
                        .lock()
                        .unwrap()
                        .push(json!({ "timer": index + 1, "fired": true }));
                    task();
                }
                "both" => {
                    let answers = args.iter().map(|step| {
                        let step = step.as_array().expect("a step");
                        self.answer(step[0].as_str().expect("an op"), &step[1..])
                    });
                    return answers.collect();
                }
                other => panic!("the player does not know the step {other}"),
            }
            Value::Null
        }

        /// The step's answer, or what a listener threw out of it.
        fn answer(&mut self, op: &str, args: &[Value]) -> Value {
            match catch_unwind(AssertUnwindSafe(|| self.step(op, args))) {
                Ok(answer) => answer,
                Err(thrown) => match thrown.downcast_ref::<&str>() {
                    Some(message) if *message == "the listener refuses" => {
                        json!({ "threw": message })
                    }
                    _ => resume_unwind(thrown),
                },
            }
        }

        /// What happened since the last call, each wake replaced by the answer it told of.
        fn happened(&mut self) -> Value {
            let events = std::mem::take(&mut *self.events.lock().unwrap());
            let mut told = Vec::new();
            for event in events {
                let Some(label) = event["woken"].as_str() else {
                    told.push(event);
                    continue;
                };
                let (wait, cancel) = self.waits.remove(label).expect("a waiter of the row");
                told.push(match wait.take() {
                    Some(Ok(ticket)) => {
                        self.keep(label, Held::Own(ticket));
                        json!({ "granted": label })
                    }
                    Some(Err(PortError::Cancelled(reason)))
                        if Some(&reason) == cancel.reason().as_ref() =>
                    {
                        json!({ "refused": label, "reason": "the signal's own" })
                    }
                    Some(Err(_)) => json!({ "refused": label, "reason": "another error" }),
                    None => json!({ "woken without an answer": label }),
                });
            }
            Value::Array(told)
        }
    }

    /// The steps that the port owes: the record's, but for the recorded deviations, each written
    /// out here with its reason.
    fn owed(row: &Value, rows: &[Value]) -> Vec<Value> {
        let mut steps = row["steps"].as_array().expect("steps").clone();
        match row["name"].as_str().expect("a name") {
            // The port's queue gives the changes in the order in which they were made; in the
            // original the listener's own change reached both listeners before the outer one
            // reached the second.
            "a listener that sets a bound" => {
                let last = steps.last_mut().expect("a step");
                let told = last["events"].as_array().expect("events").clone();
                assert_eq!(told.len(), 4, "two changes for two listeners");
                last["events"] = json!([told[0], told[3], told[1], told[2]]);
            }
            // An old unsubscribe called again removes nothing: the later listener hears.
            "an old unsubscribe called again" => {
                let twin = rows
                    .iter()
                    .find(|row| row["name"] == "two listeners of one run")
                    .expect("the same throttle with a second listener k");
                let told = &twin["steps"]
                    .as_array()
                    .expect("steps")
                    .last()
                    .expect("a step")["events"][1];
                assert_eq!(told["to"], "k");
                steps.last_mut().expect("a step")["events"] = json!([told]);
            }
            // The panic leaves k's change in the queue, and the next call delivers it. The run of
            // the listener that failed is not counted any more, so the last throttle, another
            // run's, reaches k alone and throws nothing.
            "a listener that throws" => {
                let first = steps[4]["events"][0]["change"].clone();
                assert_eq!(steps[4]["answer"]["threw"], "the listener refuses");
                steps[5]["events"] = json!([{ "change": first, "to": "k" }]);
                let last = steps[9]["events"][0]["change"].clone();
                steps[9]["events"] = json!([{ "change": last, "to": "k" }]);
                steps[9]["answer"] = Value::Null;
            }
            // Every refusal by a cancel is `Cancelled` with the token's own reason.
            "before the admit, by a text" | "while it waits, by a text" => {
                let mut met = 0;
                for step in &mut steps {
                    for event in step["events"].as_array_mut().expect("events") {
                        if event["reason"] == "made by the governor" {
                            *event = json!({
                                "refused": event["refused"], "reason": "the signal's own",
                            });
                            met += 1;
                        }
                    }
                }
                assert_eq!(met, 1, "one refusal");
            }
            // The cooldown is over and v is in flight: its end admits w, and no timer of zero is
            // set, nor ended.
            "a second waiter sets the timer anew" => {
                let zero = steps[6]["events"].as_array_mut().expect("events").remove(1);
                assert_eq!(zero, json!({ "timer": 3, "set": 0 }));
                let ended = steps[7]["events"].as_array_mut().expect("events").remove(0);
                assert_eq!(ended, json!({ "timer": 3, "ended": true }));
            }
            _ => {}
        }
        steps
    }

    /// Where a row differs first, `None` where it does not.
    fn first_difference(row: &Value, rows: &[Value]) -> Option<String> {
        if row["kind"] == "process" {
            let one = get_workflow_concurrency_governor();
            let fresh = world(4).governor;
            let found = json!({
                "same": std::ptr::eq(one, get_workflow_concurrency_governor()),
                "sameAsAFreshOne": Arc::ptr_eq(&one.shared, &fresh.shared),
                "oneObserver": std::ptr::addr_eq(
                    Arc::as_ptr(&one.observer()),
                    Arc::as_ptr(&one.observer()),
                ),
                "unusedKey": snapshot_json(one.snapshot(KEYS[0])),
            });
            let found = found.as_object().expect("an object");
            return found
                .iter()
                .find(|(name, value)| row[name.as_str()] != **value)
                .map(|(name, _)| name.clone());
        }
        let mut world = world(row["defaultConcurrency"].as_i64().expect("a default"));
        for (index, step) in owed(row, rows).iter().enumerate() {
            let op = step["op"].as_str().expect("an op");
            let answer = world.answer(op, step["args"].as_array().expect("arguments"));
            let events = world.happened();
            let snapshots: Value = KEYS
                .iter()
                .map(|key| (key.to_string(), snapshot_json(world.governor.snapshot(key))))
                .collect::<serde_json::Map<_, _>>()
                .into();
            for (part, found) in [
                ("answer", answer),
                ("events", events),
                ("snapshots", snapshots),
            ] {
                if step[part] != found {
                    return Some(format!(
                        "step {index} ({op}), {part}: owed {}, found {found}",
                        step[part]
                    ));
                }
            }
        }
        None
    }

    #[test]
    fn the_rows_of_the_original() {
        let record = include_str!("../../../../lanes/t23/workflow_concurrency_governor_probe.out");
        let rows: Vec<Value> = record
            .lines()
            .skip(1)
            .map(|line| serde_json::from_str(line).expect("a row"))
            .collect();
        assert_eq!(rows.len(), 90);
        let mut kinds: Vec<(&str, usize, usize)> = Vec::new();
        let mut failures = Vec::new();
        for row in &rows {
            let kind = row["kind"].as_str().expect("a kind");
            if kinds.last().is_none_or(|last| last.0 != kind) {
                kinds.push((kind, 0, 0));
            }
            let count = kinds.last_mut().expect("a kind");
            count.2 += 1;
            match first_difference(row, &rows) {
                None => count.1 += 1,
                Some(difference) => {
                    failures.push(format!("{kind} / {}: {difference}", row["name"]));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} of 90 rows differ; passed of each kind: {kinds:?}; the first five:\n{}",
            failures.len(),
            failures[..failures.len().min(5)].join("\n")
        );
    }

    /// Plays the steps `(op, arguments, what happens)` and names each that differs.
    fn differences(world: &mut World, steps: &[(&str, Value, Value)]) -> Vec<String> {
        let mut differences = Vec::new();
        for (index, (op, args, owed)) in steps.iter().enumerate() {
            world.answer(op, args.as_array().expect("arguments"));
            let found = world.happened();
            if found != *owed {
                differences.push(format!("step {index} ({op}): owed {owed}, found {found}"));
            }
        }
        differences
    }

    fn throttle(retry_after_ms: i64) -> Value {
        json!({
            "type": "model_retry_scheduled", "reason": "rate_limited",
            "retryAfterMs": retry_after_ms,
        })
    }

    /// The cooldown is over and an attempt is in flight: its end admits the next, no timer does.
    #[test]
    fn no_timer_behind_a_cooldown_while_an_attempt_is_in_flight() {
        let mut world = world(1);
        let steps = [
            ("tryAdmit", json!(["a", "r1", "p/m"]), json!([])),
            ("publish", json!(["a", throttle(5000)]), json!([])),
            (
                "admit",
                json!(["w", "r1", "p/m", null]),
                json!([{ "timer": 1, "set": 5000 }]),
            ),
            (
                "admit",
                json!(["v", "r2", "p/m", null]),
                json!([{ "timer": 1, "ended": true }, { "timer": 2, "set": 5000 }]),
            ),
            ("at", json!([6000]), json!([])),
            // A drain that leaves a waiter, a further admit and a cancel.
            (
                "fire",
                json!([]),
                json!([{ "timer": 2, "fired": true }, { "granted": "v" }]),
            ),
            ("admit", json!(["x", "r2", "p/m", null]), json!([])),
            (
                "abort",
                json!(["x", null]),
                json!([{ "refused": "x", "reason": "the signal's own" }]),
            ),
            ("release", json!(["v"]), json!([{ "granted": "w" }])),
        ];
        let differences = differences(&mut world, &steps);
        assert!(differences.is_empty(), "{}", differences.join("\n"));
    }

    /// The cooldown is over, nothing is in flight and the cap admits nobody: one timer waits for
    /// the idle reset, which opens the gate.
    #[test]
    fn one_timer_for_the_idle_reset_where_nothing_is_in_flight() {
        let mut world = world(1);
        let steps = [
            ("tryAdmit", json!(["a", "r1", "p/m"]), json!([])),
            ("publish", json!(["a", throttle(5000)]), json!([])),
            ("setRunBound", json!(["r1", "NaN"]), json!([])),
            (
                "admit",
                json!(["w", "r1", "p/m", null]),
                json!([{ "timer": 1, "set": 5000 }]),
            ),
            ("at", json!([6000]), json!([])),
            (
                "fire",
                json!([]),
                json!([{ "timer": 1, "fired": true }, { "timer": 2, "set": 294_000 }]),
            ),
            ("at", json!([300_000]), json!([])),
            (
                "fire",
                json!([]),
                json!([{ "timer": 2, "fired": true }, { "granted": "w" }]),
            ),
        ];
        let differences = differences(&mut world, &steps);
        assert!(differences.is_empty(), "{}", differences.join("\n"));
        let standing = world.timers.lock().unwrap();
        assert!(standing.iter().all(Option::is_none), "a timer is left");
    }

    /// Two wait, nothing is in flight, and the idle reset has come due inside a longer cooldown:
    /// the one that leaves makes the reset, and the gate that it opens admits the other.
    #[test]
    fn a_waiter_that_leaves_admits_the_other_behind_the_idle_reset() {
        let steps = [
            ("tryAdmit", json!(["a", "r1", "p/m"]), json!([])),
            ("publish", json!(["a", throttle(600_000)]), json!([])),
            (
                "admit",
                json!(["w", "r1", "p/m", null]),
                json!([{ "timer": 1, "set": 600_000 }]),
            ),
            (
                "admit",
                json!(["v", "r2", "p/m", null]),
                json!([{ "timer": 1, "ended": true }, { "timer": 2, "set": 600_000 }]),
            ),
            ("at", json!([300_000]), json!([])),
        ];
        let mut failures = Vec::new();
        for cancelled in [true, false] {
            let mut world = world(1);
            failures.extend(differences(&mut world, &steps));
            let mut owed = vec![json!({ "timer": 2, "ended": true })];
            if cancelled {
                world.answer("abort", &[json!("v"), Value::Null]);
                owed.push(json!({ "refused": "v", "reason": "the signal's own" }));
            } else {
                drop(world.waits.remove("v"));
            }
            owed.push(json!({ "granted": "w" }));
            let (owed, found) = (Value::Array(owed), world.happened());
            if found != owed {
                failures.push(format!("cancelled {cancelled}: owed {owed}, found {found}"));
            }
            if world.timers.lock().unwrap().iter().any(Option::is_some) {
                failures.push(format!("cancelled {cancelled}: a timer is left"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Two threads at the lock, their order forced by channels.
    mod threads {
        use std::sync::mpsc::{Receiver, Sender, channel};

        use super::*;

        const LIMIT: Duration = Duration::from_secs(30);
        const KEY: &str = KEYS[0];

        /// THE LIMIT IS A WATCHDOG: NO PASSING RUN WAITS FOR IT, NO ORDER AND NO VERDICT DEPENDS
        /// ON IT. A thread is joined only behind its message; a test that fails here may leave a
        /// blocked thread behind.
        fn met<T>(told: &Receiver<T>, what: &str) -> T {
            match told.recv_timeout(LIMIT) {
                Ok(message) => message,
                Err(error) => panic!("{what}: {error}"),
            }
        }

        /// A governor whose clock stands still and says each reading, which happens under the
        /// lock: a call made behind that message comes behind the whole locked part.
        fn stage(default_concurrency: i64) -> (WorkflowConcurrencyGovernor, Receiver<()>) {
            let (read, readings) = channel();
            let schedule: WorkflowConcurrencySchedule =
                Arc::new(|_, _| panic!("no test of threads sets a timer"));
            let governor =
                create_workflow_concurrency_governor(WorkflowConcurrencyGovernorOptions {
                    default_concurrency,
                    now: Arc::new(move || {
                        let _ = read.send(());
                        T0
                    }),
                    schedule,
                });
            (governor, readings)
        }

        type Log = Arc<Mutex<Vec<String>>>;

        fn note(log: &Log, label: &str, change: &ConcurrencyChange) {
            let line = format!("{label} {} to {}", change.previous, change.next);
            log.lock().unwrap().push(line);
        }

        fn noted(log: &Log) -> Vec<String> {
            log.lock().unwrap().clone()
        }

        fn counts(governor: &WorkflowConcurrencyGovernor) -> (i64, i64) {
            let held = governor.snapshot(KEY).expect("the key was used");
            (held.in_flight, held.waiters)
        }

        type Answer = Result<Box<dyn ModelRequestAdmissionTicket>, PortError>;

        /// The public `admit` on a thread of its own.
        fn admit_on_a_thread(
            governor: &WorkflowConcurrencyGovernor,
            run_id: &'static str,
            cancel: &CancelToken,
        ) -> (std::thread::JoinHandle<()>, Receiver<Answer>) {
            let (governor, cancel) = (governor.clone(), cancel.clone());
            let (answer, answers): (Sender<Answer>, _) = channel();
            let thread = std::thread::spawn(move || {
                let _ = answer.send(governor.admit(run_id, KEY, &cancel));
            });
            (thread, answers)
        }

        fn admitted(
            governor: &WorkflowConcurrencyGovernor,
        ) -> Box<dyn ModelRequestAdmissionTicket> {
            let ticket = governor.admit("r1", KEY, &CancelToken::new());
            ticket.expect("a free place")
        }

        /// While a listener is held, another thread makes a change and is granted a place; the
        /// changes are told in the order in which they were made.
        #[test]
        fn a_held_listener_holds_no_grant_of_another_thread() {
            let (governor, _readings) = stage(1);
            let log = Log::default();
            let (entered, inside) = channel();
            let (open, latch) = channel::<()>();
            let (latch, first) = (Mutex::new(latch), AtomicBool::new(true));
            let told = log.clone();
            let _held = governor.subscribe(
                "r1",
                Arc::new(move |change| {
                    note(&told, "held", change);
                    if first.swap(false, Ordering::SeqCst) {
                        let _ = entered.send(());
                        met(&latch.lock().unwrap(), "the latch opens");
                    }
                }),
            );
            let told = log.clone();
            let _other =
                governor.subscribe("r1", Arc::new(move |change| note(&told, "other", change)));
            let _ticket = admitted(&governor);

            let (done, ended) = channel();
            let raising = governor.clone();
            let holder = std::thread::spawn(move || {
                raising.set_run_bound("r1", 3.0);
                let _ = done.send(());
            });
            met(&inside, "the listener is entered");
            let (done, second_ended) = channel();
            let raising = governor.clone();
            let second = std::thread::spawn(move || {
                raising.set_run_bound("r1", 5.0);
                let answer = raising.admit("r2", KEY, &CancelToken::new());
                let _ = done.send(answer.is_ok());
            });
            assert!(met(&second_ended, "the second thread's grant"));
            second.join().expect("the second thread");
            assert_eq!(noted(&log), ["held 1 to 3"], "before the latch opens");
            open.send(()).expect("the listener waits");
            met(&ended, "the first thread's end");
            holder.join().expect("the first thread");
            assert_eq!(
                noted(&log),
                ["held 1 to 3", "other 1 to 3", "held 3 to 5", "other 3 to 5"]
            );
        }

        /// The cancel has ended before the releases: the wait is refused and takes no place. That
        /// `admit` waits with its token's callback registered is told by a change made inside it:
        /// r2's bound counts from its first admit, and `enter` tells its changes last.
        #[test]
        fn a_cancel_then_a_release_refuses() {
            let (governor, _readings) = stage(1);
            governor.set_run_bound("r1", 3.0);
            let first = admitted(&governor);
            let others = [admitted(&governor), admitted(&governor)];
            governor.set_run_bound("r1", 1.0);
            governor.set_run_bound("r2", 3.0);
            let (change, changes) = channel();
            let _end = governor.subscribe(
                "r2",
                Arc::new(move |_| {
                    let _ = change.send(());
                }),
            );
            let cancel = CancelToken::new();
            let (thread, answers) = admit_on_a_thread(&governor, "r2", &cancel);
            met(&changes, "the wait stands");
            assert_eq!(counts(&governor), (3, 1), "before the cancel");
            cancel.cancel(CancelReason::User);
            assert_eq!(counts(&governor), (3, 0), "behind the cancel");
            first.release();
            let answer = met(&answers, "the answer of admit");
            thread.join().expect("the thread of admit");
            assert!(matches!(
                answer,
                Err(PortError::Cancelled(CancelReason::User))
            ));
            assert_eq!(counts(&governor), (2, 0), "behind the release");
            drop(others);
            assert_eq!(counts(&governor), (0, 0), "at the end");
        }

        /// The end of r1's attempt grants r2 and raises the cap, and the listener of that change
        /// cancels r2's token: the grant stands and its wake has not gone out. `admit` answers
        /// with the ticket.
        #[test]
        fn a_release_then_a_cancel_keeps_the_ticket() {
            let (governor, readings) = stage(1);
            let cancel = CancelToken::new();
            let cancelled = cancel.clone();
            let _end = governor.subscribe(
                "r1",
                Arc::new(move |_| {
                    cancelled.cancel(CancelReason::User);
                }),
            );
            let success = event_of(&json!({ "type": "model_request_completed" }));
            // The fourth success in a row raises the cap, where someone waits.
            for _ in 0..3 {
                admitted(&governor).publish(&success);
            }
            let first = admitted(&governor);
            while readings.try_recv().is_ok() {}
            let (thread, answers) = admit_on_a_thread(&governor, "r2", &cancel);
            met(&readings, "the wait enters the queue");
            assert_eq!(counts(&governor), (1, 1), "before the end");
            first.publish(&success);
            assert!(cancel.reason().is_some(), "the listener has cancelled");
            let answer = met(&answers, "the answer of admit");
            thread.join().expect("the thread of admit");
            let Ok(ticket) = answer else {
                panic!("refused, although the grant stood");
            };
            assert_eq!(counts(&governor), (1, 0), "with the ticket");
            ticket.release();
            assert_eq!(counts(&governor), (0, 0), "behind its end");
        }

        /// A listener panics on another thread: its run is not left counted, and the next call of
        /// this thread tells the other listener.
        #[test]
        fn a_listener_that_panics_leaves_the_rest_to_the_next_call() {
            let (governor, _readings) = stage(2);
            let log = Log::default();
            let _panics = governor.subscribe(
                "r1",
                Arc::new(|_| resume_unwind(Box::new("the listener refuses"))),
            );
            let told = log.clone();
            let _other =
                governor.subscribe("r1", Arc::new(move |change| note(&told, "other", change)));
            let ticket = admitted(&governor);
            let (done, ended) = channel();
            let thread = std::thread::spawn(move || {
                let event = event_of(&throttle(5000));
                let thrown = catch_unwind(AssertUnwindSafe(|| ticket.publish(&event)));
                let _ = done.send(thrown.is_err());
            });
            assert!(met(&ended, "the publish ends"), "the panic reaches it");
            thread.join().expect("the thread of the publish");
            assert_eq!(noted(&log), Vec::<String>::new(), "before the next call");
            assert_eq!(counts(&governor), (0, 0));
            assert_eq!(noted(&log), ["other 2 to 1"], "behind the next call");
        }
    }

    #[test]
    fn the_two_functions_of_a_clock() {
        let clock = Arc::new(FakeClock::new(7));
        let (now, schedule) = clock_functions(clock.clone());
        assert_eq!(now(), 7);
        let never = CancelToken::new();
        let limit = Duration::from_secs(20);

        // A fraction is rounded up: nothing fires before the whole delay has passed.
        let (sender, fired) = mailbox();
        let _end = schedule(
            Box::new(move || {
                let _ = sender.send("fired");
            }),
            1.25,
        );
        assert_eq!(clock.pending_tasks(), 1, "a timer stands");
        clock.advance(Duration::from_millis(1));
        assert_eq!(clock.pending_tasks(), 1, "it is not due after 1 ms");
        clock.advance(Duration::from_millis(1));
        let answer = fired.recv_timeout(limit, &never).expect("the timer's task");
        assert_eq!(answer, Some("fired"));

        // A delay that is no finite number sets no timer.
        for delay in [f64::INFINITY, f64::NAN] {
            let _end = schedule(Box::new(|| {}), delay);
            assert_eq!(clock.pending_tasks(), 0, "a delay of {delay}");
        }

        // An ended timer does not stand any more.
        let end = schedule(Box::new(|| {}), 5.0);
        assert_eq!(clock.pending_tasks(), 1, "the second timer stands");
        end();
        assert_eq!(clock.pending_tasks(), 0, "it was ended");
    }
}
