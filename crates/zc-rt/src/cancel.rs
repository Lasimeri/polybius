//! Cancellation tokens: the port's replacement for `AbortController` / `AbortSignal`.
//!
//! A token is cancelled at most once, with a reason. Children are cancelled with their parent.
//! Callbacks registered with [`CancelToken::on_cancel`] run exactly once, on the cancelling
//! thread, outside every lock of this module. Blocking code waits with [`CancelToken::wait`].

use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::Duration;

use crate::clock::{Clock, Scheduled};
use crate::error::{CancelReason, RtError, RtResult};

type Callback = Box<dyn FnOnce(&CancelReason) + Send>;

struct State {
    reason: Option<CancelReason>,
    callbacks: Vec<(u64, Callback)>,
    next_id: u64,
}

struct Inner {
    state: Mutex<State>,
    changed: Condvar,
}

fn lock(inner: &Inner) -> MutexGuard<'_, State> {
    // A panic inside a callback never happens under this lock, so poisoning carries no meaning.
    inner
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A cloneable handle to one cancellation state.
#[derive(Clone)]
pub struct CancelToken {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for CancelToken {
    /// Prints the observable state only: whether the token is cancelled.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CancelToken")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

/// Unregisters an `on_cancel` callback when dropped (if it has not run yet).
pub struct CancelGuard {
    inner: Weak<Inner>,
    id: u64,
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            lock(&inner).callbacks.retain(|(id, _)| *id != self.id);
        }
    }
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelToken {
    /// A fresh token that is not cancelled.
    pub fn new() -> Self {
        CancelToken {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    reason: None,
                    callbacks: Vec::new(),
                    next_id: 0,
                }),
                changed: Condvar::new(),
            }),
        }
    }

    /// Cancels the token. Returns false when it was already cancelled (the first reason stays).
    pub fn cancel(&self, reason: CancelReason) -> bool {
        let callbacks = {
            let mut state = lock(&self.inner);
            if state.reason.is_some() {
                return false;
            }
            state.reason = Some(reason.clone());
            std::mem::take(&mut state.callbacks)
        };
        self.inner.changed.notify_all();
        for (_, callback) in callbacks {
            callback(&reason);
        }
        true
    }

    /// True once the token is cancelled.
    pub fn is_cancelled(&self) -> bool {
        lock(&self.inner).reason.is_some()
    }

    /// The cancellation reason, if cancelled.
    pub fn reason(&self) -> Option<CancelReason> {
        lock(&self.inner).reason.clone()
    }

    /// `Err(RtError::Cancelled)` once the token is cancelled. Call it at every loop boundary.
    pub fn check(&self) -> RtResult<()> {
        match self.reason() {
            Some(reason) => Err(RtError::Cancelled(reason)),
            None => Ok(()),
        }
    }

    /// Runs `callback` when the token is cancelled (immediately if it already is). The callback
    /// must be quick and must not block: its usual job is to shut a socket, kill a child or
    /// post a message. Dropping the guard unregisters a callback that has not run.
    pub fn on_cancel(&self, callback: impl FnOnce(&CancelReason) + Send + 'static) -> CancelGuard {
        let mut state = lock(&self.inner);
        if let Some(reason) = state.reason.clone() {
            drop(state);
            callback(&reason);
            return CancelGuard {
                inner: Weak::new(),
                id: 0,
            };
        }
        let id = state.next_id;
        state.next_id += 1;
        state.callbacks.push((id, Box::new(callback)));
        CancelGuard {
            inner: Arc::downgrade(&self.inner),
            id,
        }
    }

    /// A token that is cancelled when this one is, and can also be cancelled on its own.
    pub fn child(&self) -> CancelToken {
        let child = CancelToken::new();
        let weak = Arc::downgrade(&child.inner);
        let guard = self.on_cancel(move |reason| {
            if let Some(inner) = weak.upgrade() {
                CancelToken { inner }.cancel(reason.clone());
            }
        });
        // The link lives as long as the parent: a child that is dropped only leaves a dead weak
        // reference behind, which the parent discards when it is cancelled or dropped.
        std::mem::forget(guard);
        child
    }

    /// A token cancelled as soon as any of `tokens` is (the port of `AbortSignal.any`).
    pub fn any(tokens: &[CancelToken]) -> CancelToken {
        let merged = CancelToken::new();
        for token in tokens {
            let weak = Arc::downgrade(&merged.inner);
            let guard = token.on_cancel(move |reason| {
                if let Some(inner) = weak.upgrade() {
                    CancelToken { inner }.cancel(reason.clone());
                }
            });
            std::mem::forget(guard);
        }
        merged
    }

    /// A child token that `clock` cancels with [`CancelReason::Timeout`] after `after` (the port
    /// of `AbortSignal.timeout` combined with a parent signal). The returned [`Scheduled`]
    /// handle cancels the timer when dropped; keep it alive as long as the deadline applies.
    pub fn with_deadline(&self, clock: &dyn Clock, after: Duration) -> (CancelToken, Scheduled) {
        let child = self.child();
        let target = child.clone();
        let timer = clock.schedule(
            after,
            Box::new(move || {
                target.cancel(CancelReason::Timeout);
            }),
        );
        (child, timer)
    }

    /// Blocks until the token is cancelled or `timeout` passes (real time). Returns true when
    /// cancelled. Code that must be testable with a fake clock uses [`Clock::sleep`] instead.
    pub fn wait(&self, timeout: Duration) -> bool {
        let state = lock(&self.inner);
        let (state, _) = self
            .inner
            .changed
            .wait_timeout_while(state, timeout, |state| state.reason.is_none())
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.reason.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    #[test]
    fn debug_prints_the_cancelled_flag() {
        let token = CancelToken::new();
        assert_eq!(format!("{token:?}"), "CancelToken { cancelled: false }");
        token.cancel(CancelReason::User);
        assert_eq!(format!("{token:?}"), "CancelToken { cancelled: true }");
    }

    #[test]
    fn first_reason_wins_and_callbacks_run_once() {
        let token = CancelToken::new();
        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        let _guard = token.on_cancel(move |reason| {
            assert_eq!(*reason, CancelReason::User);
            seen.fetch_add(1, Ordering::SeqCst);
        });
        assert!(token.check().is_ok());
        assert!(token.cancel(CancelReason::User));
        assert!(!token.cancel(CancelReason::Timeout));
        assert_eq!(token.reason(), Some(CancelReason::User));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert!(token.check().unwrap_err().is_cancelled());
    }

    #[test]
    fn dropped_guard_does_not_fire_and_late_registration_fires_at_once() {
        let token = CancelToken::new();
        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        drop(token.on_cancel(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
        }));
        token.cancel(CancelReason::Shutdown);
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        let seen = hits.clone();
        let _guard = token.on_cancel(move |_| {
            seen.fetch_add(10, Ordering::SeqCst);
        });
        assert_eq!(hits.load(Ordering::SeqCst), 10);
    }

    #[test]
    fn children_and_any_follow_their_sources_but_not_the_reverse() {
        let parent = CancelToken::new();
        let child = parent.child();
        let other = CancelToken::new();
        let merged = CancelToken::any(&[child.clone(), other.clone()]);
        child.cancel(CancelReason::Superseded);
        assert!(!parent.is_cancelled());
        assert_eq!(merged.reason(), Some(CancelReason::Superseded));
        let second = parent.child();
        parent.cancel(CancelReason::User);
        assert_eq!(second.reason(), Some(CancelReason::User));
        assert!(!other.is_cancelled());
    }

    #[test]
    fn wait_returns_early_on_cancel() {
        let token = CancelToken::new();
        let remote = token.clone();
        let started = Instant::now();
        let worker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            remote.cancel(CancelReason::User);
        });
        assert!(token.wait(Duration::from_secs(10)));
        assert!(started.elapsed() < Duration::from_secs(5));
        worker.join().unwrap();
        assert!(!CancelToken::new().wait(Duration::from_millis(5)));
    }
}
