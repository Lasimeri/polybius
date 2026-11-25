//! One-shot synchronisation: [`Latch`] (a flag that is set once) and [`Deferred`] (a promise with
//! a single value and a resolver).
//!
//! In the TypeScript code a `new Promise<void>(resolve => ...)` used as a gate becomes a
//! [`Latch`]; `Promise.withResolvers<T>()` and `new Promise<T>((resolve) => ...)` become
//! [`deferred`], which returns the [`Resolver`] and the [`Deferred`] it settles.
//!
//! Waiting blocks the calling thread and is cancellable: every wait takes a
//! [`CancelToken`] and returns `Err(RtError::Cancelled)` promptly after it fires. When the
//! awaited event and a cancelled token are both present, the event wins (a set latch and a
//! resolved deferred are reported as such), which matches how a mailbox delivers queued messages
//! before it reports cancellation.

use std::fmt;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::cancel::CancelToken;
use crate::error::{RtError, RtResult};

/// A mutex-guarded state with a condition variable that cancellation also wakes.
struct Gate<S> {
    state: Mutex<S>,
    changed: Condvar,
}

impl<S> Gate<S> {
    fn new(state: S) -> Arc<Gate<S>> {
        Arc::new(Gate {
            state: Mutex::new(state),
            changed: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, S> {
        // No code runs under this lock that can panic, so poisoning carries no meaning.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Wakes every waiter; called after a state change made under the lock.
    fn notify(&self) {
        self.changed.notify_all();
    }
}

impl<S: Send + 'static> Gate<S> {
    /// Waits until `ready` extracts a result from the state, `cancel` fires, or `limit` passes
    /// (never, for `None`). `Ok(None)` means the limit passed. `ready` is tried first, so a
    /// result that is already there wins over a cancelled token.
    fn wait_for<R>(
        self: &Arc<Self>,
        cancel: &CancelToken,
        limit: Option<Instant>,
        ready: &mut impl FnMut(&mut S) -> Option<R>,
    ) -> RtResult<Option<R>> {
        // Registered before the lock is taken: a token that is already cancelled runs the
        // callback at once, and the callback itself needs the lock.
        let waker = Arc::clone(self);
        let _wake = cancel.on_cancel(move |_| {
            // Taking the lock orders the notification after a waiter's check of the token and
            // before its sleep, so a waiter between the two cannot miss the wake-up.
            drop(waker.lock());
            waker.notify();
        });
        let mut state = self.lock();
        loop {
            if let Some(found) = ready(&mut state) {
                return Ok(Some(found));
            }
            if let Some(reason) = cancel.reason() {
                return Err(RtError::Cancelled(reason));
            }
            state = match limit {
                None => self
                    .changed
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
                Some(limit) => {
                    let now = Instant::now();
                    if now >= limit {
                        return Ok(None);
                    }
                    self.changed
                        .wait_timeout(state, limit - now)
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .0
                }
            };
        }
    }

    /// [`Gate::wait_for`] without a limit: returns the result or the cancellation.
    fn wait<R>(
        self: &Arc<Self>,
        cancel: &CancelToken,
        mut ready: impl FnMut(&mut S) -> Option<R>,
    ) -> RtResult<R> {
        loop {
            // With no limit the inner call returns only a result or an error; the loop is the
            // total form of that fact and runs once.
            if let Some(found) = self.wait_for(cancel, None, &mut ready)? {
                return Ok(found);
            }
        }
    }

    /// [`Gate::wait_for`] with a real-time limit (a limit too large to represent never ends).
    fn wait_timeout<R>(
        self: &Arc<Self>,
        cancel: &CancelToken,
        timeout: Duration,
        mut ready: impl FnMut(&mut S) -> Option<R>,
    ) -> RtResult<Option<R>> {
        self.wait_for(cancel, Instant::now().checked_add(timeout), &mut ready)
    }
}

// ---- Latch ----

/// A one-shot flag: once set it stays set, and every current and future waiter is released.
///
/// Cloning gives another handle to the same flag. This is the gate form of a TypeScript
/// `Promise<void>` that is resolved once and awaited by anyone.
#[derive(Clone)]
pub struct Latch {
    gate: Arc<Gate<bool>>,
}

impl Default for Latch {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Latch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Latch")
            .field("set", &self.is_set())
            .finish()
    }
}

impl Latch {
    /// A latch that is not set.
    pub fn new() -> Latch {
        Latch {
            gate: Gate::new(false),
        }
    }

    /// Sets the latch and releases every waiter. Setting an already set latch does nothing.
    pub fn set(&self) {
        self.try_set();
    }

    /// Sets the latch; true when this call was the one that set it, false when it was already
    /// set.
    pub fn try_set(&self) -> bool {
        let mut set = self.gate.lock();
        if *set {
            return false;
        }
        *set = true;
        drop(set);
        self.gate.notify();
        true
    }

    /// True once the latch is set.
    pub fn is_set(&self) -> bool {
        *self.gate.lock()
    }

    /// Blocks until the latch is set. `Err(Cancelled)` when `cancel` fires first; a latch that is
    /// already set returns `Ok` even if `cancel` has fired.
    pub fn wait(&self, cancel: &CancelToken) -> RtResult<()> {
        self.gate.wait(cancel, |set| (*set).then_some(()))
    }

    /// Like [`Latch::wait`] with a real-time limit: `Ok(true)` when the latch is set,
    /// `Ok(false)` when `timeout` passes first.
    pub fn wait_timeout(&self, timeout: Duration, cancel: &CancelToken) -> RtResult<bool> {
        let found = self
            .gate
            .wait_timeout(cancel, timeout, |set| (*set).then_some(()))?;
        Ok(found.is_some())
    }
}

// ---- Deferred ----

/// Where a [`Deferred`]'s value is in its life.
enum Slot<T> {
    /// Not resolved yet; a resolver is alive.
    Pending,
    /// Resolved; the value has not been taken.
    Ready(T),
    /// Resolved and the value was taken by a wait.
    Taken,
    /// Every resolver was dropped without resolving.
    Abandoned,
}

/// Owned by every clone of a [`Resolver`] through an `Arc`; its drop is the moment the last
/// resolver is gone.
struct ResolverCore<T> {
    gate: Arc<Gate<Slot<T>>>,
}

impl<T> Drop for ResolverCore<T> {
    fn drop(&mut self) {
        let mut slot = self.gate.lock();
        if matches!(*slot, Slot::Pending) {
            *slot = Slot::Abandoned;
            drop(slot);
            self.gate.notify();
        }
    }
}

/// The settling half of a promise: [`Resolver::resolve`] delivers the value to the
/// [`Deferred`]. Cloneable and usable from any thread; the [`Deferred`] reports
/// `Err(Closed)` once every clone is dropped without resolving.
pub struct Resolver<T> {
    core: Arc<ResolverCore<T>>,
}

impl<T> Clone for Resolver<T> {
    fn clone(&self) -> Self {
        Resolver {
            core: Arc::clone(&self.core),
        }
    }
}

impl<T> fmt::Debug for Resolver<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resolver")
            .field("state", &state_label(&self.core.gate))
            .finish()
    }
}

