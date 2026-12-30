//! Port of `apps/zcode-cli/packages/cli/src/tui-session-event-relay.ts` (63 lines): the relay of
//! the session's events to the interface, which outlives the app of the moment.
//!
//! It is a module of its own so that one property can be tested alone: when the app is replaced,
//! the subscription moves to the new one. Where that is forgotten nothing looks broken, but the
//! interface never again gets an event from outside a turn (the progress of a workflow, a turn
//! that a notice started).
//!
//! The rows of lanes/t23/tui_session_event_relay_probe.out and the original's own seven cases hold
//! what one thread does. One test puts two threads at the relay: an event of the old attachment
//! while another thread stands in a `reattach` and behind it, and a `reattach` that overtakes
//! another thread's first subscribing. Not tested: two events that are fanned out at once, and a
//! sink that is called behind its end.
//!
//! The lock: there is one, and it is never held while a sink, a subscribing or a detaching runs.
//! Each attachment has a number. An event is fanned out only if its attachment is still the last
//! one when it arrives, and a subscription that was overtaken while it was made is detached at
//! once.
//!
//! What threads change, against the original's one thread:
//! - The runtime calls its sinks without a lock, over a copy of their list (`notify_event_sinks` of
//!   zc-core), so two events of two threads can be fanned out at once, and an event can arrive
//!   behind the end of its subscription. The number drops the second kind.
//! - A sink can be called once more after its end has returned on another thread.
//!
//! Other differences from the TypeScript:
//! - `currentRuntime` and `readSubscriber` are one function here, [`SubscribeSessionEvents`]: it
//!   takes the runtime of the moment and subscribes, or gives nothing where that is not possible.
//! - Two sinks are the same where they are one `Arc` (its address); then they are one entry, as in
//!   the original's set.
//! - The end of a sink can be called once alone. In the original a second call also takes away an
//!   entry that the same sink has made since.
//! - A sink that attaches again while the subscribing itself sends an event leaves two
//!   subscriptions in the original; here the overtaken one is detached.
//! - A sink that panics: as in the original the other sinks do not get that event and the next one
//!   is fanned out again. The panic goes on into the runtime's call; the original's runtime catches
//!   the error there and logs it, the port's does not.
//!
//! Nothing in the program calls this file until `tui_prompt_handler.rs` is ported.

use std::sync::{Arc, Mutex, MutexGuard};

use zc_contracts::events::session_events::SessionEvent;
use zc_tui::types::{TuiSessionEventSink, TuiUnsubscribe};

use crate::runtime_event_subscriber::{DetachEvents, OnSessionEvent};

/// Subscribes to the runtime of the moment; `None` where it cannot be subscribed.
pub type SubscribeSessionEvents = Arc<dyn Fn(OnSessionEvent) -> Option<DetachEvents> + Send + Sync>;

/// `TuiSessionEventRelay`. A clone is another handle to the same relay. The subscription holds one
/// too, so a relay that is attached lives until [`Self::detach`] or until its last sink ends.
#[derive(Clone)]
pub struct TuiSessionEventRelay {
    subscribe: SubscribeSessionEvents,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// The sinks in the order of their joining, each with its place in it. A place is never given
    /// twice, so a sink that joins again stands behind all others.
    sinks: Vec<(u64, TuiSessionEventSink)>,
    /// The last place given.
    last_place: u64,
    /// The number of the last attachment that was begun, or ended.
    attachment: u64,
    /// Ends the subscription that stands (`detachCurrent`).
    detach: Option<DetachEvents>,
}

impl State {
    /// Makes every attachment so far an old one. The answer is the new number, and what the caller
    /// calls behind the lock to end the subscription that stood.
    fn turn_over(&mut self) -> (u64, Option<DetachEvents>) {
        self.attachment += 1;
        (self.attachment, self.detach.take())
    }
}

/// `createTuiSessionEventRelay`.
pub fn create_tui_session_event_relay(subscribe: SubscribeSessionEvents) -> TuiSessionEventRelay {
    TuiSessionEventRelay {
        subscribe,
        state: Arc::default(),
    }
}

