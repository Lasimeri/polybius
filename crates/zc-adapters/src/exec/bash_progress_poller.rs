//! Port of `apps/zcode-cli/packages/adapters/src/exec/bash-progress-poller.ts`: one shared
//! polling timer per period serves the progress reads of every running Bash command (by default
//! a single one-second poller).
//!
//! Differences from the TypeScript: a period's timer is a thread of `zc_rt::registry`; it calls
//! its subscribers one after the other (the original starts their asynchronous reads together
//! and skips a subscriber whose previous read is still running, which cannot happen here). A
//! subscriber's poll runs under its own gate, so once [`Unsubscribe::unsubscribe`] has returned
//! no poll of it is running or will run: a late read never reports after its command settled.
//! A failing poll (a panic) is caught and the other subscribers go on.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use zc_rt::CancelToken;

/// One poll: gets a function that says whether the subscription is still active.
pub type ProgressPoll = Box<dyn Fn(&dyn Fn() -> bool) + Send + Sync>;

struct Subscriber {
    id: u64,
    /// `true` while subscribed; polls run while holding it.
    gate: Mutex<bool>,
    poll: ProgressPoll,
}

struct PollingGroup {
    subscribers: Vec<Arc<Subscriber>>,
    stop: CancelToken,
}

struct Groups {
    next_id: u64,
    by_interval: HashMap<u64, PollingGroup>,
}

fn groups() -> &'static Mutex<Groups> {
    static GROUPS: OnceLock<Mutex<Groups>> = OnceLock::new();
    GROUPS.get_or_init(|| {
        Mutex::new(Groups {
            next_id: 0,
            by_interval: HashMap::new(),
        })
    })
}

fn lock_groups() -> std::sync::MutexGuard<'static, Groups> {
    groups()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Ends a subscription.
pub struct Unsubscribe {
    interval_ms: u64,
    subscriber: Arc<Subscriber>,
}

impl Unsubscribe {
    /// Removes the subscription; the period's timer stops with its last subscriber. Waits for a
    /// running poll of this subscription to finish. Calling it again does nothing.
    pub fn unsubscribe(&self) {
        {
            let mut groups = lock_groups();
            if let Some(group) = groups.by_interval.get_mut(&self.interval_ms) {
                let before = group.subscribers.len();
                group
                    .subscribers
                    .retain(|subscriber| subscriber.id != self.subscriber.id);
                // A stale subscription cleaned up twice must not delete a new poller of the
                // same period.
                if group.subscribers.len() != before && group.subscribers.is_empty() {
                    group.stop.cancel(zc_rt::CancelReason::Shutdown);
                    groups.by_interval.remove(&self.interval_ms);
                }
            }
        }
        *self
            .subscriber
            .gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = false;
    }
}

/// Adds `poll` to the timer of `interval_ms` (starting it when it is the first).
pub fn subscribe_bash_output_progress(interval_ms: u64, poll: ProgressPoll) -> Unsubscribe {
    let mut groups = lock_groups();
    groups.next_id += 1;
    let subscriber = Arc::new(Subscriber {
        id: groups.next_id,
        gate: Mutex::new(true),
        poll,
    });
    match groups.by_interval.get_mut(&interval_ms) {
        Some(group) => group.subscribers.push(subscriber.clone()),
        None => {
            let stop = CancelToken::new();
            groups.by_interval.insert(
                interval_ms,
                PollingGroup {
                    subscribers: vec![subscriber.clone()],
                    stop: stop.clone(),
                },
            );
            let name = format!("zc-bash-progress-{interval_ms}ms");
            let _handle = zc_rt::registry::spawn(&name, move || run_group(interval_ms, &stop));
        }
    }
    Unsubscribe {
        interval_ms,
        subscriber,
    }
}

fn run_group(interval_ms: u64, stop: &CancelToken) {
    let period = Duration::from_millis(interval_ms.max(1));
    loop {
        if stop.wait(period) {
            return;
        }
        let subscribers = {
            let groups = lock_groups();
            match groups.by_interval.get(&interval_ms) {
                Some(group) if !group.stop.is_cancelled() => group.subscribers.clone(),
                _ => return,
            }
        };
        for subscriber in subscribers {
            let gate = subscriber
                .gate
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !*gate {
                continue;
            }
            let active = || is_subscribed(interval_ms, subscriber.id);
            // A progress read is best effort; one failing file or callback must not stop the
            // shared progress of the other commands.
            let _ = catch_unwind(AssertUnwindSafe(|| (subscriber.poll)(&active)));
            drop(gate);
        }
    }
}

fn is_subscribed(interval_ms: u64, id: u64) -> bool {
    lock_groups()
        .by_interval
        .get(&interval_ms)
        .is_some_and(|group| {
            group
                .subscribers
                .iter()
                .any(|subscriber| subscriber.id == id)
        })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn subscribers_share_a_period_and_stop_being_called_after_unsubscribing() {
        let first = Arc::new(AtomicUsize::new(0));
        let second = Arc::new(AtomicUsize::new(0));
        let (a, b) = (first.clone(), second.clone());
        let one = subscribe_bash_output_progress(
            7,
            Box::new(move |active| {
                if active() {
                    a.fetch_add(1, Ordering::SeqCst);
                }
            }),
        );
        let two = subscribe_bash_output_progress(
            7,
            Box::new(move |_| {
                b.fetch_add(1, Ordering::SeqCst);
            }),
        );
        std::thread::sleep(Duration::from_millis(60));
        one.unsubscribe();
        let after = first.load(Ordering::SeqCst);
        assert!(after > 0 && second.load(Ordering::SeqCst) > 0);
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(first.load(Ordering::SeqCst), after);
        two.unsubscribe();
        two.unsubscribe();
        assert!(!lock_groups().by_interval.contains_key(&7));
    }
}
