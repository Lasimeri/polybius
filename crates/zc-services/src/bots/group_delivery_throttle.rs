//! Port of `packages/services/src/bots/groupDeliveryThrottle.ts` (12 lines): messages to one group
//! go out at least 250 ms apart.
//!
//! NO DEBUG: [`GroupDeliveryThrottle`] keeps the keys of chats.
//!
//! The function that the original's factory answers is [`GroupDeliveryThrottle::wait`]. It blocks,
//! and the clock is handed in.
//!
//! Difference: the wait takes a cancel token, where the original has no signal of its caller. Its
//! firing is `RtError::Cancelled`, no failure; the time that was reserved stays reserved.
//!
//! Kept from the original: a clock that was set back makes a call wait for the time that was
//! reserved before; a wait above 2^31 - 1 ms ends after 1 ms, as a timer of node does.
//!
//! Proven by the 8 `throttle` and 2 `timer-limit` rows of lanes/t26/group_g_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zc_rt::error::RtResult;
use zc_rt::{CancelToken, Clock};

const SEND_INTERVAL_MS: i64 = 250;

/// The share of the messages of one group in the time. It reserves the time of a message alone and
/// neither keeps nor runs what a task is given.
pub struct GroupDeliveryThrottle {
    clock: Arc<dyn Clock>,
    next_send_at: Mutex<HashMap<String, i64>>,
}

/// A throttle that has sent nothing yet.
pub fn create_group_delivery_throttle(clock: Arc<dyn Clock>) -> GroupDeliveryThrottle {
    GroupDeliveryThrottle {
        clock,
        next_send_at: Mutex::default(),
    }
}

/// How long a timer of the original runs for a number of milliseconds.
fn timer(ms: i64) -> Duration {
    let ms = if ms > i64::from(i32::MAX) { 1 } else { ms };
    Duration::from_millis(ms.unsigned_abs())
}

impl GroupDeliveryThrottle {
    fn next_send_at(&self) -> std::sync::MutexGuard<'_, HashMap<String, i64>> {
        self.next_send_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Reserves the next free time of a chat and waits for it.
    pub fn wait(&self, chat_key: &str, cancel: &CancelToken) -> RtResult<()> {
        let (now, at) = {
            let mut next_send_at = self.next_send_at();
            let now = self.clock.wall_ms();
            let at = next_send_at
                .get(chat_key)
                .map_or(now, |next| now.max(*next));
            next_send_at.insert(chat_key.to_owned(), at + SEND_INTERVAL_MS);
            (now, at)
        };
        if at > now {
            self.clock.sleep(timer(at - now), cancel)?;
        }
        // An idle key does not stay; the time of a later call that is reserved already does.
        let now = self.clock.wall_ms();
        let mut next_send_at = self.next_send_at();
        if next_send_at.get(chat_key).is_some_and(|next| *next <= now) {
            next_send_at.remove(chat_key);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use serde_json::{Value, json};
    use zc_rt::CancelReason;
    use zc_rt::clock::{FakeClock, Scheduled};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_g_probe.out");

    /// The rows of one kind; `count` is how many the record holds.
    fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    /// Shows `at` until the first look and `after` from then on; a sleep is noted and ends at once.
    struct ScriptedClock {
        at: AtomicI64,
        after: AtomicI64,
        slept: Mutex<Option<u128>>,
        other: FakeClock,
    }

    impl ScriptedClock {
        fn new() -> Arc<ScriptedClock> {
            Arc::new(ScriptedClock {
                at: AtomicI64::new(0),
                after: AtomicI64::new(0),
                slept: Mutex::new(None),
                other: FakeClock::new(0),
            })
        }

        fn set(&self, at: i64, after: i64) {
            self.at.store(at, Ordering::SeqCst);
            self.after.store(after, Ordering::SeqCst);
        }

        fn slept(&self) -> Option<u128> {
            self.slept.lock().expect("no test panics here").take()
        }
    }

    impl Clock for ScriptedClock {
        fn now_ms(&self) -> u64 {
            self.other.now_ms()
        }

        fn wall_ms(&self) -> i64 {
            let after = self.after.load(Ordering::SeqCst);
            self.at.swap(after, Ordering::SeqCst)
        }

        fn sleep(&self, duration: Duration, cancel: &CancelToken) -> RtResult<()> {
            *self.slept.lock().expect("no test panics here") = Some(duration.as_millis());
            cancel.check()
        }

        fn schedule(&self, after: Duration, task: Box<dyn FnOnce() + Send>) -> Scheduled {
            self.other.schedule(after, task)
        }
    }

    #[test]
    fn a_chat_waits_as_long_as_in_the_original() {
        for (at, row) in rows("throttle", 8).iter().enumerate() {
            let clock = ScriptedClock::new();
            let throttle = create_group_delivery_throttle(clock.clone());
            let mut waits = Vec::new();
            for step in row["steps"].as_array().expect("steps") {
                let number = |key: &str| step[key].as_i64().expect("a time");
                clock.set(number("at"), number("after"));
                throttle
                    .wait(step["key"].as_str().expect("a key"), &CancelToken::new())
                    .expect("nothing cancels it");
                waits.push(json!(clock.slept().map(|ms| ms as u64)));
            }
            assert_eq!(Value::Array(waits), row["waits"], "throttle row {at}");
        }
    }

    #[test]
    fn a_timer_beyond_its_limit_fires_at_once() {
        for row in rows("timer-limit", 2) {
            let ms = row["ms"].as_i64().expect("a number");
            let fired = timer(ms) < Duration::from_millis(200);
            assert_eq!(json!(fired), row["firedWithin200"], "{ms} ms");
        }
    }

    #[test]
    fn a_cancelled_wait_keeps_its_time() {
        let clock = ScriptedClock::new();
        let throttle = create_group_delivery_throttle(clock.clone());
        let gone = CancelToken::new();
        gone.cancel(CancelReason::User);
        let mut waits = Vec::new();
        for (cancel, is_cancelled) in [
            (CancelToken::new(), false),
            (gone, true),
            (CancelToken::new(), false),
        ] {
            clock.set(1000, 1000);
            let answer = throttle.wait("chat", &cancel);
            assert_eq!(answer.is_err_and(|it| it.is_cancelled()), is_cancelled);
            waits.push(clock.slept());
        }
        assert_eq!(waits, [None, Some(250), Some(500)]);
    }
}
