//! Port of `apps/zcode-cli/packages/dynamic-workflow/src/engine/concurrency.ts` (336 lines).
//!
//! The adaptive concurrency controller: the state machine of one provider key, additive increase
//! and multiplicative decrease. It reads no clock, has no timer, holds no lock and does no I/O:
//! `now`, in milliseconds since the epoch, is an argument of every signal. It answers what the cap
//! is, whether a request may go out and whether a signal changed the cap. Who feeds the signals and
//! who waits in the queue is the business of its owner, the governor of the process.
//! NOTHING IN THE PROGRAM CALLS IT YET: the governor is not ported.
//!
//! The unit is the MODEL REQUEST, each attempt: `in_flight` counts the requests that were admitted
//! and are not yet released.
//!
//! One batch is judged once, through the EPOCH: a request takes the epoch of its admission with it,
//! and each judged throttle turns the epoch. A throttle judges the cap only where it carries the
//! current epoch; an older one judges a cap that is gone already, and only clears the streak and
//! sets the cooldown. A success counts to the streak on the same condition.
//!
//! Every signal answers the changes of the cap that it caused, none or one as a rule. The
//! original's header says that an idle reset followed by a throttle gives two. ITS ROWS SAY LESS:
//! the reset turns the epoch, so a throttle with an epoch that `admitted` gave out is an old one
//! and the answer is ONE change ("a reset, then a throttle from the admitted epoch: one change").
//! Two come from a seed behind a reset ("a reset, then a seed: two").
//!
//! An idle reset drops a cooldown that still runs, as the original does: behind a Retry-After of
//! 600 s a request is admitted at 300 s ("a cooldown that still runs is dropped").
//!
//! NUMBERS. An epoch, a count and a time are i64. These are f64, each because a row of the original
//! shows it at NaN, infinite or with a fraction:
//! - `cap`, `previous`, `next`: NaN, "a seed of NaN", "a growth limit of NaN";
//! - `growth_limit`: NaN, "a growth limit of NaN"; infinite, "a growth limit of Infinity";
//! - `last_good`, `last_bad`: NaN, "a cap of NaN by a seed, then every signal";
//! - `cooldown_until`, `cooldown_ms`, `retry_after_ms`: a fraction, "a retry-after of 1500.75";
//!   infinite, "a retry-after of Infinity";
//! - `limit` of `set_growth_limit` and `target` of `seed`: handed in and floored here.
//!
//! A cap of NaN admits nothing until the idle reset. Each comparison therefore stands as the
//! original writes it, and `js_max` and `js_min` keep a NaN where `f64::max` drops it.
//!
//! The rows: lanes/t23/concurrency_controller_probe.out, recorded from the compiled original under
//! bun. The original's own test, tests/engine/concurrency.test.ts, is ported whole, 32 cases, in
//! `mod original_tests`.

use super::types::{ConcurrencyChange, ConcurrencyChangeReason};

/// A throttle makes the cap `max(FLOOR, floor(cap * 0.75))`. Half was too much for a request or two
/// above the limit: one refusal says that the cap is high, seldom that it is twice too high.
pub const CONCURRENCY_DECREASE_FACTOR: f64 = 0.75;
/// The step of the additive increase.
pub const CONCURRENCY_INCREASE_STEP: f64 = 1.0;
/// How many successful requests in a row one step up needs. A failed attempt costs one refused
/// request and the way back to the last good value, which is not worth a longer proof.
pub const CONCURRENCY_INCREASE_AFTER_SUCCESSES: i64 = 4;
/// One probe always runs.
pub const CONCURRENCY_FLOOR: f64 = 1.0;
/// A key that is idle for so long, with nothing in flight, forgets its learned cap.
pub const CONCURRENCY_IDLE_RESET_MS: i64 = 300_000;

/// The reasons of a throttle, those that lower the cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcurrencyThrottleReason {
    RateLimited,
    ProviderOverloaded,
    OffpeakQueued,
}

impl From<ConcurrencyThrottleReason> for ConcurrencyChangeReason {
    fn from(reason: ConcurrencyThrottleReason) -> Self {
        match reason {
            ConcurrencyThrottleReason::RateLimited => Self::RateLimited,
            ConcurrencyThrottleReason::ProviderOverloaded => Self::ProviderOverloaded,
            ConcurrencyThrottleReason::OffpeakQueued => Self::OffpeakQueued,
        }
    }
}

/// What the controller holds, as a value of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct ConcurrencyControllerSnapshot {
    pub key: String,
    /// Where the cap starts and where an idle reset puts it: the default concurrency.
    pub initial: i64,
    /// The upper bound of the growth, moved by the governor; never below `initial`.
    pub growth_limit: f64,
    pub cap: f64,
    /// Counts the judgements; a request takes it along and brings it back.
    pub epoch: i64,
    pub in_flight: i64,
    pub waiters: i64,
    pub success_streak: i64,
    pub cooldown_until: Option<f64>,
    pub last_request_at: Option<i64>,
    pub last_good: Option<f64>,
    pub last_bad: Option<f64>,
    /// The last refusal of any epoch: within five minutes of it no seed jumps.
    pub last_throttled_at: Option<i64>,
}

/// The controller of one provider key.
#[derive(Debug, Clone)]
pub struct ConcurrencyController {
    key: String,
    initial: i64,
    cap: f64,
    growth_limit: f64,
    epoch: i64,
    in_flight: i64,
    waiters: i64,
    success_streak: i64,
    cooldown_until: Option<f64>,
    last_request_at: Option<i64>,
    last_good: Option<f64>,
    last_bad: Option<f64>,
    last_throttled_at: Option<i64>,
}

impl ConcurrencyController {
    /// `key` goes into the changes alone. `initial` is the start, not the upper bound; without a
    /// `growth_limit` the cap never passes it.
    pub fn new(key: String, initial: i64, growth_limit: Option<i64>) -> Self {
        Self {
            key,
            initial,
            cap: initial as f64,
            growth_limit: js_max(initial as f64, growth_limit.unwrap_or(initial) as f64),
            epoch: 0,
            in_flight: 0,
            waiters: 0,
            success_streak: 0,
            cooldown_until: None,
            last_request_at: None,
            last_good: None,
            last_bad: None,
            last_throttled_at: None,
        }
    }