impl TuiSessionEventRelay {
    /// `addSink`: registers a sink; the answer ends it. The first sink attaches.
    pub fn add_sink(&self, sink: TuiSessionEventSink) -> TuiUnsubscribe {
        let begun = {
            let mut state = self.state();
            if !state.sinks.iter().any(|(_, other)| same(other, &sink)) {
                state.last_place += 1;
                let place = state.last_place;
                state.sinks.push((place, Arc::clone(&sink)));
            }
            (state.sinks.len() == 1).then(|| state.turn_over())
        };
        if let Some((number, old)) = begun {
            self.attach(number, old);
        }
        let relay = self.clone();
        Box::new(move || {
            let old = {
                let mut state = relay.state();
                state.sinks.retain(|(_, other)| !same(other, &sink));
                if state.sinks.is_empty() {
                    state.turn_over().1
                } else {
                    None
                }
            };
            if let Some(end) = old {
                end();
            }
        })
    }

    /// `reattach`, after the app was replaced: ends the old subscription, then subscribes to the
    /// runtime of the moment. Without a sink nothing is subscribed.
    pub fn reattach(&self) {
        let (number, old) = self.state().turn_over();
        self.attach(number, old);
    }

    /// `detach`: ends the subscription; the sinks stay registered.
    pub fn detach(&self) {
        let (_, old) = self.state().turn_over();
        if let Some(end) = old {
            end();
        }
    }

    /// `isAttached` (for tests and for a diagnosis).
    pub fn is_attached(&self) -> bool {
        self.state().detach.is_some()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Makes the attachment `number`, behind the end of the one before it.
    fn attach(&self, number: u64, old: Option<DetachEvents>) {
        if let Some(end) = old {
            end();
        }
        if self.state().sinks.is_empty() {
            return;
        }
        let relay = self.clone();
        let made = (self.subscribe)(Arc::new(move |event| relay.fan_out(number, event)));
        let overtaken = {
            let mut state = self.state();
            if state.attachment == number {
                state.detach = made;
                None
            } else {
                made
            }
        };
        if let Some(end) = overtaken {
            end();
        }
    }

    /// One event of the attachment `number`. The number is asked once: a sink that attaches or
    /// detaches in its call does not take this event from those behind it.
    fn fan_out(&self, number: u64, event: &SessionEvent) {
        if self.state().attachment != number {
            return;
        }
        let mut place = 0;
        loop {
            // The next sink is looked for anew each time, as the original's walk over its set does:
            // one that left before its turn is passed over, one that joined meanwhile is found.
            let next = {
                let state = self.state();
                let next = state.sinks.iter().find(|(other, _)| *other > place);
                next.cloned()
            };
            let Some((found, sink)) = next else {
                return;
            };
            place = found;
            sink(event);
        }
    }
}

/// Whether two handles are one sink.
fn same(one: &TuiSessionEventSink, other: &TuiSessionEventSink) -> bool {
    std::ptr::addr_eq(Arc::as_ptr(one), Arc::as_ptr(other))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    use std::sync::{Mutex, MutexGuard, OnceLock};

    use serde_json::{Value, json};
    use zc_contracts::events::session_events::SessionEvent;

    use super::*;

    /// The doubles of the runtimes and of the sinks, as the probe has them.
    #[derive(Default)]
    struct Doubles {
        log: Vec<String>,
        current: String,
        live: Vec<(String, u64, OnSessionEvent)>,
        subscriptions: u64,
        sinks: HashMap<String, TuiSessionEventSink>,
        calls: HashMap<String, usize>,
        ends: HashMap<String, TuiUnsubscribe>,
    }

    struct World {
        relay: OnceLock<TuiSessionEventRelay>,
        /// What a sink does in its first call, its second and so on.
        on: Value,
        doubles: Mutex<Doubles>,
    }

    fn event(id: &str) -> SessionEvent {
        serde_json::from_value(json!({
            "id": id, "sessionId": "ses_1", "type": "dynamic_workflow_run_progress",
            "timestamp": 5, "traceId": "trace_1", "sequenceNumber": 3,
            "payload": {
                "runId": "run", "sequence": 1, "eventType": "log", "payload": {}
            },
        }))
        .expect("a session event")
    }

    fn id_of(event: &SessionEvent) -> String {
        let value = serde_json::to_value(event).expect("an event");
        value["id"].as_str().expect("an id").to_owned()
    }

    impl World {
        fn new(on: Value) -> Arc<World> {
            let world = Arc::new(World {
                relay: OnceLock::new(),
                on,
                doubles: Mutex::new(Doubles {
                    current: "first".to_owned(),
                    ..Doubles::default()
                }),
            });
            let of = Arc::clone(&world);
            let relay = create_tui_session_event_relay(Arc::new(move |on| of.subscribe(on)));
            assert!(world.relay.set(relay).is_ok(), "a new world has no relay");
            world
        }

        fn doubles(&self) -> MutexGuard<'_, Doubles> {
            self.doubles.lock().unwrap_or_else(|p| p.into_inner())
        }

        fn relay(&self) -> &TuiSessionEventRelay {
            self.relay.get().expect("the relay")
        }

        fn subscribe(self: &Arc<World>, on_event: OnSessionEvent) -> Option<DetachEvents> {
            let (name, number) = {
                let mut doubles = self.doubles();
                let name = doubles.current.clone();
                if name == "none" {
                    return None;
                }
                doubles.log.push(format!("attach {name}"));
                doubles.subscriptions += 1;
                let number = doubles.subscriptions;
                let live = (name.clone(), number, Arc::clone(&on_event));
                doubles.live.push(live);
                (name, number)
            };
            if name == "eager" {
                on_event(&event("now"));
            }
            let world = Arc::clone(self);
            Some(Box::new(move || {
                let mut doubles = world.doubles();
                doubles.log.push(format!("detach {name}"));
                doubles.live.retain(|(_, other, _)| *other != number);
            }))
        }

        fn sink(self: &Arc<World>, name: &str) -> TuiSessionEventSink {
            let (world, own) = (Arc::clone(self), name.to_owned());
            let sink = move |event: &SessionEvent| {
                let call = {
                    let mut doubles = world.doubles();
                    doubles.log.push(format!("{own}:{}", id_of(event)));
                    let calls = doubles.calls.entry(own.clone()).or_default();
                    *calls += 1;
                    *calls - 1
                };
                let ops = world.on[&own][call].as_array();
                for op in ops.into_iter().flatten() {
                    world.step(op);
                }
            };
            let mut doubles = self.doubles();
            let known = doubles.sinks.entry(name.to_owned());
            Arc::clone(known.or_insert_with(|| Arc::new(sink)))
        }

        fn step(self: &Arc<World>, op: &Value) {
            let word = |at: usize| op[at].as_str().unwrap_or_default().to_owned();
            match word(0).as_str() {
                "add" => {
                    let end = self.relay().add_sink(self.sink(&word(1)));
                    self.doubles().ends.insert(word(2), end);
                }
                "end" => {
                    let end = self.doubles().ends.remove(&word(1));
                    end.expect("an end that was not called")();
                }
                "reattach" => self.relay().reattach(),
                "detach" => self.relay().detach(),
                "swap" => self.doubles().current = word(1),
                // Unwinds without the panic hook, so that no trace is printed.
                "throw" => resume_unwind(Box::new("the sink fails")),
                "emit" => {
                    let (runtime, event) = (word(1), event(&word(2)));
                    let live = self.doubles().live.clone();
                    for (name, _, send) in live {
                        if name == runtime {
                            send(&event);
                        }
                    }
                }
                other => panic!("no such op: {other}"),
            }
        }
    }

