//! The thread registry: every thread of the program that runs on its own is started here, with a
//! name, and is joined at shutdown (docs/PORTING.md, "Concurrency": no detached anonymous
//! threads).
//!
//! [`spawn`] starts a named thread and returns a [`Handle`] for its result. The registry owns the
//! operating-system join handle, so a thread whose [`Handle`] was dropped is still joined by
//! [`shutdown`]. [`live`] lists the names of the threads that are still running, which is what a
//! shutdown log or a hang report wants to print.
//!
//! The module functions use one process-wide [`Registry`]; a separate [`Registry::new`] exists
//! for code that wants its own accounting (and for tests, which would otherwise see each other's
//! threads). Scoped threads ([`crate::par`]) are joined before their call returns and are not
//! entered here, and the timer thread of [`crate::SystemClock`] belongs to the clock.
//!
//! A panic in a thread's closure does not unwind into the registry: it is caught, kept, and
//! returned by [`Handle::join`] as the `Err` of [`std::thread::Result`], like `std`'s own join.

use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::error::RtResult;

fn relock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One registered thread.
struct Entry {
    id: u64,
    name: String,
    /// Set (under the table lock) as the last act of the thread's body.
    done: Arc<AtomicBool>,
    join: JoinHandle<()>,
}

struct Table {
    next_id: u64,
    entries: Vec<Entry>,
}

impl Table {
    /// Removes the entries whose thread has finished and returns their join handles.
    fn take_finished(&mut self) -> Vec<JoinHandle<()>> {
        let (finished, running): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|entry| entry.done.load(Ordering::SeqCst));
        self.entries = running;
        finished.into_iter().map(|entry| entry.join).collect()
    }
}

struct Inner {
    table: Mutex<Table>,
    /// Notified whenever a thread finishes or an entry is removed.
    changed: Condvar,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Table> {
        relock(&self.table)
    }

    /// The last act of a thread's body: flag it finished and wake `shutdown`.
    fn mark_finished(&self, done: &AtomicBool) {
        {
            let _table = self.lock();
            done.store(true, Ordering::SeqCst);
        }
        self.changed.notify_all();
    }

    /// Removes the entry `id` (if it is still there) and joins its thread.
    fn reap(&self, id: u64) {
        let entry = {
            let mut table = self.lock();
            table
                .entries
                .iter()
                .position(|entry| entry.id == id)
                .map(|at| table.entries.remove(at))
        };
        if let Some(entry) = entry {
            join_quietly(vec![entry.join]);
            self.changed.notify_all();
        }
    }
}

/// Joins threads whose body has completed. A panic can only come from the drop of a result that
/// nobody took, and carries nothing the caller could act on.
fn join_quietly(handles: Vec<JoinHandle<()>>) {
    for handle in handles {
        let _ = handle.join();
    }
}

/// Where a thread leaves its result for [`Handle::join`].
struct ResultSlot<T> {
    value: Mutex<Option<thread::Result<T>>>,
    ready: Condvar,
}

impl<T> ResultSlot<T> {
    fn fill(&self, outcome: thread::Result<T>) {
        *relock(&self.value) = Some(outcome);
        self.ready.notify_all();
    }