    pub fn snapshot(&self) -> ConcurrencyControllerSnapshot {
        ConcurrencyControllerSnapshot {
            key: self.key.clone(),
            initial: self.initial,
            growth_limit: self.growth_limit,
            cap: self.cap,
            epoch: self.epoch,
            in_flight: self.in_flight,
            waiters: self.waiters,
            success_streak: self.success_streak,
            cooldown_until: self.cooldown_until,
            last_request_at: self.last_request_at,
            last_good: self.last_good,
            last_bad: self.last_bad,
            last_throttled_at: self.last_throttled_at,
        }
    }

    /// Whether a request may go out: fewer in flight than the cap, and no cooldown. A question
    /// alone, without an idle reset: its caller sends [`Self::observe`] first, so that the first
    /// run behind an idle hour begins at the initial value.
    pub fn can_admit(&self, now: i64) -> bool {
        (self.in_flight as f64) < self.cap
            && self.cooldown_until.is_none_or(|until| now as f64 >= until)
    }

    /// The empty signal: the check for an idle reset and nothing else.
    pub fn observe(&mut self, now: i64) -> Vec<ConcurrencyChange> {
        self.idle_reset(now)
    }

    /// A request was admitted; the answer is its epoch, which it brings back at its end. No idle
    /// reset here: `observe` came before it.
    pub fn admitted(&mut self, now: i64) -> i64 {
        self.last_request_at = Some(now);
        self.in_flight += 1;
        self.epoch
    }

    /// A request succeeded. Only a success of the current epoch counts to the streak: an older one
    /// says nothing about the new cap. A whole streak proves the cap (`last_good`); with a waiter
    /// and below the growth limit it also raises the cap by one step. Without a waiter the streak
    /// goes on and is not spent.
    pub fn succeeded(&mut self, now: i64, epoch: i64) -> Vec<ConcurrencyChange> {
        let mut changes = self.idle_reset(now);
        self.in_flight = (self.in_flight - 1).max(0);
        if epoch != self.epoch {
            return changes;
        }
        self.success_streak += 1;
        if self.success_streak < CONCURRENCY_INCREASE_AFTER_SUCCESSES {
            return changes;
        }
        if self.last_good.is_none_or(|good| self.cap > good) {
            self.last_good = Some(self.cap);
        }
        if self.waiters <= 0 || self.cap >= self.growth_limit {
            return changes;
        }
        let previous = self.cap;
        self.cap = js_min(self.growth_limit, previous + CONCURRENCY_INCREASE_STEP);
        self.success_streak = 0;
        changes.push(self.change(previous, ConcurrencyChangeReason::Recovered, None));
        changes
    }

    /// A request was refused for its rate or for an overload. The streak is cleared and a
    /// Retry-After moves the cooldown to the later end, whatever the epoch.
    ///
    /// Only the current epoch judges the cap. Above `last_good` the cap goes back to it; else the
    /// wall has moved down: the cap falls by the factor and `last_good`, disproved, is forgotten.
    /// Both turn the epoch, also where the cap stood at the floor and did not move: one batch of
    /// requests is judged once.
    pub fn throttled(
        &mut self,
        now: i64,
        epoch: i64,
        reason: ConcurrencyThrottleReason,
        retry_after_ms: Option<f64>,
    ) -> Vec<ConcurrencyChange> {
        let mut changes = self.idle_reset(now);
        self.in_flight = (self.in_flight - 1).max(0);
        self.success_streak = 0;
        // An old epoch's refusal is noted too: the provider stands at its wall now (see `seed`).
        self.last_throttled_at = Some(now);
        let cooldown_ms = retry_after_ms.filter(|after| *after > 0.0);
        if let Some(cooldown) = cooldown_ms {
            let until = self.cooldown_until.unwrap_or(0.0);
            self.cooldown_until = Some(js_max(until, now as f64 + cooldown));
        }
        if epoch != self.epoch {
            return changes;
        }

        let previous = self.cap;
        match self.last_good {
            Some(good) if self.cap > good => {
                self.last_bad = Some(self.cap);
                self.cap = good;
            }
            _ => {
                let lowered = (self.cap * CONCURRENCY_DECREASE_FACTOR).floor();
                self.cap = js_max(CONCURRENCY_FLOOR, lowered);
                self.last_bad = Some(previous);
                self.last_good = None;
            }
        }
        self.epoch += 1;
        // At the floor and without a Retry-After nothing changed. With one, the head of a run has
        // to learn of the cooldown, so the change goes out although the cap stands.
        if previous == self.cap && cooldown_ms.is_none() {
            return changes;
        }
        changes.push(self.change(previous, reason.into(), cooldown_ms));
        changes
    }

    /// A failure that passes and is no throttle (a timeout, a 5xx, the network): the streak is
    /// cleared, the cap stands.
    pub fn failed_transient(&mut self, now: i64) -> Vec<ConcurrencyChange> {
        let changes = self.idle_reset(now);
        self.in_flight = (self.in_flight - 1).max(0);
        self.success_streak = 0;
        changes
    }

    /// A request ended by a lasting failure or a cancel, or its ticket was released without an
    /// end: it only leaves the count.
    pub fn ended(&mut self, now: i64) -> Vec<ConcurrencyChange> {
        let changes = self.idle_reset(now);
        self.in_flight = (self.in_flight - 1).max(0);
        changes
    }

    /// The number of those who wait, told by the governor when its queue changes: the cap grows
    /// only where someone needs it.
    pub fn waiters(&mut self, now: i64, count: i64) -> Vec<ConcurrencyChange> {
        let changes = self.idle_reset(now);
        self.waiters = count.max(0);
        changes
    }