    /// What the ops leave in the log, with the state of the relay behind each.
    fn play(on: &Value, ops: &Value) -> Vec<String> {
        let world = World::new(on.clone());
        for op in ops.as_array().expect("the ops") {
            let failed = catch_unwind(AssertUnwindSafe(|| world.step(op))).is_err();
            if failed {
                assert_eq!(op[0], "emit", "only an event may fail");
                world.doubles().log.push("threw".to_owned());
            }
            let state = if world.relay().is_attached() {
                "on"
            } else {
                "off"
            };
            world.doubles().log.push(state.to_owned());
        }
        world.doubles().log.clone()
    }

    /// Every row of lanes/t23/tui_session_event_relay_probe.out.
    #[test]
    fn one_thread_sees_what_the_original_shows() {
        let record = include_str!("../../../lanes/t23/tui_session_event_relay_probe.out");
        let (mut rows, mut wrong) = (0, Vec::new());
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            rows += 1;
            if json!(play(&row["on"], &row["ops"])) != row["log"] {
                wrong.push(row["name"].as_str().unwrap_or_default().to_owned());
            }
        }
        assert_eq!(rows, 22);
        assert!(wrong.is_empty(), "{} differ: {wrong:?}", wrong.len());
    }

    /// tests/tui-session-event-relay.test.ts, its seven cases by their line.
    #[test]
    fn the_cases_of_the_originals_own_test() {
        let ends_itself = json!({ "A": [[["end", "1"]]] });
        let cases = [
            (
                "42: the first sink attaches to the current runtime",
                json!({}),
                json!([["detach"], ["add", "A", "1"], ["emit", "first", "e1"]]),
                json!(["off", "attach first", "on", "A:e1", "on"]),
            ),
            (
                "59: reattach after an app swap",
                json!({}),
                json!([
                    ["add", "A", "1"],
                    ["emit", "first", "before-swap"],
                    ["swap", "second"],
                    ["reattach"],
                    ["emit", "second", "after-swap"],
                    ["emit", "first", "orphan"]
                ]),
                json!([
                    "attach first",
                    "on",
                    "A:before-swap",
                    "on",
                    "on",
                    "detach first",
                    "attach second",
                    "on",
                    "A:after-swap",
                    "on",
                    "on"
                ]),
            ),
            (
                "86: remains attached across two app swaps",
                json!({}),
                json!([
                    ["add", "A", "1"],
                    ["swap", "second"],
                    ["reattach"],
                    ["swap", "third"],
                    ["reattach"]
                ]),
                json!([
                    "attach first",
                    "on",
                    "on",
                    "detach first",
                    "attach second",
                    "on",
                    "on",
                    "detach second",
                    "attach third",
                    "on"
                ]),
            ),
            (
                "104: reattach with no sinks stays detached",
                json!({}),
                json!([["reattach"]]),
                json!(["off"]),
            ),
            (
                "113: the last sink detaches the runtime",
                json!({}),
                json!([
                    ["add", "A", "1"],
                    ["add", "B", "2"],
                    ["end", "1"],
                    ["end", "2"]
                ]),
                json!(["attach first", "on", "on", "on", "detach first", "off"]),
            ),
            (
                "126: a runtime without a subscription",
                json!({}),
                json!([["swap", "none"], ["add", "A", "1"], ["reattach"]]),
                json!(["off", "off", "off"]),
            ),
            (
                "136: a sink that ends itself does not break the event",
                ends_itself,
                json!([
                    ["add", "A", "1"],
                    ["add", "B", "2"],
                    ["emit", "first", "e1"],
                    ["emit", "first", "e2"]
                ]),
                json!([
                    "attach first",
                    "on",
                    "on",
                    "A:e1",
                    "B:e1",
                    "on",
                    "B:e2",
                    "on"
                ]),
            ),
        ];
        let mut wrong = Vec::new();
        for (case, on, ops, owed) in cases {
            if json!(play(&on, &ops)) != owed {
                wrong.push(case);
            }
        }
        assert!(wrong.is_empty(), "{} differ: {wrong:?}", wrong.len());
    }

    /// The port's own: the runtime still holds the callback of a subscription that has ended.
    #[test]
    fn a_late_event_of_an_old_attachment_is_dropped() {
        let world = World::new(json!({}));
        world.step(&json!(["add", "A", "1"]));
        let old = world.doubles().live.first().map(|live| Arc::clone(&live.2));
        let old = old.expect("the first sink attaches");
        old(&event("early"));
        world.step(&json!(["reattach"]));
        old(&event("late"));
        world.step(&json!(["emit", "first", "e1"]));
        let owed = [
            "attach first",
            "A:early",
            "detach first",
            "attach first",
            "A:e1",
        ];
        assert_eq!(world.doubles().log, owed);
    }

    /// The port's own: an attachment that begins while another is being made is the one that
    /// stays; the original keeps both.
    #[test]
    fn an_overtaken_subscription_is_detached() {
        let on = json!({ "A": [[["reattach"]]] });
        let ops = json!([
            ["swap", "eager"],
            ["add", "A", "1"],
            ["emit", "eager", "e1"]
        ]);
        let owed = [
            "off",
            "attach eager",
            "A:now",
            "attach eager",
            "A:now",
            "detach eager",
            "on",
            "A:e1",
            "on",
        ];
        assert_eq!(play(&on, &ops), owed);
    }

    /// The port's own: two threads at the relay, held at latches. No sleep and no clock of the
    /// wall; a wait has a watchdog that no passing run waits for.
    mod threads {
        use std::sync::{Arc, Condvar, Mutex, MutexGuard};
        use std::thread;
        use std::time::Duration;

        use zc_tui::types::TuiSessionEventSink;

        use super::super::{TuiSessionEventRelay, create_tui_session_event_relay};
        use super::{event, id_of};
        use crate::runtime_event_subscriber::OnSessionEvent;

        const WATCHDOG: Duration = Duration::from_secs(5);

        fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
            value.lock().unwrap_or_else(|p| p.into_inner())
        }

        #[derive(Default)]
        struct Latch {
            open: Mutex<bool>,
            changed: Condvar,
        }

        impl Latch {
            fn open(&self) {
                *lock(&self.open) = true;
                self.changed.notify_all();
            }

            fn wait(&self, what: &str) {
                let (open, _) = self
                    .changed
                    .wait_timeout_while(lock(&self.open), WATCHDOG, |open| !*open)
                    .unwrap_or_else(|p| p.into_inner());
                let opened = *open;
                drop(open);
                assert!(opened, "{what}: not within {WATCHDOG:?}");
            }
        }

        /// A runtime that holds one subscribing, the one with the number `held`, until `go_on`.
        #[derive(Default)]
        struct Runtime {
            held: usize,
            begun: Latch,
            go_on: Latch,
            callbacks: Mutex<Vec<OnSessionEvent>>,
            log: Mutex<Vec<String>>,
        }

        impl Runtime {
            fn holding(held: usize) -> (Arc<Runtime>, TuiSessionEventRelay) {
                let runtime = Arc::new(Runtime {
                    held,
                    ..Runtime::default()
                });
                let at = Arc::clone(&runtime);
                let relay = create_tui_session_event_relay(Arc::new(move |callback| {
                    let number = {
                        let mut callbacks = lock(&at.callbacks);
                        callbacks.push(callback);
                        callbacks.len()
                    };
                    at.tell(format!("attach {number}"));
                    if number == at.held {
                        at.begun.open();
                        at.go_on.wait("the held subscribing goes on");
                    }
                    let ended = Arc::clone(&at);
                    Some(Box::new(move || ended.tell(format!("detach {number}"))))
                }));
                (runtime, relay)
            }

            fn tell(&self, what: String) {
                lock(&self.log).push(what);
            }

            fn sink(self: &Arc<Self>) -> TuiSessionEventSink {
                let runtime = Arc::clone(self);
                Arc::new(move |event| runtime.tell(id_of(event)))
            }

            /// Sends an event through the callback of the subscription `number`, as a runtime does
            /// that took its list of callbacks before that subscription ended.
            fn send(&self, number: usize, id: &str) {
                let callback = Arc::clone(&lock(&self.callbacks)[number - 1]);
                callback(&event(id));
            }
        }

        #[test]
        fn two_threads_leave_the_last_attachment_alone() {
            let mut wrong = Vec::new();

            // Another thread stands inside `reattach`, in its subscribing, while an event of the
            // old attachment arrives here; one more arrives behind the end of that call.
            let (runtime, relay) = Runtime::holding(2);
            let _end = relay.add_sink(runtime.sink());
            runtime.send(1, "early");
            thread::scope(|threads| {
                let moving = threads.spawn(|| relay.reattach());
                runtime.begun.wait("the second subscribing begins");
                runtime.send(1, "between");
                runtime.go_on.open();
                moving.join().expect("the other thread's reattach ends");
            });
            runtime.send(1, "behind");
            runtime.send(2, "new");
            if *lock(&runtime.log) != ["attach 1", "early", "detach 1", "attach 2", "new"] {
                wrong.push("a late event of the old attachment is dropped");
            }

            // Another thread stands in the first subscribing while a `reattach` here overtakes it.
            let (runtime, relay) = Runtime::holding(1);
            thread::scope(|threads| {
                let joining = threads.spawn(|| relay.add_sink(runtime.sink()));
                runtime.begun.wait("the first subscribing begins");
                relay.reattach();
                runtime.go_on.open();
                let _end = joining.join().expect("the other thread's joining ends");
            });
            runtime.send(2, "new");
            relay.detach();
            if *lock(&runtime.log) != ["attach 1", "attach 2", "detach 1", "new", "detach 2"] {
                wrong.push("an overtaken subscription is detached at once");
            }

            assert!(wrong.is_empty(), "{} differ: {wrong:?}", wrong.len());
        }
    }
}