    fn wait(&self) -> thread::Result<T> {
        let mut value = relock(&self.value);
        loop {
            if let Some(outcome) = value.take() {
                return outcome;
            }
            value = self
                .ready
                .wait(value)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

/// A set of named threads that are joined together. Cloning gives another handle to the same set.
#[derive(Clone)]
pub struct Registry {
    inner: Arc<Inner>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Registry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registry")
            .field("live", &self.live())
            .finish()
    }
}

impl Registry {
    /// An empty registry, independent of the process-wide one.
    pub fn new() -> Registry {
        Registry {
            inner: Arc::new(Inner {
                table: Mutex::new(Table {
                    next_id: 0,
                    entries: Vec::new(),
                }),
                changed: Condvar::new(),
            }),
        }
    }

    /// The process-wide registry used by [`spawn`], [`shutdown`] and [`live`].
    pub fn global() -> &'static Registry {
        static GLOBAL: OnceLock<Registry> = OnceLock::new();
        GLOBAL.get_or_init(Registry::new)
    }

    /// Starts a thread named `name` running `f` (see [`spawn`]).
    ///
    /// # Panics
    ///
    /// When the operating system cannot create the thread, like [`std::thread::spawn`]; use
    /// [`Registry::try_spawn`] to handle that case.
    pub fn spawn<T: Send + 'static>(
        &self,
        name: &str,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Handle<T> {
        match self.try_spawn(name, f) {
            Ok(handle) => handle,
            Err(err) => panic!("zc-rt: cannot start the thread {name:?}: {err}"),
        }
    }

    /// Starts a thread named `name` running `f`; `Err` when the operating system refuses.
    pub fn try_spawn<T: Send + 'static>(
        &self,
        name: &str,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> RtResult<Handle<T>> {
        // A NUL cannot be part of an operating-system thread name.
        let name = name.replace('\0', "?");
        // Entries of threads that have finished are joined first, so a program that starts many
        // short threads does not accumulate them.
        let finished = self.inner.lock().take_finished();
        join_quietly(finished);

        let slot = Arc::new(ResultSlot {
            value: Mutex::new(None),
            ready: Condvar::new(),
        });
        let done = Arc::new(AtomicBool::new(false));
        // The table stays locked across the OS call so that `live` and `shutdown` never see a
        // thread that is running but not yet entered. Thread creation waits for nothing the new
        // thread does, and the new thread only needs this lock after its closure has run.
        let mut table = self.inner.lock();
        let id = table.next_id;
        table.next_id += 1;
        let body = {
            let (slot, done, owner) = (
                Arc::clone(&slot),
                Arc::clone(&done),
                Arc::clone(&self.inner),
            );
            move || {
                let outcome = panic::catch_unwind(AssertUnwindSafe(f));
                slot.fill(outcome);
                owner.mark_finished(&done);
            }
        };
        let join = thread::Builder::new().name(name.clone()).spawn(body)?;
        table.entries.push(Entry {
            id,
            name: name.clone(),
            done: Arc::clone(&done),
            join,
        });
        drop(table);
        Ok(Handle {
            owner: Arc::clone(&self.inner),
            id,
            name,
            done,
            slot,
        })
    }

    /// Joins every finished thread, waits up to `grace` (real time) for the others and returns
    /// how many are still running. Zero means every registered thread has been joined.
    ///
    /// A registered thread must not call this on its own registry: it would count itself as
    /// running. Threads started after the call are not covered by it.
    pub fn shutdown(&self, grace: Duration) -> usize {
        let limit = Instant::now().checked_add(grace);
        let mut table = self.inner.lock();
        loop {
            let finished = table.take_finished();
            if !finished.is_empty() {
                drop(table);
                join_quietly(finished);
                table = self.inner.lock();
                continue;
            }
            let running = table.entries.len();
            if running == 0 {
                return 0;
            }
            table = match limit {
                None => self
                    .inner
                    .changed
                    .wait(table)
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
                Some(limit) => {
                    let now = Instant::now();
                    if now >= limit {
                        return running;
                    }
                    self.inner
                        .changed
                        .wait_timeout(table, limit - now)
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .0
                }
            };
        }
    }

    /// The names of the threads that are still running, in the order they were started.
    pub fn live(&self) -> Vec<String> {
        self.inner
            .lock()
            .entries
            .iter()
            .filter(|entry| !entry.done.load(Ordering::SeqCst))
            .map(|entry| entry.name.clone())
            .collect()
    }
}

/// The result side of a registered thread. Dropping it detaches nothing: the registry still owns
/// the thread and joins it at [`shutdown`]; the result is simply discarded.
pub struct Handle<T> {
    owner: Arc<Inner>,
    id: u64,
    name: String,
    done: Arc<AtomicBool>,
    slot: Arc<ResultSlot<T>>,
}

impl<T> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handle")
            .field("name", &self.name)
            .field("finished", &self.is_finished())
            .finish()
    }
}