    /// Moves the upper bound of the growth, never below the initial value. A higher one changes
    /// nothing at once. One below the cap pulls the cap down with it, or a cap learned for a large
    /// run would stay for the ordinary runs behind it; `last_good` is cut to it, the streak is
    /// cleared and the epoch turns, because a refusal of a request sent under the old cap does not
    /// judge the new one.
    pub fn set_growth_limit(&mut self, now: i64, limit: f64) -> Vec<ConcurrencyChange> {
        let mut changes = self.idle_reset(now);
        self.growth_limit = js_max(self.initial as f64, limit.floor());
        if self.cap <= self.growth_limit {
            return changes;
        }
        let previous = self.cap;
        self.cap = self.growth_limit;
        if self.last_good.is_some_and(|good| good > self.cap) {
            self.last_good = Some(self.cap);
        }
        self.success_streak = 0;
        self.epoch += 1;
        changes.push(self.change(previous, ConcurrencyChangeReason::LimitLowered, None));
        changes
    }

    /// The jump: the user raised the bound of a run, and the cap goes straight to the target or to
    /// the growth limit, because step by step the setting would seem to do nothing.
    ///
    /// `last_good` and `last_bad` are forgotten: the target is a new start, and the first refusal
    /// lowers it by the factor instead of throwing it back to the old value. No jump where the
    /// target is not above the cap, and none within five minutes of any refusal.
    pub fn seed(&mut self, now: i64, target: f64) -> Vec<ConcurrencyChange> {
        let mut changes = self.idle_reset(now);
        let next = js_min(self.growth_limit, target.floor());
        if next <= self.cap {
            return changes;
        }
        if self
            .last_throttled_at
            .is_some_and(|at| now - at < CONCURRENCY_IDLE_RESET_MS)
        {
            return changes;
        }
        let previous = self.cap;
        self.cap = next;
        self.last_good = None;
        self.last_bad = None;
        self.success_streak = 0;
        self.epoch += 1;
        changes.push(self.change(previous, ConcurrencyChangeReason::Seeded, None));
        changes
    }

    /// Idle for five minutes with nothing in flight: the cap goes back to the initial value, all
    /// that was learned is forgotten and the epoch turns. It happens at the next signal, whichever
    /// comes; there is no timer. `last_request_at` stays: the state is clean behind it, and a clean
    /// state is left alone, or each idle signal would turn the epoch.
    fn idle_reset(&mut self, now: i64) -> Vec<ConcurrencyChange> {
        let Some(last_request_at) = self.last_request_at else {
            return Vec::new();
        };
        if self.in_flight != 0 || now - last_request_at < CONCURRENCY_IDLE_RESET_MS {
            return Vec::new();
        }
        let previous = self.cap;
        if previous == self.initial as f64
            && self.success_streak == 0
            && self.cooldown_until.is_none()
            && self.last_good.is_none()
            && self.last_bad.is_none()
            && self.last_throttled_at.is_none()
        {
            return Vec::new();
        }
        self.cap = self.initial as f64;
        self.success_streak = 0;
        self.cooldown_until = None;
        self.last_good = None;
        self.last_bad = None;
        self.last_throttled_at = None;
        self.epoch += 1;
        if previous == self.cap {
            return Vec::new();
        }
        vec![self.change(previous, ConcurrencyChangeReason::IdleReset, None)]
    }

    fn change(
        &self,
        previous: f64,
        reason: ConcurrencyChangeReason,
        cooldown_ms: Option<f64>,
    ) -> ConcurrencyChange {
        ConcurrencyChange {
            key: self.key.clone(),
            previous,
            next: self.cap,
            reason,
            last_good: self.last_good,
            last_bad: self.last_bad,
            cooldown_ms,
        }
    }
}

/// `Math.max` of two numbers: a NaN on either side is the answer.
fn js_max(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.max(right)
    }
}

