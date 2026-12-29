//! Port of `packages/services/src/bots/groupResultDelivery.ts` (92 lines): a finished result is kept
//! and sent to the group that its caller fixed. It holds no run of a task and no queue of inputs.
//!
//! It opens nothing itself: the record, the right to send, the send and the time are handed in.
//!
//! WHAT STANDS IN THE RECORD: "unknown" before every send, so that a process that ends meanwhile
//! never takes an uncertain result for one that was not sent. Only a clear refusal makes it
//! "failed", and only a "failed" one is sent again, when the caller asks for it.
//!
//! THE TEXT OF A SEND'S ERROR GOES INTO THE SAVED RECORD (`lastError`), as in the original: NO
//! ADDRESS OF A BOT AND NO TOKEN IN THAT TEXT. Nothing in this file can enforce it; it binds whoever
//! implements [`GroupDeliveryDependencies::send`].
//!
//! NO DEBUG: [`GroupResultDelivery`], whose ports reach the texts of a group, and
//! [`GroupDeliverySendError`], whose text comes from a bot's provider.
//!
//! THE THREADS: none of its own. One lock, held for the ids in flight alone; no port is called and no
//! token is registered under it. One delivery at a time for an id: a second caller waits for the end
//! of the first and gets the same answer. A port that delivers the same id again from inside its own
//! call waits for itself, as in the original (read, not probed).
//!
//! Differences:
//! - THE TOKENS, which the original does not have: `read`, `authorized`, `send` and the wait before a
//!   retry take the caller's; `write` and `on_settled` take none, for a record is not to be torn. A
//!   cancellation during `send` writes nothing further, because the record says "unknown" already,
//!   and that is the truth; one during the wait before a retry leaves "failed". An error of the kind
//!   `Cancelled` from `send` counts as a cancellation whichever token fired, the caller's or one of
//!   the port's own; so does one from the `write` that saves "sent".
//! - A caller that waits behind one that was cancelled does not take over that cancellation. It
//!   begins at the read of the record, so the rule above decides whether anything is sent again.
//! - A port that panics ends its delivery with an error for those who wait; the panic goes on to the
//!   caller whose delivery it was, and `on_settled` is not called then.
//! - `delay` is the clock that is handed in, `Date.now` too.
//! - What `send` throws is always an error with a text. The original also takes a thrown text or
//!   object (3 `difference` rows).
//!
//! Proven by the 56 `delivery` and the 2 `joined` rows of lanes/t26/group_n_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured), and for the tokens and the panic by tests of
//! their own.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use zc_rt::{CancelToken, Clock};
use zc_shared::bots::{BotGroupDelivery, BotGroupDeliveryStatus};
use zc_shared::errors::SharedError;

use super::group_reply::{ReplyTarget, get_unavailable_reply_fallback};

/// How often a refused result is sent again after the wait that the provider asked for.
const MAX_RETRIES: u8 = 2;

/// Why a result was not sent.
pub struct GroupDeliverySendError {
    /// The error. ITS TEXT IS SAVED: see [`GroupDeliveryDependencies::send`].
    pub error: SharedError,
    /// Whether the provider refused it clearly, so that it is certain that nothing was sent.
    pub delivery_rejected: bool,
    /// Whether it was refused because the message that it answers cannot be answered.
    pub delivery_reply_unavailable: bool,
    /// The wait that the provider asks for, in milliseconds.
    pub retry_after_ms: Option<f64>,
}

impl From<SharedError> for GroupDeliverySendError {
    /// An error that says nothing about whether the result was sent.
    fn from(error: SharedError) -> Self {
        GroupDeliverySendError {
            error,
            delivery_rejected: false,
            delivery_reply_unavailable: false,
            retry_after_ms: None,
        }
    }
}

/// What a delivery needs of its surroundings.
pub trait GroupDeliveryDependencies: Send + Sync {
    /// The saved record of a result.
    fn read(&self, id: &str, cancel: &CancelToken)
    -> Result<Option<BotGroupDelivery>, SharedError>;

