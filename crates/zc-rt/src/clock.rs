//! Time as a capability: every sleep, deadline and timestamp goes through a [`Clock`], so the
//! TypeScript tests that use fake timers have a Rust equivalent ([`FakeClock`]).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::cancel::CancelToken;
use crate::error::{CancelReason, RtError, RtResult};

type Task = Box<dyn FnOnce() + Send>;

/// Source of time and timers. `Arc<dyn Clock>` is passed down explicitly (no global clock).
pub trait Clock: Send + Sync {
    /// Monotonic milliseconds since an arbitrary origin (the port of `performance.now()`).
    fn now_ms(&self) -> u64;
    /// Milliseconds since the Unix epoch (the port of `Date.now()`).
    fn wall_ms(&self) -> i64;
    /// Sleeps for `duration` or returns `Err(RtError::Cancelled)` as soon as `cancel` fires.
    fn sleep(&self, duration: Duration, cancel: &CancelToken) -> RtResult<()>;
    /// Runs `task` once after `after` on a timer thread (the port of `setTimeout`). The task
    /// must be quick and must not block. Dropping the handle cancels a task that has not run.
    fn schedule(&self, after: Duration, task: Task) -> Scheduled;
}

/// Handle of a scheduled task; dropping it cancels the task (the port of `clearTimeout`).
pub struct Scheduled {
    cancel: Option<Task>,
}

impl Scheduled {
    fn new(cancel: Task) -> Self {
        Scheduled {
            cancel: Some(cancel),
        }
    }

    /// Lets the task run even after this handle is gone.
    pub fn detach(mut self) {
        self.cancel = None;
    }
}

impl Drop for Scheduled {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel();
        }
    }
}

fn relock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ---- the real clock ----

struct TimerQueue {
    state: Mutex<TimerState>,
    wake: Condvar,
}

struct TimerState {
    heap: BinaryHeap<Reverse<(Instant, u64)>>,
    tasks: HashMap<u64, Task>,
    next_id: u64,
}

fn timer_queue() -> &'static Arc<TimerQueue> {
    static QUEUE: OnceLock<Arc<TimerQueue>> = OnceLock::new();
    QUEUE.get_or_init(|| {
        let queue = Arc::new(TimerQueue {
            state: Mutex::new(TimerState {
                heap: BinaryHeap::new(),
                tasks: HashMap::new(),
                next_id: 0,
            }),
            wake: Condvar::new(),
        });
        let worker = queue.clone();
        std::thread::Builder::new()
            .name("zc-rt-timer".into())
            .spawn(move || timer_loop(&worker))
            .expect("zc-rt: cannot start the timer thread");
        queue
    })
}

fn timer_loop(queue: &TimerQueue) {
    let mut state = relock(&queue.state);
    loop {
        let now = Instant::now();
        match state.heap.peek().copied() {
            Some(Reverse((due, id))) if due <= now => {
                state.heap.pop();
                if let Some(task) = state.tasks.remove(&id) {
                    drop(state);
                    task();
                    state = relock(&queue.state);
                }
            }
            Some(Reverse((due, _))) => {
                state = queue
                    .wake
                    .wait_timeout(state, due - now)
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
            }
            None => state = queue.wake.wait(state).unwrap_or_else(|p| p.into_inner()),
        }
    }
}

/// The operating system's clock. Timers share one process-wide timer thread.
#[derive(Clone)]
pub struct SystemClock {
    origin: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemClock {
    /// A clock whose monotonic origin is now.
    pub fn new() -> Self {
        SystemClock {
            origin: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }

    fn wall_ms(&self) -> i64 {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(since) => since.as_millis() as i64,
            Err(before) => -(before.duration().as_millis() as i64),
        }
    }

    fn sleep(&self, duration: Duration, cancel: &CancelToken) -> RtResult<()> {
        if cancel.wait(duration) {
            return Err(RtError::Cancelled(
                cancel.reason().unwrap_or(CancelReason::Shutdown),
            ));
        }
        Ok(())
    }

    fn schedule(&self, after: Duration, task: Task) -> Scheduled {
        let queue = timer_queue().clone();
        let id = {
            let mut state = relock(&queue.state);
            let id = state.next_id;
            state.next_id += 1;
            state.heap.push(Reverse((Instant::now() + after, id)));
            state.tasks.insert(id, task);
            id
        };
        queue.wake.notify_one();
        Scheduled::new(Box::new(move || {
            relock(&queue.state).tasks.remove(&id);
        }))
    }
}

// ---- the fake clock ----

struct FakeState {
    now_ms: u64,
    wall_ms: i64,
    tasks: Vec<(u64, u64, Task)>,
    next_id: u64,
}

struct FakeInner {
    state: Mutex<FakeState>,
    moved: Condvar,
}

/// A clock that only moves when the test calls [`FakeClock::advance`] (the port of fake timers).
#[derive(Clone)]
pub struct FakeClock {
    inner: Arc<FakeInner>,
}

impl FakeClock {
    /// A fake clock at monotonic time 0 and the given wall-clock time.
    pub fn new(wall_ms: i64) -> Self {
        FakeClock {
            inner: Arc::new(FakeInner {
                state: Mutex::new(FakeState {
                    now_ms: 0,
                    wall_ms,
                    tasks: Vec::new(),
                    next_id: 0,
                }),
                moved: Condvar::new(),
            }),
        }
    }