/// `Math.min` of two numbers: a NaN on either side is the answer.
fn js_min(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.min(right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, Value, json};

    /// A number in the record's own form: a NaN and an infinite number are texts.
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

    /// A number of the record as the argument of a signal.
    fn given(value: &Value) -> f64 {
        match value.as_str() {
            Some("NaN") => f64::NAN,
            Some("Infinity") => f64::INFINITY,
            Some("-Infinity") => f64::NEG_INFINITY,
            _ => value.as_f64().expect("a number of the record"),
        }
    }

    fn reason_name(reason: ConcurrencyChangeReason) -> &'static str {
        match reason {
            ConcurrencyChangeReason::RateLimited => "rate_limited",
            ConcurrencyChangeReason::ProviderOverloaded => "provider_overloaded",
            ConcurrencyChangeReason::OffpeakQueued => "offpeak_queued",
            ConcurrencyChangeReason::Recovered => "recovered",
            ConcurrencyChangeReason::IdleReset => "idle_reset",
            ConcurrencyChangeReason::LimitLowered => "limit_lowered",
            ConcurrencyChangeReason::Seeded => "seeded",
        }
    }

    fn throttle_reason(name: &Value) -> ConcurrencyThrottleReason {
        match name.as_str() {
            Some("rate_limited") => ConcurrencyThrottleReason::RateLimited,
            Some("provider_overloaded") => ConcurrencyThrottleReason::ProviderOverloaded,
            Some("offpeak_queued") => ConcurrencyThrottleReason::OffpeakQueued,
            _ => panic!("a throttle reason of the record"),
        }
    }

    /// An object without its absent members.
    fn object(members: Vec<(&str, Option<Value>)>) -> Value {
        let present = members
            .into_iter()
            .filter_map(|(name, value)| value.map(|value| (name.to_string(), value)));
        Value::Object(present.collect::<Map<_, _>>())
    }

    fn snapshot_form(held: &ConcurrencyControllerSnapshot) -> Value {
        object(vec![
            ("key", Some(json!(held.key))),
            ("initial", Some(json!(held.initial))),
            ("growthLimit", Some(number(held.growth_limit))),
            ("cap", Some(number(held.cap))),
            ("epoch", Some(json!(held.epoch))),
            ("inFlight", Some(json!(held.in_flight))),
            ("waiters", Some(json!(held.waiters))),
            ("successStreak", Some(json!(held.success_streak))),
            ("cooldownUntil", held.cooldown_until.map(number)),
            ("lastRequestAt", held.last_request_at.map(|at| json!(at))),
            ("lastGood", held.last_good.map(number)),
            ("lastBad", held.last_bad.map(number)),
            (
                "lastThrottledAt",
                held.last_throttled_at.map(|at| json!(at)),
            ),
        ])
    }

    fn changes_form(changes: &[ConcurrencyChange]) -> Value {
        let form = |change: &ConcurrencyChange| {
            object(vec![
                ("key", Some(json!(change.key))),
                ("previous", Some(number(change.previous))),
                ("next", Some(number(change.next))),
                ("reason", Some(json!(reason_name(change.reason)))),
                ("lastGood", change.last_good.map(number)),
                ("lastBad", change.last_bad.map(number)),
                ("cooldownMs", change.cooldown_ms.map(number)),
            ])
        };
        Value::Array(changes.iter().map(form).collect())
    }

    /// One signal of the record, played; its answer in the record's form.
    fn play(subject: &mut ConcurrencyController, signal: &str, args: &[Value]) -> Value {
        let whole = |at: usize| args[at].as_i64().expect("a whole number of the record");
        let changes = match signal {
            "snapshot" => return snapshot_form(&subject.snapshot()),
            "canAdmit" => return json!(subject.can_admit(whole(0))),
            "admitted" => return json!(subject.admitted(whole(0))),
            "observe" => subject.observe(whole(0)),
            "succeeded" => subject.succeeded(whole(0), whole(1)),
            "throttled" => {
                let reason = throttle_reason(&args[2]);
                subject.throttled(whole(0), whole(1), reason, args.get(3).map(given))
            }
            "failedTransient" => subject.failed_transient(whole(0)),
            "ended" => subject.ended(whole(0)),
            "waiters" => subject.waiters(whole(0), whole(1)),
            "setGrowthLimit" => subject.set_growth_limit(whole(0), given(&args[1])),
            "seed" => subject.seed(whole(0), given(&args[1])),
            _ => panic!("a signal of the record: {signal}"),
        };
        changes_form(&changes)
    }

    #[test]
    fn every_signal_answers_and_leaves_what_the_original_does() {
        let record = include_str!("../../../../lanes/t23/concurrency_controller_probe.out");
        let mut lines = record
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a line of the record"));
        let head = lines.next().expect("the head of the record");
        let promised: i64 = head["rows"]
            .as_object()
            .expect("the kinds of the head")
            .values()
            .filter_map(Value::as_i64)
            .sum();
        let (mut rows, mut signals, mut wrong) = (0, 0, Vec::new());
        for row in lines {
            rows += 1;
            let mut subject = ConcurrencyController::new(
                "p/m".to_string(),
                row["initial"].as_i64().expect("the initial of a row"),
                row.get("growthLimit").and_then(Value::as_i64),
            );
            let mut first = None;
            for (at, step) in row["steps"].as_array().expect("steps").iter().enumerate() {
                signals += 1;
                let signal = step["signal"].as_str().expect("a signal");
                let answer = play(&mut subject, signal, step["args"].as_array().expect("args"));
                let same = answer == step["answer"]
                    && snapshot_form(&subject.snapshot()) == step["snapshot"];
                if !same && first.is_none() {
                    first = Some(format!("{} / {}: {at} {signal}", row["kind"], row["name"]));
                }
            }
            wrong.extend(first);
        }
        assert_eq!(
            (rows, signals),
            (promised, 690),
            "the record was not played whole"
        );
        let shown = &wrong[..wrong.len().min(5)];
        assert!(
            wrong.is_empty(),
            "{} of {rows} rows differ, first: {shown:#?}",
            wrong.len()
        );
    }

    /// The answers of `Math.max` and `Math.min` as ECMAScript lays them down: a NaN on either side
    /// is the answer. Not recorded by a row of its own.
    #[test]
    fn the_greater_and_the_lesser_number_keep_a_nan() {
        let (nan, more, less) = (f64::NAN, f64::INFINITY, f64::NEG_INFINITY);
        let cases = [
            ("a NaN on the left", nan, 1.0, "NaN", "NaN"),
            ("a NaN on the right", 1.0, nan, "NaN", "NaN"),
            ("a NaN beside an infinite one", nan, more, "NaN", "NaN"),
            ("the infinite one", more, 1.0, "Infinity", "1"),
            ("the negative infinite one", 1.0, less, "1", "-Infinity"),
            ("both infinite ones", less, more, "Infinity", "-Infinity"),
            ("two whole numbers", 2.0, 1.0, "2", "1"),
        ];
        let text = |value: f64| match number(value) {
            Value::String(text) => text,
            other => other.to_string(),
        };
        let mut wrong = Vec::new();
        for (name, left, right, greater, lesser) in cases {
            if text(js_max(left, right)) != greater {
                wrong.push(format!("{name}: the greater"));
            }
            if text(js_min(left, right)) != lesser {
                wrong.push(format!("{name}: the lesser"));
            }
        }
        assert!(wrong.is_empty(), "{} of 14 differ: {wrong:#?}", wrong.len());
    }
}

/// The original's own test, `tests/engine/concurrency.test.ts` (447 lines), case by case. Each
/// comment names the line of its case. The numbers and the order of the signals are the original's.
#[cfg(test)]
mod original_tests {
    use super::ConcurrencyChangeReason as Reason;
    use super::ConcurrencyThrottleReason as Throttle;
    use super::*;

    const KEY: &str = "anthropic/claude";
    /// The threshold of the streak, written out here as the original's test does, so that the test
    /// does not drift along with the body.
    const K: i64 = 4;
    const T0: i64 = 1_000_000;

    fn controller(initial: i64, growth_limit: Option<i64>) -> ConcurrencyController {
        ConcurrencyController::new(KEY.to_string(), initial, growth_limit)
    }

    /// Admits `n` requests and answers their epochs.
    fn admit(c: &mut ConcurrencyController, n: i64) -> Vec<i64> {
        (0..n).map(|_| c.admitted(T0)).collect()
    }