    /// Saves a record.
    fn write(&self, result: &BotGroupDelivery) -> Result<(), SharedError>;

    /// Whether the result may still be sent to its group.
    fn authorized(
        &self,
        result: &BotGroupDelivery,
        cancel: &CancelToken,
    ) -> Result<bool, SharedError>;

    /// Sends a result and answers the provider's id of the message, where it gives one.
    ///
    /// THE TEXT OF ITS ERROR IS WRITTEN INTO THE SAVED RECORD: NO ADDRESS OF A BOT AND NO TOKEN IN
    /// THAT TEXT.
    fn send(
        &self,
        result: &BotGroupDelivery,
        cancel: &CancelToken,
    ) -> Result<Option<String>, GroupDeliverySendError>;

    /// Is told that a delivery has ended, however it ended. Its error becomes the answer.
    fn on_settled(&self) -> Result<(), SharedError> {
        Ok(())
    }
}

/// The end of one delivery, empty while it runs.
type Flight = OnceLock<Result<(), SharedError>>;

#[derive(Default)]
struct State {
    in_flight: HashMap<String, Arc<Flight>>,
    /// How many callers wait for the end of another's delivery.
    waiting: usize,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Takes a delivery out of those in flight; a later one of the same id stays.
    fn leave(&self, id: &str, flight: &Arc<Flight>) {
        let mut state = self.lock();
        if state
            .in_flight
            .get(id)
            .is_some_and(|it| Arc::ptr_eq(it, flight))
        {
            state.in_flight.remove(id);
        }
    }

    /// The end of another caller's delivery, or the cancellation of this caller.
    fn wait(
        self: &Arc<Self>,
        flight: &Flight,
        cancel: &CancelToken,
    ) -> Result<Result<(), SharedError>, SharedError> {
        let shared = Arc::clone(self);
        let _wake = cancel.on_cancel(move |_| {
            drop(shared.lock());
            shared.changed.notify_all();
        });
        let mut state = self.lock();
        loop {
            if let Some(end) = flight.get() {
                return Ok(end.clone());
            }
            cancel.check()?;
            state.waiting += 1;
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.waiting -= 1;
        }
    }
}

/// Ends a delivery for those who wait for it, also when a port panics.
struct Landing<'a> {
    shared: &'a Shared,
    id: &'a str,
    flight: Arc<Flight>,
    end: Result<(), SharedError>,
}

impl Drop for Landing<'_> {
    fn drop(&mut self) {
        self.shared.leave(self.id, &self.flight);
        // Only this landing sets the end of its flight.
        let _ = self.flight.set(self.end.clone());
        drop(self.shared.lock());
        self.shared.changed.notify_all();
    }
}

/// Keeps and sends finished results.
pub struct GroupResultDelivery {
    deps: Arc<dyn GroupDeliveryDependencies>,
    clock: Arc<dyn Clock>,
    shared: Arc<Shared>,
}

/// A delivery over the ports that are handed in.
pub fn create_group_result_delivery(
    deps: Arc<dyn GroupDeliveryDependencies>,
    clock: Arc<dyn Clock>,
) -> GroupResultDelivery {
    GroupResultDelivery {
        deps,
        clock,
        shared: Arc::default(),
    }
}

impl GroupResultDelivery {
    /// Delivers a result that has no record yet; with `retry` also one whose record says "failed",
    /// as that record holds it. Every other result is left alone.
    pub fn deliver(
        &self,
        result: &BotGroupDelivery,
        retry: bool,
        cancel: &CancelToken,
    ) -> Result<(), SharedError> {
        loop {
            let (flight, is_first) = {
                let mut state = self.shared.lock();
                match state.in_flight.get(&result.id) {
                    Some(flight) => (Arc::clone(flight), false),
                    None => {
                        let flight = Arc::new(Flight::new());
                        state
                            .in_flight
                            .insert(result.id.clone(), Arc::clone(&flight));
                        (flight, true)
                    }
                }
            };
            if is_first {
                return self.land(result, retry, cancel, flight);
            }
            match self.shared.wait(&flight, cancel)? {
                Err(error) if error.is_cancelled() => {}
                end => return end,
            }
        }
    }