    /// Moves time forward, runs every task that became due (in due order, on this thread) and
    /// wakes sleepers. Tasks scheduled by a running task run too if they are already due.
    pub fn advance(&self, by: Duration) {
        let target = relock(&self.inner.state).now_ms + by.as_millis() as u64;
        loop {
            let task = {
                let mut state = relock(&self.inner.state);
                let next = state
                    .tasks
                    .iter()
                    .enumerate()
                    .filter(|(_, (due, _, _))| *due <= target)
                    .min_by_key(|(_, (due, id, _))| (*due, *id))
                    .map(|(index, _)| index);
                match next {
                    Some(index) => {
                        let (due, _, task) = state.tasks.remove(index);
                        let step = due.saturating_sub(state.now_ms);
                        state.now_ms += step;
                        state.wall_ms += step as i64;
                        Some(task)
                    }
                    None => {
                        let step = target.saturating_sub(state.now_ms);
                        state.now_ms += step;
                        state.wall_ms += step as i64;
                        None
                    }
                }
            };
            self.inner.moved.notify_all();
            match task {
                Some(task) => task(),
                None => return,
            }
        }
    }

    /// Number of threads' worth of pending timers (tasks not yet due); for test assertions.
    pub fn pending_tasks(&self) -> usize {
        relock(&self.inner.state).tasks.len()
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        relock(&self.inner.state).now_ms
    }

    fn wall_ms(&self) -> i64 {
        relock(&self.inner.state).wall_ms
    }

    fn sleep(&self, duration: Duration, cancel: &CancelToken) -> RtResult<()> {
        let inner = self.inner.clone();
        let _wake = cancel.on_cancel(move |_| {
            // Take the lock so a sleeper between its check and its wait cannot miss the wake-up.
            drop(relock(&inner.state));
            inner.moved.notify_all();
        });
        let mut state = relock(&self.inner.state);
        let target = state.now_ms + duration.as_millis() as u64;
        loop {
            if let Some(reason) = cancel.reason() {
                return Err(RtError::Cancelled(reason));
            }
            if state.now_ms >= target {
                return Ok(());
            }
            state = self
                .inner
                .moved
                .wait(state)
                .unwrap_or_else(|p| p.into_inner());
        }
    }

    fn schedule(&self, after: Duration, task: Task) -> Scheduled {
        let inner = self.inner.clone();
        let id = {
            let mut state = relock(&self.inner.state);
            let id = state.next_id;
            state.next_id += 1;
            let due = state.now_ms + after.as_millis() as u64;
            state.tasks.push((due, id, task));
            id
        };
        Scheduled::new(Box::new(move || {
            relock(&inner.state)
                .tasks
                .retain(|(_, task_id, _)| *task_id != id);
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn system_clock_runs_and_cancels_timers() {
        let clock = SystemClock::new();
        let fired = Arc::new(AtomicU64::new(0));
        let hit = fired.clone();
        let keep = clock.schedule(
            Duration::from_millis(20),
            Box::new(move || {
                hit.fetch_add(1, Ordering::SeqCst);
            }),
        );
        let hit = fired.clone();
        drop(clock.schedule(
            Duration::from_millis(20),
            Box::new(move || {
                hit.fetch_add(100, Ordering::SeqCst);
            }),
        ));
        clock
            .sleep(Duration::from_millis(120), &CancelToken::new())
            .unwrap();
        assert_eq!(fired.load(Ordering::SeqCst), 1);
        drop(keep);
        assert!(clock.wall_ms() > 1_600_000_000_000);
    }

    #[test]
    fn system_sleep_is_cancellable_and_deadlines_fire() {
        let clock = SystemClock::new();
        let token = CancelToken::new();
        let (deadline, _timer) = token.with_deadline(&clock, Duration::from_millis(20));
        let err = clock.sleep(Duration::from_secs(30), &deadline).unwrap_err();
        assert!(matches!(err, RtError::Cancelled(CancelReason::Timeout)));
        assert!(!token.is_cancelled());
    }

    #[test]
    fn fake_clock_orders_tasks_and_moves_only_on_advance() {
        let clock = FakeClock::new(1_000);
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for (label, after) in [("b", 200u64), ("a", 100), ("c", 900)] {
            let order = order.clone();
            handles.push(clock.schedule(
                Duration::from_millis(after),
                Box::new(move || {
                    order.lock().unwrap().push(label);
                }),
            ));
        }
        assert_eq!(clock.now_ms(), 0);
        clock.advance(Duration::from_millis(250));
        assert_eq!(*order.lock().unwrap(), vec!["a", "b"]);
        assert_eq!(
            (clock.now_ms(), clock.wall_ms(), clock.pending_tasks()),
            (250, 1_250, 1)
        );
        handles.clear();
        clock.advance(Duration::from_secs(5));
        assert_eq!(order.lock().unwrap().len(), 2);
    }

    #[test]
    fn fake_sleep_wakes_on_advance_and_on_cancel() {
        let clock = FakeClock::new(0);
        let sleeper = clock.clone();
        let worker = std::thread::spawn(move || {
            sleeper.sleep(Duration::from_millis(500), &CancelToken::new())
        });
        // The sleeper's target depends on when its thread starts, so advance until it returns.
        while !worker.is_finished() {
            clock.advance(Duration::from_millis(100));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(worker.join().unwrap().is_ok());
        assert!(clock.now_ms() >= 500);

        let token = CancelToken::new();
        let (sleeper, remote) = (clock.clone(), token.clone());
        let worker = std::thread::spawn(move || sleeper.sleep(Duration::from_secs(3600), &remote));
        std::thread::sleep(Duration::from_millis(20));
        token.cancel(CancelReason::User);
        assert!(worker.join().unwrap().unwrap_err().is_cancelled());
    }
}