    /// Admits `n` requests, each of which succeeds in its epoch; answers all changes.
    fn round_trip(c: &mut ConcurrencyController, n: i64) -> Vec<ConcurrencyChange> {
        let mut changes = Vec::new();
        for _ in 0..n {
            let epoch = c.admitted(T0);
            changes.extend(c.succeeded(T0, epoch));
        }
        changes
    }

    /// A refusal of the current epoch: admitted first, then throttled.
    fn throttle_with(
        c: &mut ConcurrencyController,
        reason: Throttle,
        retry_after_ms: Option<f64>,
        now: i64,
    ) -> Vec<ConcurrencyChange> {
        let epoch = c.admitted(now);
        c.throttled(now, epoch, reason, retry_after_ms)
    }

    fn throttle_now(c: &mut ConcurrencyController) -> Vec<ConcurrencyChange> {
        throttle_with(c, Throttle::RateLimited, None, T0)
    }

    /// A change without its three optional members.
    fn change(previous: f64, next: f64, reason: Reason) -> ConcurrencyChange {
        ConcurrencyChange {
            key: KEY.to_string(),
            previous,
            next,
            reason,
            last_good: None,
            last_bad: None,
            cooldown_ms: None,
        }
    }

    fn first(changes: Vec<ConcurrencyChange>) -> ConcurrencyChange {
        changes
            .into_iter()
            .next()
            .expect("the signal gives a change")
    }

    fn nexts(changes: &[ConcurrencyChange]) -> Vec<f64> {
        changes.iter().map(|change| change.next).collect()
    }

    // The decrease (the original's line 47).

    // Line 48.
    #[test]
    fn a_throttle_of_the_current_epoch_lowers_by_the_factor_down_to_the_floor() {
        let mut c = controller(16, None);
        assert_eq!(c.snapshot().epoch, 0);
        // A decrease sets no last_good, which is not proven, only last_bad, the cap at the wall.
        assert_eq!(
            throttle_now(&mut c),
            [ConcurrencyChange {
                last_bad: Some(16.0),
                ..change(16.0, 12.0, Reason::RateLimited)
            }]
        );
        assert_eq!(c.snapshot().epoch, 1);
        assert_eq!(c.snapshot().last_bad, Some(16.0));
        assert_eq!(c.snapshot().last_good, None);
        for expected in [9.0, 6.0, 4.0, 3.0, 2.0, 1.0] {
            let changes = throttle_with(&mut c, Throttle::ProviderOverloaded, None, T0);
            assert_eq!(first(changes).next, expected);
        }
        let s = c.snapshot();
        assert_eq!(s.cap, CONCURRENCY_FLOOR);
        assert_eq!((s.epoch, s.in_flight), (7, 0));
        assert_eq!(s.last_bad, Some(2.0));
        // At the floor, without a Retry-After: no change, but the epoch turns.
        assert_eq!(throttle_now(&mut c), []);
        assert_eq!(c.snapshot().epoch, 8);
    }

    // Line 72.
    #[test]
    fn thirteen_throttles_of_one_epoch_lower_once_and_give_one_change() {
        let mut c = controller(13, None);
        let epochs = admit(&mut c, 13);
        assert_eq!(epochs, [0; 13]);
        assert_eq!(c.snapshot().in_flight, 13);
        let mut changes = Vec::new();
        for epoch in epochs {
            changes.extend(c.throttled(T0, epoch, Throttle::RateLimited, None));
        }
        assert_eq!(
            changes,
            [ConcurrencyChange {
                last_bad: Some(13.0),
                ..change(13.0, 9.0, Reason::RateLimited)
            }]
        );
        let s = c.snapshot();
        assert_eq!(s.cap, 9.0);
        assert_eq!((s.epoch, s.in_flight, s.success_streak), (1, 0, 0));
    }

    // Line 85.
    #[test]
    fn a_throttle_of_an_old_epoch_clears_the_streak_and_sets_the_cooldown_alone() {
        let mut c = controller(8, None);
        let stale = admit(&mut c, 3); // epoch 0
        throttle_now(&mut c); // 8 to 6, epoch 1
        c.waiters(T0, 1);
        round_trip(&mut c, K - 1); // one success short of a step
        let s = c.snapshot();
        assert_eq!(s.cap, 6.0);
        assert_eq!((s.success_streak, s.in_flight), (K - 1, 3));
        let changes = c.throttled(T0, stale[0], Throttle::RateLimited, Some(9_000.0));
        assert_eq!(changes, []);
        let s = c.snapshot();
        assert_eq!(s.cap, 6.0);
        assert_eq!((s.epoch, s.success_streak, s.in_flight), (1, 0, 2));
        assert_eq!(s.cooldown_until, Some((T0 + 9_000) as f64));
        // An earlier Retry-After does not pull the cooldown forward.
        let changes = c.throttled(T0, stale[1], Throttle::RateLimited, Some(1_000.0));
        assert_eq!(changes, []);
        assert_eq!(c.snapshot().cooldown_until, Some((T0 + 9_000) as f64));
    }

    // Line 105.
    #[test]
    fn the_next_judgement_needs_a_request_sent_under_the_new_cap() {
        let mut c = controller(13, None);
        for epoch in admit(&mut c, 13) {
            c.throttled(T0, epoch, Throttle::RateLimited, None); // 13 to 9, once
        }
        assert_eq!(c.snapshot().cap, 9.0);
        assert_eq!(
            throttle_now(&mut c),
            [ConcurrencyChange {
                last_bad: Some(9.0),
                ..change(9.0, 6.0, Reason::RateLimited)
            }]
        );
    }

    // Line 115.
    #[test]
    fn a_retry_after_holds_new_requests_and_gives_a_change_at_the_floor_too() {
        let mut c = controller(4, None);
        let changes = throttle_with(&mut c, Throttle::RateLimited, Some(20_000.0), T0);
        let lowered = first(changes);
        assert_eq!((lowered.previous, lowered.next), (4.0, 3.0));
        assert_eq!(lowered.cooldown_ms, Some(20_000.0));
        assert!(!c.can_admit(T0 + 19_999));
        assert!(c.can_admit(T0 + 20_000));
        throttle_with(&mut c, Throttle::RateLimited, None, T0 + 20_000); // 3 to 2
        throttle_with(&mut c, Throttle::RateLimited, None, T0 + 20_000); // 2 to 1
        assert_eq!(c.snapshot().cap, 1.0);
        assert_eq!(
            throttle_with(&mut c, Throttle::OffpeakQueued, Some(5_000.0), T0 + 20_001),
            [ConcurrencyChange {
                last_bad: Some(1.0),
                cooldown_ms: Some(5_000.0),
                ..change(1.0, 1.0, Reason::OffpeakQueued)
            }]
        );
    }