    /// Whether a result is on its way.
    pub fn is_in_flight(&self, id: &str) -> bool {
        self.shared.lock().in_flight.contains_key(id)
    }

    /// What a screen shows of a record: "pending" while it is on its way. The "unknown" that stands
    /// on the disk meanwhile serves the recovery after a crash and is no alarm.
    pub fn project(&self, result: BotGroupDelivery) -> BotGroupDelivery {
        if self.is_in_flight(&result.id) {
            BotGroupDelivery {
                status: BotGroupDeliveryStatus::Pending,
                ..result
            }
        } else {
            result
        }
    }

    fn land(
        &self,
        result: &BotGroupDelivery,
        retry: bool,
        cancel: &CancelToken,
        flight: Arc<Flight>,
    ) -> Result<(), SharedError> {
        let mut landing = Landing {
            shared: &self.shared,
            id: &result.id,
            flight,
            end: Err(SharedError::message("The delivery ended without an answer")),
        };
        let end = self.run(result, retry, cancel);
        self.shared.leave(&result.id, &landing.flight);
        let end = self.deps.on_settled().and(end);
        landing.end = end.clone();
        end
    }

    fn marked(
        &self,
        result: &BotGroupDelivery,
        status: BotGroupDeliveryStatus,
    ) -> BotGroupDelivery {
        BotGroupDelivery {
            status,
            updated_at: self.clock.wall_ms(),
            ..result.clone()
        }
    }

    fn run(
        &self,
        result: &BotGroupDelivery,
        retry: bool,
        cancel: &CancelToken,
    ) -> Result<(), SharedError> {
        let mut attempt = match self.deps.read(&result.id, cancel)? {
            None => result.clone(),
            Some(saved) if retry && saved.status == BotGroupDeliveryStatus::Failed => saved,
            Some(_) => return Ok(()),
        };
        let mut retries = 0;
        loop {
            cancel.check()?;
            if !self.deps.authorized(&attempt, cancel)? {
                let invalidated = self.marked(&attempt, BotGroupDeliveryStatus::Invalidated);
                return self.deps.write(&invalidated);
            }
            self.deps
                .write(&self.marked(&attempt, BotGroupDeliveryStatus::Unknown))?;
            let Err(refusal) = self.send(&attempt, cancel) else {
                return Ok(());
            };
            if refusal.error.is_cancelled() {
                return Err(refusal.error);
            }
            let status = if refusal.delivery_rejected {
                BotGroupDeliveryStatus::Failed
            } else {
                BotGroupDeliveryStatus::Unknown
            };
            self.deps.write(&BotGroupDelivery {
                last_error: Some(refusal.error.to_string()),
                ..self.marked(&attempt, status)
            })?;
            if !refusal.delivery_rejected {
                return Ok(());
            }
            // A group's result drops the message it answers, a topic's falls back to the first
            // message of its topic at most; the group itself stays the one that was fixed.
            if refusal.delivery_reply_unavailable
                && let Some(target) = get_unavailable_reply_fallback(&ReplyTarget {
                    reply_to_message_id: attempt.reply_to_message_id.clone(),
                    thread_id: attempt.thread_id.clone(),
                    root_message_id: attempt.root_message_id.clone(),
                })
            {
                attempt.reply_to_message_id = target.reply_to_message_id;
                attempt.thread_id = target.thread_id;
                attempt.root_message_id = target.root_message_id;
                continue;
            }
            match refusal.retry_after_ms {
                Some(after) if after.is_finite() && retries < MAX_RETRIES => {
                    retries += 1;
                    let wait = (after * f64::from(retries)).clamp(250.0, 30_000.0);
                    self.clock
                        .sleep(Duration::from_secs_f64(wait / 1000.0), cancel)?;
                }
                _ => return Ok(()),
            }
        }
    }