impl<T> Handle<T> {
    /// The thread's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// True once the thread's closure has returned (or panicked).
    pub fn is_finished(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }

    /// Waits for the thread to end and returns what its closure returned, or the panic payload
    /// if it panicked (the same contract as [`std::thread::JoinHandle::join`]). The thread is
    /// removed from the registry. This wait does not take a cancel token: tell the thread to
    /// stop through the token it was given, then join it.
    pub fn join(self) -> thread::Result<T> {
        let outcome = self.slot.wait();
        self.owner.reap(self.id);
        outcome
    }
}

/// Starts a thread named `name` running `f` in the process-wide registry and returns the
/// [`Handle`] of its result. Every thread of the program that runs on its own is started this
/// way.
///
/// # Panics
///
/// When the operating system cannot create the thread, like [`std::thread::spawn`]; use
/// [`Registry::try_spawn`] on [`Registry::global`] to handle that case.
pub fn spawn<T: Send + 'static>(name: &str, f: impl FnOnce() -> T + Send + 'static) -> Handle<T> {
    Registry::global().spawn(name, f)
}

/// Joins every finished thread of the process-wide registry, waits up to `grace` for the rest
/// and returns how many are still running (see [`Registry::shutdown`]).
pub fn shutdown(grace: Duration) -> usize {
    Registry::global().shutdown(grace)
}