    // Line 129.
    #[test]
    fn a_request_is_admitted_only_below_the_cap() {
        let mut c = controller(2, None);
        let epochs = admit(&mut c, 2);
        assert!(!c.can_admit(T0));
        c.succeeded(T0, epochs[0]);
        assert!(c.can_admit(T0));
        c.ended(T0);
        assert_eq!(c.snapshot().in_flight, 0);
    }

    // Line 140.
    #[test]
    fn a_passing_failure_clears_the_streak_and_leaves_the_cap() {
        let mut c = controller(8, None);
        c.waiters(T0, 1);
        round_trip(&mut c, K - 1);
        admit(&mut c, 1);
        let s = c.snapshot();
        assert_eq!((s.success_streak, s.in_flight), (K - 1, 1));
        assert_eq!(c.failed_transient(T0), []);
        let s = c.snapshot();
        assert_eq!(s.cap, 8.0);
        assert_eq!((s.success_streak, s.in_flight, s.epoch), (0, 0, 0));
    }

    // Line 150.
    #[test]
    fn an_end_only_leaves_the_count() {
        let mut c = controller(8, None);
        c.waiters(T0, 1);
        round_trip(&mut c, K - 1);
        admit(&mut c, 2);
        assert_eq!(c.ended(T0), []);
        let s = c.snapshot();
        assert_eq!((s.success_streak, s.in_flight), (K - 1, 1));
        assert_eq!(s.cap, 8.0);
    }

    // The increase (line 160).

    /// Cap 12, last_bad 16, no last_good, epoch 1.
    fn lowered() -> ConcurrencyController {
        let mut c = controller(16, None);
        throttle_now(&mut c);
        c
    }

    // Line 167.
    #[test]
    fn a_whole_streak_proves_the_cap_and_raises_it_where_someone_waits() {
        let mut c = lowered();
        c.waiters(T0, 1);
        assert_eq!(round_trip(&mut c, K - 1), []);
        assert_eq!(c.snapshot().last_good, None);
        assert_eq!(
            round_trip(&mut c, 1),
            [ConcurrencyChange {
                last_good: Some(12.0),
                last_bad: Some(16.0),
                ..change(12.0, 13.0, Reason::Recovered)
            }]
        );
        assert_eq!(c.snapshot().success_streak, 0);
    }

    // Line 178.
    #[test]
    fn without_a_waiter_the_streak_stands_until_someone_waits() {
        let mut c = lowered();
        c.waiters(T0, 0);
        assert_eq!(round_trip(&mut c, K), []);
        let s = c.snapshot();
        assert_eq!((s.cap, s.last_good), (12.0, Some(12.0)));
        assert_eq!(s.success_streak, K);
        c.waiters(T0, 1);
        assert_eq!(first(round_trip(&mut c, 1)).next, 13.0);
    }

    // Line 187.
    #[test]
    fn a_success_of_an_old_epoch_does_not_count_to_the_streak() {
        let mut c = controller(32, None);
        c.waiters(T0, 3);
        let stale = admit(&mut c, 32);
        c.throttled(T0, stale[0], Throttle::RateLimited, None); // cap 24, epoch 1
        for epoch in &stale[1..] {
            assert_eq!(c.succeeded(T0, *epoch), []);
        }
        let s = c.snapshot();
        assert_eq!(s.cap, 24.0);
        assert_eq!((s.success_streak, s.in_flight), (0, 0));
        assert_eq!(s.last_good, None);
        assert_eq!(first(round_trip(&mut c, K)).next, 25.0);
    }

    // Line 199.
    #[test]
    fn the_cap_never_passes_its_ceiling_and_a_streak_there_still_proves_it() {
        let mut c = controller(2, None);
        throttle_now(&mut c); // cap 1
        c.waiters(T0, 1);
        assert_eq!(nexts(&round_trip(&mut c, K * 3)), [2.0]);
        let s = c.snapshot();
        assert_eq!((s.cap, s.last_good), (2.0, Some(2.0)));
    }

    // The remembered level (line 209).

    /// From 16 down to 12, then up to `target`, each step by K successes.
    fn climb_to(target: f64) -> ConcurrencyController {
        let mut c = controller(16, None);
        throttle_now(&mut c);
        c.waiters(T0, 1);
        for _ in 0..16 {
            if c.snapshot().cap >= target {
                return c;
            }
            round_trip(&mut c, K);
        }
        panic!("the cap does not climb to {target}");
    }

    // Line 219.
    #[test]
    fn a_throttle_above_last_good_goes_back_to_it() {
        let mut c = climb_to(14.0);
        let s = c.snapshot();
        assert_eq!((s.cap, s.last_good), (14.0, Some(13.0)));
        assert_eq!(s.epoch, 1);
        assert_eq!(
            throttle_now(&mut c),
            [ConcurrencyChange {
                last_good: Some(13.0),
                last_bad: Some(14.0),
                ..change(14.0, 13.0, Reason::RateLimited)
            }]
        );
        assert_eq!(c.snapshot().epoch, 2);
    }

    // Line 228.
    #[test]
    fn a_throttle_at_last_good_lowers_by_the_factor_and_forgets_it() {
        let mut c = climb_to(14.0);
        throttle_now(&mut c); // back to 13
        assert_eq!(
            throttle_now(&mut c),
            [ConcurrencyChange {
                last_bad: Some(13.0),
                ..change(13.0, 9.0, Reason::RateLimited)
            }]
        );
        assert_eq!(c.snapshot().last_good, None);
    }