    /// Sends and saves that it was sent. A record that cannot be saved counts as a send whose end
    /// is not known, as in the original.
    fn send(
        &self,
        attempt: &BotGroupDelivery,
        cancel: &CancelToken,
    ) -> Result<(), GroupDeliverySendError> {
        let message_id = self.deps.send(attempt, cancel)?;
        let mut sent = self.marked(attempt, BotGroupDeliveryStatus::Sent);
        sent.last_error = None;
        if message_id.is_some() {
            sent.provider_message_id = message_id;
        }
        Ok(self.deps.write(&sent)?)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Weak, mpsc};
    use std::thread;
    use std::time::Instant;

    use serde_json::{Value, json};
    use zc_rt::CancelReason;
    use zc_rt::clock::{FakeClock, Scheduled};
    use zc_rt::error::RtResult;

    use super::*;

    type Task = Box<dyn FnOnce() + Send>;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_n_probe.out");
    const START: i64 = 1_700_000_000_000;
    const LONG: Duration = Duration::from_secs(20);

    type Log = Arc<Mutex<Vec<Value>>>;

    fn rows(kind: &str) -> Vec<(usize, Value)> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .enumerate()
            .filter(|(_, row)| row["kind"] == kind)
            .map(|(at, row)| (at + 1, row))
            .collect()
    }

    fn delivery(value: &Value) -> BotGroupDelivery {
        serde_json::from_value(value.clone()).expect("a delivery")
    }

    fn push(log: &Log, entry: Value) {
        log.lock().expect("a lock").push(entry);
    }

    /// A clock that stands still but for a wait, which it notes and moves by; with a token it
    /// cancels that one instead of waiting.
    struct NotedClock {
        clock: FakeClock,
        log: Log,
        cancels: Option<CancelToken>,
    }

    impl Clock for NotedClock {
        fn now_ms(&self) -> u64 {
            self.clock.now_ms()
        }

        fn wall_ms(&self) -> i64 {
            self.clock.wall_ms()
        }

        fn sleep(&self, duration: Duration, cancel: &CancelToken) -> RtResult<()> {
            let millis = (duration.as_secs_f64() * 1e6).round() / 1000.0;
            push(
                &self.log,
                json!(["delay", zc_json::number::canonical(millis)]),
            );
            if let Some(token) = &self.cancels {
                token.cancel(CancelReason::User);
            }
            cancel.check()?;
            self.clock
                .advance(Duration::from_millis(millis.trunc() as u64));
            Ok(())
        }

        fn schedule(&self, after: Duration, task: Task) -> Scheduled {
            self.clock.schedule(after, task)
        }
    }

    /// The ports of a row, which play its script.
    struct Scripted {
        script: Value,
        log: Log,
        at: Mutex<HashMap<&'static str, usize>>,
    }

    impl Scripted {
        fn next(&self, list: &'static str) -> Value {
            let Some(entries) = self.script[list].as_array() else {
                return json!("ok");
            };
            let mut at = self.at.lock().expect("a lock");
            let at = at.entry(list).or_default();
            *at += 1;
            entries[(*at).min(entries.len()) - 1].clone()
        }
    }

    fn failed(what: &str) -> SharedError {
        SharedError::message(format!("{what} failed"))
    }

    impl GroupDeliveryDependencies for Scripted {
        fn read(&self, id: &str, _: &CancelToken) -> Result<Option<BotGroupDelivery>, SharedError> {
            push(&self.log, json!(["read", id]));
            if self.script["read"] == "!" {
                return Err(failed("read"));
            }
            Ok(self.script.get("saved").map(delivery))
        }

        fn write(&self, result: &BotGroupDelivery) -> Result<(), SharedError> {
            push(&self.log, json!(["write", result]));
            if self.next("write") == "!" {
                return Err(failed("write"));
            }
            Ok(())
        }

        fn authorized(
            &self,
            result: &BotGroupDelivery,
            _: &CancelToken,
        ) -> Result<bool, SharedError> {
            push(&self.log, json!(["authorized", result]));
            let answer = self.next("authorized");
            if answer == "!" {
                return Err(failed("authorized"));
            }
            Ok(answer == "ok")
        }

        fn send(
            &self,
            result: &BotGroupDelivery,
            _: &CancelToken,
        ) -> Result<Option<String>, GroupDeliverySendError> {
            push(&self.log, json!(["send", result]));
            let answer = self.next("send");
            if answer == "ok" {
                return Ok(None);
            }
            if let Some(id) = answer["id"].as_str() {
                return Ok(Some(id.to_owned()));
            }
            let after = &answer["after"];
            Err(GroupDeliverySendError {
                error: SharedError::message(answer["message"].as_str().expect("a message")),
                delivery_rejected: answer["rejected"] == true,
                delivery_reply_unavailable: answer["unavailable"] == true,
                retry_after_ms: after
                    .as_f64()
                    .or_else(|| after.as_str().map(|it| it.parse().expect("a number"))),
            })
        }

        fn on_settled(&self) -> Result<(), SharedError> {
            if self.script["settled"] == "none" {
                return Ok(());
            }
            push(&self.log, json!(["settled"]));
            if self.script["settled"] == "!" {
                return Err(failed("settled"));
            }
            Ok(())
        }
    }

    fn scripted(script: &Value, cancels: Option<CancelToken>) -> (GroupResultDelivery, Log) {
        let log = Log::default();
        let ports = Scripted {
            script: script.clone(),
            log: Arc::clone(&log),
            at: Mutex::default(),
        };
        let clock = NotedClock {
            clock: FakeClock::new(START),
            log: Arc::clone(&log),
            cancels,
        };
        let deliver = create_group_result_delivery(Arc::new(ports), Arc::new(clock));
        (deliver, log)
    }

    #[test]
    fn a_delivery_makes_the_calls_of_the_original() {
        let rows = rows("delivery");
        assert_eq!(rows.len(), 56);
        let mut wrong = Vec::new();
        for (number, row) in &rows {
            let (deliver, log) = scripted(&row["script"], None);
            let given = delivery(&row["given"]);
            let end = deliver.deliver(&given, row["retry"] == true, &CancelToken::new());
            let error = end.err().map(|error| error.to_string());
            let calls = Value::from(log.lock().expect("a lock").clone());
            if calls != row["log"]
                || json!(error) != row["error"]
                || json!(deliver.is_in_flight(&given.id)) != row["inFlight"]
            {
                wrong.push(*number);
            }
        }
        assert!(wrong.is_empty(), "rows of the record: {wrong:?}");
    }

    #[test]
    fn a_cancelled_wait_before_a_retry_leaves_the_refusal() {
        let token = CancelToken::new();
        let script = json!({ "send": [{ "message": "refused", "rejected": true, "after": 300 }] });
        let (deliver, log) = scripted(&script, Some(token.clone()));
        let end = deliver.deliver(&new_result("first"), false, &token);
        assert!(end.is_err_and(|error| error.is_cancelled()), "the answer");
        let calls: Vec<Value> = log.lock().expect("a lock").clone();
        let names: Vec<&Value> = calls.iter().map(|call| &call[0]).collect();
        let expected = [
            "read",
            "authorized",
            "write",
            "send",
            "write",
            "delay",
            "settled",
        ];
        assert_eq!(names, expected);
        assert_eq!(calls[4][1]["status"], "failed");
    }

    fn new_result(text: &str) -> BotGroupDelivery {
        delivery(&json!({
            "id": "d1", "taskId": "t1", "text": text, "status": "pending", "updatedAt": 1,
        }))
    }

    /// What the held send does when it is let go.
    #[derive(Clone, Copy, PartialEq)]
    enum LetGo {
        Answers,
        HeedsItsToken,
        Panics,
    }

    /// Ports that keep a record and hold every send until the test lets it go.
    struct Held {
        let_go: LetGo,
        settled_fails: bool,
        saved: Mutex<Option<BotGroupDelivery>>,
        sent: Mutex<Vec<String>>,
        reads: AtomicUsize,
        entered: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
        delivery: OnceLock<Weak<GroupResultDelivery>>,
        in_flight_at_settled: OnceLock<bool>,
    }

    impl GroupDeliveryDependencies for Held {
        fn read(&self, _: &str, _: &CancelToken) -> Result<Option<BotGroupDelivery>, SharedError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok(self.saved.lock().expect("a lock").clone())
        }

        fn write(&self, result: &BotGroupDelivery) -> Result<(), SharedError> {
            *self.saved.lock().expect("a lock") = Some(result.clone());
            Ok(())
        }

        fn authorized(&self, _: &BotGroupDelivery, _: &CancelToken) -> Result<bool, SharedError> {
            Ok(true)
        }

        fn send(
            &self,
            result: &BotGroupDelivery,
            cancel: &CancelToken,
        ) -> Result<Option<String>, GroupDeliverySendError> {
            self.sent.lock().expect("a lock").push(result.id.clone());
            let _ = self.entered.send(());
            let _ = self
                .release
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .recv_timeout(LONG);
            assert!(self.let_go != LetGo::Panics, "the double panics");
            if self.let_go == LetGo::HeedsItsToken {
                cancel.check().map_err(SharedError::from)?;
            }
            Ok(None)
        }

        fn on_settled(&self) -> Result<(), SharedError> {
            let delivery = self.delivery.get().and_then(Weak::upgrade);
            if let Some(delivery) = delivery {
                let _ = self.in_flight_at_settled.set(delivery.is_in_flight("d1"));
            }
            if self.settled_fails {
                return Err(failed("settled"));
            }
            Ok(())
        }
    }

    /// The end of a caller: nothing when it did not come within the limit.
    type End = Option<Result<(), SharedError>>;

    struct Pair {
        ports: Arc<Held>,
        deliver: Arc<GroupResultDelivery>,
        first: (CancelToken, mpsc::Receiver<Result<(), SharedError>>),
        second: (CancelToken, mpsc::Receiver<Result<(), SharedError>>),
        release: mpsc::Sender<()>,
    }

    /// Two callers of one id: the first is held in its send, the second waits behind it.
    fn pair(let_go: LetGo, settled_fails: bool, second: BotGroupDelivery) -> Pair {
        let (entered, has_entered) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let ports = Arc::new(Held {
            let_go,
            settled_fails,
            saved: Mutex::default(),
            sent: Mutex::default(),
            reads: AtomicUsize::new(0),
            entered,
            release: Mutex::new(released),
            delivery: OnceLock::new(),
            in_flight_at_settled: OnceLock::new(),
        });
        let deliver = Arc::new(create_group_result_delivery(
            Arc::<Held>::clone(&ports),
            Arc::new(FakeClock::new(START)),
        ));
        let _ = ports.delivery.set(Arc::downgrade(&deliver));
        let call = |result: BotGroupDelivery, retry: bool| {
            let (token, deliver) = (CancelToken::new(), Arc::clone(&deliver));
            let (answer, answered) = mpsc::channel();
            let own = token.clone();
            thread::spawn(move || {
                let _ = answer.send(deliver.deliver(&result, retry, &own));
            });
            (token, answered)
        };
        let first = call(new_result("first"), false);
        has_entered.recv_timeout(LONG).expect("the first send");
        let second = call(second, true);
        let begun = Instant::now();
        while deliver.shared.lock().waiting == 0 {
            assert!(begun.elapsed() < LONG, "the second caller waits");
            thread::yield_now();
        }
        Pair {
            ports,
            deliver,
            first,
            second,
            release,
        }
    }

    fn end(caller: &(CancelToken, mpsc::Receiver<Result<(), SharedError>>)) -> End {
        caller.1.recv_timeout(LONG).ok()
    }

    #[test]
    fn two_callers_of_one_result_send_it_once() {
        let rows = rows("joined");
        assert_eq!(rows.len(), 2);
        for (number, row) in &rows {
            let pair = pair(
                LetGo::Answers,
                row["settled"] == "!",
                delivery(&row["second"]),
            );
            let status = |id: &str| {
                let mut record = new_result("saved");
                record.id = id.to_owned();
                record.status = BotGroupDeliveryStatus::Unknown;
                json!(pair.deliver.project(record).status)
            };
            let during = &row["during"];
            assert_eq!(json!(pair.deliver.is_in_flight("d1")), during["inFlight"]);
            assert_eq!(status("d1"), during["projected"], "row {number}");
            assert_eq!(status("d9"), during["projectedOther"], "row {number}");
            let _ = pair.release.send(());
            let ends = [end(&pair.first), end(&pair.second)].map(|end| {
                let end = end.expect("an end within the limit");
                end.err().map(|error| error.to_string())
            });
            assert_eq!(json!(ends), row["errors"], "row {number}");
            let sent = pair.ports.sent.lock().expect("a lock").clone();
            assert_eq!(json!(sent), row["sends"], "row {number}");
            let at_settled = pair.ports.in_flight_at_settled.get();
            assert_eq!(json!(at_settled), row["inFlightAtSettled"], "row {number}");
            assert_eq!(status("d1"), row["projectedAfter"], "row {number}");
        }
    }

    #[test]
    fn a_waiter_behind_a_cancelled_send_begins_at_the_record() {
        let pair = pair(LetGo::HeedsItsToken, false, new_result("second"));
        pair.first.0.cancel(CancelReason::User);
        let _ = pair.release.send(());
        // A second send, which must not come, would be let go as well.
        let _ = pair.release.send(());
        let first = end(&pair.first).expect("the first caller's end");
        assert!(
            first.is_err_and(|error| error.is_cancelled()),
            "the first caller"
        );
        let second = end(&pair.second).expect("the second caller's end");
        assert!(second.is_ok(), "the second caller");
        assert_eq!(pair.ports.reads.load(Ordering::SeqCst), 2);
        assert_eq!(pair.ports.sent.lock().expect("a lock").len(), 1);
        let saved = pair.ports.saved.lock().expect("a lock").clone();
        let status = saved.map(|saved| (saved.status, saved.last_error.is_some()));
        assert_eq!(status, Some((BotGroupDeliveryStatus::Unknown, false)));
    }

    #[test]
    fn a_waiter_heeds_its_own_token() {
        let pair = pair(LetGo::Answers, false, new_result("second"));
        pair.second.0.cancel(CancelReason::User);
        let second = end(&pair.second);
        let still_sending = pair.deliver.is_in_flight("d1");
        let _ = pair.release.send(());
        let first = end(&pair.first).expect("the first caller's end");
        let second = second.expect("the second caller's end");
        assert!(
            second.is_err_and(|error| error.is_cancelled()),
            "the second caller"
        );
        assert!(still_sending, "the first delivery goes on");
        assert!(first.is_ok(), "the first caller");
    }

    #[test]
    fn a_port_that_panics_leaves_nobody_waiting() {
        let pair = pair(LetGo::Panics, false, new_result("second"));
        let _ = pair.release.send(());
        let second = end(&pair.second);
        pair.second.0.cancel(CancelReason::User);
        let second = second.expect("the second caller's end");
        assert!(
            second.is_err_and(|error| !error.is_cancelled()),
            "the second caller"
        );
        assert!(end(&pair.first).is_none(), "the panic is the first's");
        assert!(!pair.deliver.is_in_flight("d1"), "nothing is on its way");
    }
}