impl<T> Resolver<T> {
    /// Resolves the promise with `value`, like calling the `resolve` function of a JavaScript
    /// promise: the first call wins and later calls are ignored (the value is dropped). Use
    /// [`Resolver::try_resolve`] to learn whether this call won.
    pub fn resolve(&self, value: T) {
        // A late value is dropped here, outside the lock.
        drop(self.try_resolve(value));
    }

    /// Resolves the promise; `Err(value)` hands the value back when it was already resolved.
    pub fn try_resolve(&self, value: T) -> Result<(), T> {
        let mut slot = self.core.gate.lock();
        if !matches!(*slot, Slot::Pending) {
            return Err(value);
        }
        *slot = Slot::Ready(value);
        drop(slot);
        self.core.gate.notify();
        Ok(())
    }
}

/// The waiting half of a promise. [`Deferred::wait`] consumes it and returns the value.
pub struct Deferred<T> {
    gate: Arc<Gate<Slot<T>>>,
}

impl<T> fmt::Debug for Deferred<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Deferred")
            .field("state", &state_label(&self.gate))
            .finish()
    }
}

fn state_label<T>(gate: &Gate<Slot<T>>) -> &'static str {
    match *gate.lock() {
        Slot::Pending => "pending",
        Slot::Ready(_) | Slot::Taken => "resolved",
        Slot::Abandoned => "closed",
    }
}

/// Takes the value out of a slot: `None` while pending, `Err(Closed)` when no value will ever
/// come (every resolver dropped, or the value was already taken).
fn take_value<T>(slot: &mut Slot<T>) -> Option<RtResult<T>> {
    match std::mem::replace(slot, Slot::Taken) {
        Slot::Pending => {
            *slot = Slot::Pending;
            None
        }
        Slot::Ready(value) => Some(Ok(value)),
        Slot::Taken | Slot::Abandoned => Some(Err(RtError::Closed)),
    }
}

/// Creates a promise: the [`Resolver`] settles it, the [`Deferred`] waits for it (the port of
/// `Promise.withResolvers`).
pub fn deferred<T>() -> (Resolver<T>, Deferred<T>) {
    let gate = Gate::new(Slot::Pending);
    let resolver = Resolver {
        core: Arc::new(ResolverCore {
            gate: Arc::clone(&gate),
        }),
    };
    (resolver, Deferred { gate })
}