    // Line 237.
    #[test]
    fn each_step_needs_a_whole_streak_and_a_new_cap_is_proven_by_its_own() {
        let mut c = climb_to(14.0);
        throttle_now(&mut c); // above last_good 13: back to 13
        let lowered = first(throttle_now(&mut c));
        assert_eq!((lowered.previous, lowered.next), (13.0, 9.0));
        assert_eq!(round_trip(&mut c, K - 1), []);
        assert_eq!(c.snapshot().last_good, None);
        let raised = first(round_trip(&mut c, 1));
        assert_eq!((raised.next, raised.last_good), (10.0, Some(9.0)));
        let mut small = controller(6, None);
        throttle_now(&mut small); // cap 4, last_bad 6
        small.waiters(T0, 1);
        round_trip(&mut small, K); // cap 5, last_good 4
        round_trip(&mut small, K); // cap 6, last_good 5
        throttle_now(&mut small); // above last_good 5: back to 5, last_bad 6
        let s = small.snapshot();
        assert_eq!(
            (s.cap, s.last_good, s.last_bad),
            (5.0, Some(5.0), Some(6.0))
        );
    }

    // Line 253.
    #[test]
    fn a_real_limit_of_five_below_a_ceiling_of_thirteen_settles_at_five() {
        let mut c = controller(13, None);
        c.waiters(T0, 1);
        for expected in [9.0, 6.0, 4.0] {
            assert_eq!(first(throttle_now(&mut c)).next, expected);
        }
        for (next, last_good) in [(5.0, 4.0), (6.0, 5.0)] {
            let raised = first(round_trip(&mut c, K));
            assert_eq!((raised.next, raised.last_good), (next, Some(last_good)));
        }
        let back = first(throttle_now(&mut c));
        assert_eq!((back.previous, back.next), (6.0, 5.0));
        assert_eq!((back.last_good, back.last_bad), (Some(5.0), Some(6.0)));
        // From here each K successes try 6 once, at the price of one refusal.
        for _ in 0..3 {
            assert_eq!(first(round_trip(&mut c, K)).next, 6.0);
            let back = first(throttle_now(&mut c));
            assert_eq!((back.previous, back.next), (6.0, 5.0));
            assert_eq!(back.last_bad, Some(6.0));
        }
        let s = c.snapshot();
        assert_eq!(
            (s.cap, s.last_good, s.last_bad),
            (5.0, Some(5.0), Some(6.0))
        );
    }

    // The idle reset (line 271).

    // Line 272.
    #[test]
    fn an_idle_key_goes_back_to_its_start_once_and_forgets_what_it_learned() {
        let mut c = controller(16, None);
        // Cap 12, epoch 1, nothing in flight.
        throttle_with(&mut c, Throttle::RateLimited, Some(60_000.0), T0);
        let later = T0 + CONCURRENCY_IDLE_RESET_MS;
        assert_eq!(c.observe(later - 1), []);
        assert_eq!(c.observe(later), [change(12.0, 16.0, Reason::IdleReset)]);
        let s = c.snapshot();
        assert_eq!(s.cap, 16.0);
        assert_eq!((s.success_streak, s.epoch), (0, 2));
        assert_eq!((s.last_good, s.last_bad), (None, None));
        assert_eq!(s.cooldown_until, None);
        // One more idle signal gives no change and does not turn the epoch.
        assert_eq!(c.observe(later + 1), []);
        assert_eq!(c.snapshot().epoch, 2);
    }

    // Line 287.
    #[test]
    fn a_key_with_a_request_in_flight_is_not_reset() {
        let mut c = controller(16, None);
        admit(&mut c, 1);
        throttle_now(&mut c); // one stays in flight
        assert_eq!(c.observe(T0 + CONCURRENCY_IDLE_RESET_MS * 2), []);
        assert_eq!(c.snapshot().cap, 12.0);
    }

    // Line 295. The original's title says that a reset and a throttle in one signal are two
    // changes; its own asserts show one change for each signal, and so do the recorded rows.
    #[test]
    fn a_reset_makes_a_throttle_old_and_the_next_one_lowers_from_the_start() {
        let mut c = controller(16, None);
        throttle_now(&mut c);
        let later = T0 + CONCURRENCY_IDLE_RESET_MS;
        // A refusal that comes with an old epoch and without `observe` before it: the reset turns
        // the epoch first, so nothing is lowered.
        let epoch = c.admitted(T0);
        c.ended(T0);
        assert_eq!(
            c.throttled(later, epoch, Throttle::RateLimited, None),
            [change(12.0, 16.0, Reason::IdleReset)]
        );
        // The regular way: observed, admitted, then refused, which judges the start value.
        assert_eq!(c.observe(later), []);
        assert_eq!(
            throttle_with(&mut c, Throttle::RateLimited, None, later),
            [ConcurrencyChange {
                last_bad: Some(16.0),
                ..change(16.0, 12.0, Reason::RateLimited)
            }]
        );
    }

    // The growth limit (line 314).

    // Line 315.
    #[test]
    fn the_cap_starts_at_initial_and_grows_to_the_growth_limit() {
        let mut c = controller(4, Some(8));
        let s = c.snapshot();
        assert_eq!((s.initial, s.growth_limit, s.cap), (4, 8.0, 4.0));
        c.waiters(T0, 1);
        let changes = round_trip(&mut c, K * 10);
        assert_eq!(nexts(&changes), [5.0, 6.0, 7.0, 8.0]);
        assert!(changes.iter().all(|x| x.reason == Reason::Recovered));
        let s = c.snapshot();
        assert_eq!((s.cap, s.last_good), (8.0, Some(8.0)));
    }

    // Line 325.
    #[test]
    fn without_a_growth_limit_the_start_is_the_ceiling() {
        let mut c = controller(6, None);
        let s = c.snapshot();
        assert_eq!((s.initial, s.growth_limit), (6, 6.0));
        c.waiters(T0, 1);
        assert_eq!(round_trip(&mut c, K * 3), []);
    }

