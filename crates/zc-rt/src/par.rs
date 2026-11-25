//! Bounded parallel map: the port of `Promise.all(items.map(f))` with a concurrency limit.
//!
//! The work runs on scoped threads ([`std::thread::scope`]), so `f` may borrow from the caller's
//! stack and every thread is joined before the call returns. They cannot outlive the call and
//! are therefore not entered in [`crate::registry`] (which is for threads that run on their
//! own). Items are handed out in input order; results come back in input order.
//!
//! The calling thread is one of the workers: `limit` is the number of items running at once,
//! counting the caller, and a `limit` of 1 runs everything on the calling thread without
//! spawning. A panic in `f` stops the hand-out of further items, lets the running items finish
//! and is then re-raised on the calling thread with its original payload.

use std::convert::Infallible;
use std::panic::resume_unwind;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread;

fn relock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Sets the stop flag when the worker that owns it unwinds, so the other workers stop taking
/// items after a panic.
struct StopOnPanic<'a>(&'a AtomicBool);

impl Drop for StopOnPanic<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0.store(true, Ordering::Release);
        }
    }
}

/// Applies `f` to every item with at most `limit` calls running at once and returns the results
/// in input order (the port of `Promise.all` over a concurrency-limited `map`).
///
/// A `limit` of 0 is treated as 1. An empty input returns an empty vector without running
/// anything. If `f` panics, no further items are started and the panic is re-raised here once
/// the running calls have finished.
pub fn par_map<T: Send, R: Send>(items: Vec<T>, limit: usize, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    match par_try_map(items, limit, |item| Ok::<R, Infallible>(f(item))) {
        Ok(results) => results,
        Err(never) => match never {},
    }
}