impl<T> Deferred<T> {
    /// True once the promise has been resolved (whether or not the value was taken yet).
    pub fn is_resolved(&self) -> bool {
        matches!(*self.gate.lock(), Slot::Ready(_) | Slot::Taken)
    }
}

impl<T: Send + 'static> Deferred<T> {
    /// Blocks until the promise is resolved and returns the value. `Err(Cancelled)` when
    /// `cancel` fires first, `Err(Closed)` when every resolver was dropped without resolving.
    /// A value that is already there is returned even if `cancel` has fired.
    pub fn wait(self, cancel: &CancelToken) -> RtResult<T> {
        self.gate.wait(cancel, take_value)?
    }

    /// Like [`Deferred::wait`] with a real-time limit and without consuming the promise:
    /// `Ok(None)` when `timeout` passes first (wait again later). After a value was returned the
    /// promise is spent and every further wait reports `Err(Closed)`.
    pub fn wait_timeout(&self, timeout: Duration, cancel: &CancelToken) -> RtResult<Option<T>> {
        match self.gate.wait_timeout(cancel, timeout, take_value)? {
            Some(outcome) => outcome.map(Some),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CancelReason;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    const SHORT: Duration = Duration::from_millis(20);

    #[test]
    fn latch_is_one_shot_and_clones_share_it() {
        let latch = Latch::new();
        let other = latch.clone();
        assert!(!latch.is_set());
        assert!(latch.try_set());
        assert!(!other.try_set());
        other.set();
        assert!(latch.is_set() && other.is_set());
        let never = CancelToken::new();
        latch.wait(&never).unwrap();
        other.wait(&never).unwrap();
        assert_eq!(format!("{latch:?}"), "Latch { set: true }");
    }

    #[test]
    fn latch_wait_blocks_until_another_thread_sets_it() {
        let latch = Latch::new();
        let remote = latch.clone();
        let before_set = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&before_set);
        let setter = thread::spawn(move || {
            thread::sleep(SHORT);
            flag.store(true, Ordering::SeqCst);
            remote.set();
        });
        latch.wait(&CancelToken::new()).unwrap();
        // The wait cannot have returned before the setter ran: the flag is stored before `set`.
        assert!(before_set.load(Ordering::SeqCst));
        assert!(latch.is_set());
        setter.join().unwrap();
    }

    #[test]
    fn latch_wait_returns_promptly_on_cancel_and_set_wins_over_cancel() {
        let latch = Latch::new();
        let token = CancelToken::new();
        let (waiting, remote) = (latch.clone(), token.clone());
        let waiter = thread::spawn(move || waiting.wait(&remote));
        thread::sleep(SHORT);
        token.cancel(CancelReason::User);
        let outcome = waiter.join().unwrap();
        assert!(matches!(
            outcome,
            Err(RtError::Cancelled(CancelReason::User))
        ));
        assert!(!latch.is_set());

        // The token is cancelled now: an unset latch fails at once, a set latch still succeeds.
        assert!(latch.wait(&token).unwrap_err().is_cancelled());
        latch.set();
        latch.wait(&token).unwrap();
    }

    #[test]
    fn latch_wait_timeout_reports_both_outcomes() {
        let latch = Latch::new();
        let never = CancelToken::new();
        assert!(
            !latch
                .wait_timeout(Duration::from_millis(10), &never)
                .unwrap()
        );
        latch.set();
        assert!(
            latch
                .wait_timeout(Duration::from_millis(10), &never)
                .unwrap()
        );
        let fresh = Latch::new();
        let token = CancelToken::new();
        token.cancel(CancelReason::Shutdown);
        let err = fresh
            .wait_timeout(Duration::from_secs(5), &token)
            .unwrap_err();
        assert!(matches!(err, RtError::Cancelled(CancelReason::Shutdown)));
    }

    #[test]
    fn latch_never_loses_a_wake_up_under_a_race() {
        for round in 0..300 {
            let latch = Latch::new();
            let token = CancelToken::new();
            let (waiting, remote) = (latch.clone(), token.clone());
            let waiter = thread::spawn(move || waiting.wait(&remote));
            let set_it = round % 2 == 0;
            if set_it {
                latch.set();
            } else {
                token.cancel(CancelReason::Superseded);
            }
            assert_eq!(waiter.join().unwrap().is_ok(), set_it, "round {round}");
        }
    }

    #[test]
    fn many_waiters_are_all_released_by_one_set() {
        let latch = Latch::new();
        let waiters: Vec<_> = (0..8)
            .map(|_| {
                let latch = latch.clone();
                thread::spawn(move || latch.wait(&CancelToken::new()))
            })
            .collect();
        thread::sleep(SHORT);
        latch.set();
        for waiter in waiters {
            assert!(waiter.join().unwrap().is_ok());
        }
    }

    #[test]
    fn deferred_delivers_a_value_resolved_before_and_after_the_wait_starts() {
        let (resolver, promise) = deferred::<String>();
        assert!(!promise.is_resolved());
        resolver.resolve("early".to_owned());
        assert!(promise.is_resolved());
        assert_eq!(promise.wait(&CancelToken::new()).unwrap(), "early");

        let (resolver, promise) = deferred::<u32>();
        let worker = thread::spawn(move || {
            thread::sleep(SHORT);
            resolver.resolve(42);
        });
        assert_eq!(promise.wait(&CancelToken::new()).unwrap(), 42);
        worker.join().unwrap();
    }

    #[test]
    fn first_resolve_wins_and_a_late_value_comes_back() {
        let (resolver, promise) = deferred::<&'static str>();
        let second = resolver.clone();
        assert_eq!(resolver.try_resolve("first"), Ok(()));
        assert_eq!(second.try_resolve("second"), Err("second"));
        second.resolve("third");
        assert_eq!(promise.wait(&CancelToken::new()).unwrap(), "first");
    }

    #[test]
    fn dropping_every_resolver_unresolved_closes_the_promise() {
        let (resolver, promise) = deferred::<u8>();
        let clone = resolver.clone();
        drop(resolver);
        assert!(!promise.is_resolved());
        let waiter = thread::spawn(move || promise.wait(&CancelToken::new()));
        thread::sleep(SHORT);
        drop(clone);
        assert!(matches!(waiter.join().unwrap(), Err(RtError::Closed)));

        // Dropped after resolving: the value is still delivered.
        let (resolver, promise) = deferred::<u8>();
        resolver.resolve(5);
        drop(resolver);
        assert_eq!(promise.wait(&CancelToken::new()).unwrap(), 5);
    }

    #[test]
    fn deferred_wait_is_cancellable_and_a_resolved_value_beats_a_cancelled_token() {
        let (resolver, promise) = deferred::<u8>();
        let token = CancelToken::new();
        let remote = token.clone();
        let canceller = thread::spawn(move || {
            thread::sleep(SHORT);
            remote.cancel(CancelReason::User);
        });
        let err = promise.wait(&token).unwrap_err();
        assert!(matches!(err, RtError::Cancelled(CancelReason::User)));
        canceller.join().unwrap();

        let (resolver_two, promise_two) = deferred::<u8>();
        resolver_two.resolve(9);
        assert_eq!(promise_two.wait(&token).unwrap(), 9);
        drop(resolver);
    }

    #[test]
    fn wait_timeout_can_be_repeated_until_the_value_arrives_then_the_promise_is_spent() {
        let (resolver, promise) = deferred::<u8>();
        let never = CancelToken::new();
        assert_eq!(
            promise
                .wait_timeout(Duration::from_millis(10), &never)
                .unwrap(),
            None
        );
        resolver.resolve(3);
        assert_eq!(
            promise
                .wait_timeout(Duration::from_millis(10), &never)
                .unwrap(),
            Some(3)
        );
        assert!(promise.is_resolved());
        let again = promise.wait_timeout(Duration::from_millis(10), &never);
        assert!(matches!(again, Err(RtError::Closed)));
        assert!(matches!(promise.wait(&never), Err(RtError::Closed)));
    }

    #[test]
    fn resolving_after_the_deferred_is_gone_is_harmless() {
        let (resolver, promise) = deferred::<Vec<u8>>();
        drop(promise);
        assert_eq!(resolver.try_resolve(vec![1, 2, 3]), Ok(()));
        resolver.resolve(vec![4]);
    }

    #[test]
    fn deferred_never_loses_a_wake_up_under_a_race() {
        for round in 0..300 {
            let (resolver, promise) = deferred::<usize>();
            let token = CancelToken::new();
            let remote = token.clone();
            let waiter = thread::spawn(move || promise.wait(&remote));
            match round % 3 {
                0 => resolver.resolve(round),
                1 => drop(resolver),
                _ => {
                    token.cancel(CancelReason::Shutdown);
                    drop(resolver);
                }
            }
            let outcome = waiter.join().unwrap();
            match round % 3 {
                0 => assert_eq!(outcome.unwrap(), round),
                1 => assert!(matches!(outcome, Err(RtError::Closed)), "round {round}"),
                _ => assert!(outcome.is_err(), "round {round}"),
            }
        }
    }

    #[test]
    fn debug_output_names_the_state() {
        let (resolver, promise) = deferred::<u8>();
        assert_eq!(format!("{promise:?}"), "Deferred { state: \"pending\" }");
        resolver.resolve(1);
        assert_eq!(format!("{resolver:?}"), "Resolver { state: \"resolved\" }");
        let (lost, closed) = deferred::<u8>();
        drop(lost);
        assert_eq!(format!("{closed:?}"), "Deferred { state: \"closed\" }");
    }
}