    // Line 332.
    #[test]
    fn a_higher_growth_limit_moves_nothing_at_once() {
        let mut c = controller(4, Some(8));
        assert_eq!(c.set_growth_limit(T0, 20.0), []);
        let s = c.snapshot();
        assert_eq!((s.growth_limit, s.cap), (20.0, 4.0));
        c.waiters(T0, 1);
        let climbed: Vec<f64> = (5..=20).map(f64::from).collect();
        assert_eq!(nexts(&round_trip(&mut c, K * 20)), climbed);
        assert_eq!(c.snapshot().cap, 20.0);
    }

    // Line 343.
    #[test]
    fn a_growth_limit_below_the_cap_pulls_the_cap_down_and_turns_the_epoch() {
        let mut c = controller(4, Some(20));
        c.waiters(T0, 1);
        round_trip(&mut c, K * 12); // cap 16, last_good 15
        assert_eq!(c.snapshot().cap, 16.0);
        round_trip(&mut c, 2); // a streak of 2
        let stale = c.admitted(T0); // sent under the old cap
        let epoch_before = c.snapshot().epoch;
        assert_eq!(
            c.set_growth_limit(T0, 8.0),
            [ConcurrencyChange {
                last_good: Some(8.0),
                ..change(16.0, 8.0, Reason::LimitLowered)
            }]
        );
        let s = c.snapshot();
        assert_eq!((s.growth_limit, s.cap, s.last_good), (8.0, 8.0, Some(8.0)));
        assert_eq!((s.success_streak, s.epoch), (0, epoch_before + 1));
        // The refusal of the request sent under the old cap does not judge the new one.
        assert_eq!(c.throttled(T0, stale, Throttle::RateLimited, None), []);
        assert_eq!(c.snapshot().cap, 8.0);
    }

    // Line 366.
    #[test]
    fn a_lower_growth_limit_that_is_not_below_the_cap_moves_nothing() {
        let mut c = controller(4, Some(20));
        let epoch = c.snapshot().epoch;
        assert_eq!(c.set_growth_limit(T0, 8.0), []);
        let s = c.snapshot();
        assert_eq!((s.growth_limit, s.cap, s.epoch), (8.0, 4.0, epoch));
    }

    // Line 373.
    #[test]
    fn the_growth_limit_never_falls_below_the_start() {
        let mut c = controller(6, Some(12));
        assert_eq!(c.set_growth_limit(T0, 2.0), []);
        let s = c.snapshot();
        assert_eq!((s.growth_limit, s.cap), (6.0, 6.0));
    }

    // Line 379.
    #[test]
    fn an_idle_reset_goes_back_to_the_start_and_not_to_the_growth_limit() {
        let mut c = controller(4, Some(8));
        c.waiters(T0, 1);
        round_trip(&mut c, K * 10); // cap 8
        c.waiters(T0, 0);
        let later = T0 + CONCURRENCY_IDLE_RESET_MS;
        assert_eq!(c.observe(later), [change(8.0, 4.0, Reason::IdleReset)]);
        let s = c.snapshot();
        assert_eq!((s.cap, s.growth_limit, s.last_good), (4.0, 8.0, None));
    }

    // The seed (line 391).

    // Line 392.
    #[test]
    fn a_seed_puts_the_cap_at_its_target_and_forgets_what_was_learned() {
        let mut c = controller(8, Some(32));
        c.waiters(T0, 1);
        round_trip(&mut c, K + 2); // cap 9, last_good 8, a streak of 2
        let epoch = c.snapshot().epoch;
        assert_eq!(c.seed(T0, 32.0), [change(9.0, 32.0, Reason::Seeded)]);
        let s = c.snapshot();
        assert_eq!(s.cap, 32.0);
        assert_eq!((s.success_streak, s.epoch), (0, epoch + 1));
        assert_eq!((s.last_good, s.last_bad), (None, None));
    }

    // Line 403.
    #[test]
    fn a_seed_above_the_growth_limit_stops_at_it() {
        let mut c = controller(8, Some(20));
        assert_eq!(c.seed(T0, 50.0), [change(8.0, 20.0, Reason::Seeded)]);
    }

    // Line 408.
    #[test]
    fn a_seed_that_is_not_above_the_cap_does_nothing() {
        let mut c = controller(8, Some(32));
        let epoch = c.snapshot().epoch;
        assert_eq!(c.seed(T0, 8.0), []);
        assert_eq!(c.seed(T0, 3.0), []);
        let s = c.snapshot();
        assert_eq!((s.cap, s.epoch), (8.0, epoch));
    }

    // Line 416.
    #[test]
    fn the_first_throttle_behind_a_seed_lowers_by_the_factor() {
        let mut c = controller(8, Some(32));
        c.waiters(T0, 1);
        round_trip(&mut c, K); // last_good 8
        c.seed(T0, 32.0);
        assert_eq!(
            throttle_now(&mut c),
            [ConcurrencyChange {
                last_bad: Some(32.0),
                ..change(32.0, 24.0, Reason::RateLimited)
            }]
        );
    }

    // Line 426.
    #[test]
    fn no_seed_jumps_within_five_minutes_of_any_throttle() {
        let mut c = controller(8, Some(32));
        let stale = c.admitted(T0);
        throttle_now(&mut c); // the current epoch: 8 to 6
        // An old epoch counts as a refusal too.
        c.throttled(T0 + 1_000, stale, Throttle::RateLimited, None);
        assert_eq!(c.snapshot().last_throttled_at, Some(T0 + 1_000));
        assert_eq!(c.seed(T0 + 2_000, 32.0), []);
        assert_eq!(c.snapshot().cap, 6.0);
        // A request stays in flight, so there is no idle reset; five minutes later the seed jumps.
        c.admitted(T0 + 1_000);
        let later = T0 + 1_000 + CONCURRENCY_IDLE_RESET_MS;
        assert_eq!(c.seed(later, 32.0), [change(6.0, 32.0, Reason::Seeded)]);
    }

    // Line 440.
    #[test]
    fn an_idle_reset_forgets_the_last_throttle() {
        let mut c = controller(8, Some(32));
        throttle_now(&mut c);
        let later = T0 + CONCURRENCY_IDLE_RESET_MS;
        assert_eq!(c.observe(later).len(), 1);
        assert_eq!(c.snapshot().last_throttled_at, None);
    }
}