/// Like [`par_map`] for a fallible `f`: after the first `Err` no further items are handed out,
/// the calls already running finish, and the `Err` of the lowest input index that failed is
/// returned. At `limit` 1 that is exactly the first error of a sequential loop; at a higher
/// limit it is the first in input order among the items that ran, which keeps the outcome
/// independent of thread timing for a given set of failures.
///
/// `Ok` holds one result per item, in input order. A `limit` of 0 is treated as 1; an empty
/// input returns `Ok(vec![])`.
pub fn par_try_map<T: Send, R: Send, E: Send>(
    items: Vec<T>,
    limit: usize,
    f: impl Fn(T) -> Result<R, E> + Sync,
) -> Result<Vec<R>, E> {
    let total = items.len();
    if total == 0 {
        return Ok(Vec::new());
    }
    let workers = limit.max(1).min(total);
    let queue = Mutex::new(items.into_iter().enumerate());
    let stop = AtomicBool::new(false);

    // One worker's whole life: take the next item, run it, keep (index, outcome).
    let work = || {
        let _stop_on_panic = StopOnPanic(&stop);
        let mut done: Vec<(usize, Result<R, E>)> = Vec::new();
        while !stop.load(Ordering::Acquire) {
            let next = relock(&queue).next();
            let Some((index, item)) = next else { break };
            let outcome = f(item);
            if outcome.is_err() {
                stop.store(true, Ordering::Release);
            }
            done.push((index, outcome));
        }
        done
    };

    let (mut finished, panic_payload) = thread::scope(|scope| {
        let mut helpers = Vec::new();
        for number in 1..workers {
            let spawned = thread::Builder::new()
                .name(format!("zc-par-{number}"))
                .spawn_scoped(scope, work);
            match spawned {
                Ok(helper) => helpers.push(helper),
                // Out of threads: the workers already started and this thread do the rest.
                Err(_) => break,
            }
        }
        let mut finished = work();
        let mut panic_payload = None;
        for helper in helpers {
            match helper.join() {
                Ok(part) => finished.extend(part),
                Err(payload) => {
                    panic_payload.get_or_insert(payload);
                }
            }
        }
        (finished, panic_payload)
    });
    if let Some(payload) = panic_payload {
        resume_unwind(payload);
    }

    // The items that ran are a prefix of the input (they are handed out in order and every one
    // that was handed out finished), so the first `Err` in index order is the lowest failure and
    // without an `Err` the vector holds every item.
    finished.sort_unstable_by_key(|(index, _)| *index);
    let mut results = Vec::with_capacity(total);
    for (_, outcome) in finished {
        results.push(outcome?);
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    #[test]
    fn results_come_back_in_input_order_whatever_the_finishing_order() {
        let items: Vec<u64> = (0..24).collect();
        let squares = par_map(items, 5, |n| {
            // Early items sleep longest, so they finish last.
            thread::sleep(Duration::from_millis(24u64.saturating_sub(n) / 4));
            n * n
        });
        assert_eq!(squares, (0..24u64).map(|n| n * n).collect::<Vec<_>>());
    }

    #[test]
    fn never_more_than_limit_run_at_once_and_the_limit_is_reached() {
        let running = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let limit = 3;
        let out = par_map((0..12).collect(), limit, |n: usize| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            // Hold the slot until the other workers have arrived (bounded wait).
            let started = Instant::now();
            while running.load(Ordering::SeqCst) < limit
                && started.elapsed() < Duration::from_millis(150)
            {
                thread::sleep(Duration::from_millis(1));
            }
            thread::sleep(Duration::from_millis(5));
            running.fetch_sub(1, Ordering::SeqCst);
            n
        });
        assert_eq!(out, (0..12).collect::<Vec<_>>());
        assert_eq!(peak.load(Ordering::SeqCst), limit);
    }

    #[test]
    fn limit_one_runs_in_order_on_the_calling_thread() {
        let caller = thread::current().id();
        let order = Mutex::new(Vec::new());
        let out = par_map((0..10).collect(), 1, |n: i32| {
            assert_eq!(thread::current().id(), caller);
            order.lock().unwrap().push(n);
            n + 1
        });
        assert_eq!(out, (1..=10).collect::<Vec<_>>());
        assert_eq!(*order.lock().unwrap(), (0..10).collect::<Vec<_>>());
    }

    #[test]
    fn limit_zero_means_one_and_a_huge_limit_is_capped_by_the_item_count() {
        let sequential = par_map(vec![1, 2, 3], 0, |n: i32| n * 2);
        assert_eq!(sequential, vec![2, 4, 6]);
        let peak = AtomicUsize::new(0);
        let running = AtomicUsize::new(0);
        let out = par_map(vec![1, 2, 3], usize::MAX, |n: i32| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(5));
            running.fetch_sub(1, Ordering::SeqCst);
            n
        });
        assert_eq!(out, vec![1, 2, 3]);
        assert!(peak.load(Ordering::SeqCst) <= 3);
    }

    #[test]
    fn empty_and_single_item_inputs() {
        assert!(par_map(Vec::<u8>::new(), 4, |n| n).is_empty());
        assert_eq!(
            par_map(vec!["x".to_owned()], 4, |s| s + "y"),
            vec!["xy".to_owned()]
        );
        let empty: Result<Vec<u8>, String> = par_try_map(Vec::new(), 4, Ok);
        assert_eq!(empty, Ok(Vec::new()));
    }

    #[test]
    fn closures_may_borrow_from_the_caller() {
        let base = 100;
        let names = ["a".to_owned(), "b".to_owned(), "c".to_owned()];
        let lookup: Vec<(usize, String)> =
            par_map((0..3).collect(), 2, |i: usize| (base + i, names[i].clone()));
        assert_eq!(lookup[2], (102, "c".to_owned()));
    }

    #[test]
    fn items_are_moved_into_f_and_need_not_be_clone() {
        struct NotClone(u32);
        let items = vec![NotClone(1), NotClone(2), NotClone(3)];
        assert_eq!(par_map(items, 2, |item| item.0 + 10), vec![11, 12, 13]);
    }

    #[test]
    fn helper_threads_are_named() {
        let caller = thread::current().name().map(str::to_owned);
        let names = Mutex::new(HashSet::new());
        par_map((0..8).collect(), 4, |_: usize| {
            names
                .lock()
                .unwrap()
                .insert(thread::current().name().map(str::to_owned));
            thread::sleep(Duration::from_millis(5));
        });
        for name in names.into_inner().unwrap() {
            let allowed =
                name == caller || name.as_deref().is_some_and(|n| n.starts_with("zc-par-"));
            assert!(allowed, "unexpected worker thread {name:?}");
        }
    }

    #[test]
    fn try_map_collects_every_result_when_nothing_fails() {
        let out: Result<Vec<u32>, String> = par_try_map((0..30).collect(), 6, |n: u32| Ok(n + 1));
        assert_eq!(out, Ok((1..=30).collect()));
    }

    #[test]
    fn try_map_at_limit_one_stops_at_the_first_error_exactly() {
        let calls = AtomicUsize::new(0);
        let out = par_try_map((0..100).collect(), 1, |n: usize| {
            calls.fetch_add(1, Ordering::SeqCst);
            if n == 5 {
                Err(format!("failed at {n}"))
            } else {
                Ok(n)
            }
        });
        assert_eq!(out, Err("failed at 5".to_owned()));
        assert_eq!(calls.load(Ordering::SeqCst), 6);
    }

    #[test]
    fn try_map_returns_the_lowest_index_error_and_stops_handing_out_work() {
        for _ in 0..20 {
            let calls = AtomicUsize::new(0);
            let out = par_try_map((0..1000).collect(), 4, |n: usize| {
                calls.fetch_add(1, Ordering::SeqCst);
                thread::sleep(Duration::from_micros(200));
                if n % 7 == 3 { Err(n) } else { Ok(n) }
            });
            // Index 3 is the lowest failing index and is handed out before any other failure.
            assert_eq!(out, Err(3));
            assert!(
                calls.load(Ordering::SeqCst) < 100,
                "work kept being handed out"
            );
        }
    }

    #[test]
    fn try_map_error_beats_slower_successes_that_are_still_running() {
        let out = par_try_map(vec![0u64, 1, 2, 3], 4, |n| {
            if n == 2 {
                Err("two")
            } else {
                thread::sleep(Duration::from_millis(15));
                Ok(n)
            }
        });
        assert_eq!(out, Err("two"));
    }

    #[test]
    fn a_panic_in_f_is_re_raised_with_its_payload_and_stops_the_hand_out() {
        let calls = AtomicUsize::new(0);
        let outcome = std::panic::catch_unwind(|| {
            par_map((0..500).collect(), 3, |n: usize| {
                calls.fetch_add(1, Ordering::SeqCst);
                thread::sleep(Duration::from_micros(200));
                if n == 4 {
                    panic!("par test panic at 4");
                }
                n
            })
        });
        let payload = outcome.unwrap_err();
        assert_eq!(payload.downcast_ref::<&str>(), Some(&"par test panic at 4"));
        assert!(
            calls.load(Ordering::SeqCst) < 100,
            "work kept being handed out"
        );
    }
}