/// The names of the threads of the process-wide registry that are still running.
pub fn live() -> Vec<String> {
    Registry::global().live()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cancel::CancelToken;
    use crate::latch::Latch;
    use std::sync::atomic::AtomicUsize;

    const PATIENCE: Duration = Duration::from_secs(10);

    /// A thread body that parks until `gate` is set (bounded, so a bug cannot hang the suite).
    fn parked(gate: &Latch) -> impl FnOnce() -> bool + Send + 'static {
        let gate = gate.clone();
        move || {
            gate.wait_timeout(PATIENCE, &CancelToken::new())
                .unwrap_or(false)
        }
    }

    #[test]
    fn the_thread_gets_its_name_and_join_returns_the_value() {
        let registry = Registry::new();
        let handle = registry.spawn("reg-test-name", || {
            thread::current().name().map(str::to_owned)
        });
        assert_eq!(handle.name(), "reg-test-name");
        assert_eq!(handle.join().unwrap().as_deref(), Some("reg-test-name"));
        assert!(registry.live().is_empty());
    }

    #[test]
    fn live_lists_running_threads_in_start_order_until_they_finish() {
        let registry = Registry::new();
        let gate = Latch::new();
        let handles: Vec<_> = ["live-a", "live-b", "live-c"]
            .iter()
            .map(|n| registry.spawn(n, parked(&gate)))
            .collect();
        assert_eq!(registry.live(), vec!["live-a", "live-b", "live-c"]);
        assert!(handles.iter().all(|handle| !handle.is_finished()));
        gate.set();
        for handle in handles {
            assert!(handle.join().unwrap());
        }
        assert!(registry.live().is_empty());
        assert_eq!(registry.shutdown(Duration::ZERO), 0);
    }

    #[test]
    fn a_panic_is_returned_by_join_with_its_payload() {
        let registry = Registry::new();
        let handle = registry.spawn("reg-panics", || -> u8 { panic!("registry test boom") });
        let payload = handle.join().unwrap_err();
        assert_eq!(payload.downcast_ref::<&str>(), Some(&"registry test boom"));
        assert!(registry.live().is_empty());
        assert_eq!(registry.shutdown(Duration::ZERO), 0);
    }

    #[test]
    fn shutdown_reports_stragglers_then_waits_for_threads_that_finish_within_grace() {
        let registry = Registry::new();
        let gate = Latch::new();
        let handle = registry.spawn("straggler", parked(&gate));
        assert_eq!(registry.shutdown(Duration::from_millis(20)), 1);
        assert_eq!(registry.live(), vec!["straggler"]);

        let releaser = {
            let gate = gate.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(30));
                gate.set();
            })
        };
        assert_eq!(registry.shutdown(PATIENCE), 0);
        releaser.join().unwrap();
        // The registry already joined the thread; the result is still there.
        assert!(handle.join().unwrap());
    }

    #[test]
    fn dropped_handles_are_still_joined_by_shutdown() {
        let registry = Registry::new();
        let counter = Arc::new(AtomicUsize::new(0));
        for number in 0..6 {
            let counter = Arc::clone(&counter);
            drop(registry.spawn(&format!("detached-{number}"), move || {
                thread::sleep(Duration::from_millis(5));
                counter.fetch_add(1, Ordering::SeqCst);
            }));
        }
        assert_eq!(registry.shutdown(PATIENCE), 0);
        assert_eq!(counter.load(Ordering::SeqCst), 6);
        assert!(registry.inner.lock().entries.is_empty());
    }

    #[test]
    fn finished_threads_are_reaped_by_the_next_spawn() {
        let registry = Registry::new();
        let handles: Vec<_> = (0..5)
            .map(|n| registry.spawn(&format!("quick-{n}"), || ()))
            .collect();
        let started = Instant::now();
        while handles.iter().any(|handle| !handle.is_finished()) && started.elapsed() < PATIENCE {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(handles.iter().all(|handle| handle.is_finished()));
        // Each spawn reaps the threads that had finished by then, so how many of the five are
        // still in the table depends on timing: at least the last one, at most all of them.
        let before = registry.inner.lock().entries.len();
        assert!((1..=5).contains(&before), "table holds {before} entries");
        let gate = Latch::new();
        let last = registry.spawn("reaper", parked(&gate));
        assert_eq!(registry.inner.lock().entries.len(), 1);
        assert_eq!(registry.live(), vec!["reaper"]);
        gate.set();
        assert!(last.join().unwrap());
        for handle in handles {
            handle.join().unwrap();
        }
    }

    #[test]
    fn registries_are_independent_and_clones_share_one_set() {
        let (one, two) = (Registry::new(), Registry::new());
        let gate = Latch::new();
        let handle = one.spawn("only-in-one", parked(&gate));
        assert_eq!(one.clone().live(), vec!["only-in-one"]);
        assert!(two.live().is_empty());
        assert_eq!(two.shutdown(Duration::ZERO), 0);
        gate.set();
        assert!(handle.join().unwrap());
    }

    #[test]
    fn a_name_with_a_nul_byte_does_not_panic() {
        let registry = Registry::new();
        let handle = registry.spawn("a\0b", || thread::current().name().map(str::to_owned));
        assert_eq!(handle.name(), "a?b");
        assert_eq!(handle.join().unwrap().as_deref(), Some("a?b"));
    }

    #[test]
    fn try_spawn_returns_a_handle_and_debug_names_the_thread() {
        let registry = Registry::new();
        let gate = Latch::new();
        let handle = registry.try_spawn("tried", parked(&gate)).unwrap();
        assert_eq!(
            format!("{handle:?}"),
            "Handle { name: \"tried\", finished: false }"
        );
        assert_eq!(format!("{registry:?}"), "Registry { live: [\"tried\"] }");
        gate.set();
        assert!(handle.join().unwrap());
    }

    #[test]
    fn results_that_are_not_clone_or_sync_travel_through_join() {
        let registry = Registry::new();
        let handle = registry.spawn("owned-result", || std::cell::RefCell::new(vec![1, 2, 3]));
        assert_eq!(handle.join().unwrap().into_inner(), vec![1, 2, 3]);
    }

    #[test]
    fn the_module_functions_use_the_process_wide_registry() {
        let gate = Latch::new();
        let handle = spawn("registry-global-probe", parked(&gate));
        assert!(live().iter().any(|name| name == "registry-global-probe"));
        assert!(
            Registry::global()
                .live()
                .iter()
                .any(|name| name == "registry-global-probe")
        );
        gate.set();
        assert!(handle.join().unwrap());
        assert!(!live().iter().any(|name| name == "registry-global-probe"));
        // Other tests may have threads in the global registry: only its type is checked here.
        let _still_running: usize = shutdown(Duration::ZERO);
    }
}
