//! Port of `packages/services/src/bots/topicContinuation.ts` (112 lines): new messages in a topic stop
//! its run, wait for their material and go on together as one input.
//!
//! NO DEBUG: [`TopicContinuation`] holds messages of users. No error text of this file names one.
//!
//! THE THREADS: one thread drains the messages while there are any, and one prepares each message;
//! both are named and stand in the registry of zc_rt. No lock is held while a port or a preparation
//! runs.
//!
//! THE TOKENS: the original leaves a call of `readRunningRun`, of `stopAndWait` and a preparation
//! behind when `cancel` is called, and never looks at their answers again. Here these three are given
//! a token that [`TopicContinuation::cancel`] fires, and are to return soon after it. `submit` and
//! `failed` get none, for the original waits for both even then.
//!
//! RECORDED DEVIATION: when `failed` fails itself, the drain of the original ends with that error,
//! which goes to whoever waits in `settled`; when nobody waits the engine ends the process over a
//! rejection that nobody handles (READ, NOT PROBED). Here the error is kept and handed to the next
//! caller of [`TopicContinuation::settled`], once, also to one that comes later.
//!
//! Kept from the original: a `failed` that fails for lost material is called again, with that error
//! and the messages that arrived since, be it none.
//!
//! Proven by the 24 `continuation` rows of lanes/t26/group_h_probe.out, which hold the 8 cases of the
//! original's botTopicContinuation.test.ts (node 26.15.0; 24.14.0, which the original pins, is not
//! measured), and for the kept error by a test of its own.

use std::sync::Arc;

use zc_rt::CancelToken;
use zc_shared::errors::SharedError;

/// What a continuation needs of its surroundings.
pub trait TopicContinuationPorts<T>: Send + Sync {
    /// The run that is at work in the topic.
    fn read_running_run(&self, cancel: &CancelToken) -> Result<Option<String>, SharedError>;

    /// Stops a run and waits for its final state; that the call to stop it has returned does not
    /// mean that it has ended.
    fn stop_and_wait(&self, run_id: &str, cancel: &CancelToken) -> Result<(), SharedError>;

    /// Hands the messages to the admission that stands. No queue of accepted inputs is made here.
    fn submit(&self, messages: Vec<T>) -> Result<(), SharedError>;

    /// Is told which messages were not submitted, and why.
    fn failed(&self, message_ids: &[String], error: &SharedError) -> Result<(), SharedError>;
}

/// A message that is not submitted.
struct Pending<T> {
    number: u64,
    id: String,
    /// Its material, or why there is none; nothing while it is prepared.
    prepared: Option<Result<T, SharedError>>,
}

struct State<T> {
    /// In the order of their arrival.
    pending: Vec<Pending<T>>,
    next_number: u64,
    seen: std::collections::HashSet<String>,
    /// How often `cancel` was called, and the token that its next call fires.
    generation: u64,
    cancellation: CancelToken,
    is_draining: bool,
    /// The error of a drain that nobody has been given yet.
    kept_error: Option<SharedError>,
}

struct Shared<T> {
    ports: Arc<dyn TopicContinuationPorts<T>>,
    state: std::sync::Mutex<State<T>>,
    changed: std::sync::Condvar,
}

/// Why a batch did not go on, with the ids of its messages when it had been submitted.
type Failure = (Option<Vec<String>>, SharedError);

impl<T> Shared<T> {
    fn lock(&self) -> std::sync::MutexGuard<'_, State<T>> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn wait<'a>(
        &self,
        state: std::sync::MutexGuard<'a, State<T>>,
    ) -> std::sync::MutexGuard<'a, State<T>> {
        self.changed
            .wait(state)
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Goes on until no message is left.
    fn drain(&self) {
        loop {
            let (generation, cancelled) = {
                let mut state = self.lock();
                if state.pending.is_empty() {
                    state.is_draining = false;
                    drop(state);
                    self.changed.notify_all();
                    return;
                }
                (state.generation, state.cancellation.clone())
            };
            let Err((submitted, error)) = self.go_on(generation, &cancelled) else {
                continue;
            };
            let ids = {
                let mut state = self.lock();
                if state.generation != generation {
                    continue;
                }
                submitted.unwrap_or_else(|| {
                    let pending = std::mem::take(&mut state.pending);
                    pending.into_iter().map(|it| it.id).collect()
                })
            };
            if let Err(error) = self.ports.failed(&ids, &error) {
                self.lock().kept_error.get_or_insert(error);
                self.changed.notify_all();
            }
        }
    }

    /// Stops the run, waits for the material of all messages and submits them as one input. A
    /// round whose generation is over ends without a word.
    fn go_on(&self, generation: u64, cancelled: &CancelToken) -> Result<(), Failure> {
        let before = |error| (None, error);
        let run_id = self.ports.read_running_run(cancelled).map_err(before)?;
        if self.lock().generation != generation {
            return Ok(());
        }
        // The run is stopped before the material is waited for, so that an attachment that takes
        // long does not let the run go on meanwhile.
        if let Some(run_id) = run_id.filter(|it| !it.is_empty()) {
            self.ports
                .stop_and_wait(&run_id, cancelled)
                .map_err(before)?;
        }
        let batch = {
            let mut state = self.lock();
            loop {
                if state.generation != generation {
                    return Ok(());
                }
                // What arrives while the material is waited for belongs to the same input.
                if state.pending.iter().all(|it| it.prepared.is_some()) {
                    break std::mem::take(&mut state.pending);
                }
                state = self.wait(state);
            }
        };
        let ids: Vec<String> = batch.iter().map(|it| it.id.clone()).collect();
        let materials: Result<Vec<T>, SharedError> =
            batch.into_iter().filter_map(|it| it.prepared).collect();
        match materials {
            Ok(messages) => self
                .ports
                .submit(messages)
                .map_err(|error| (Some(ids), error)),
            Err(error) => self.ports.failed(&ids, &error).map_err(before),
        }
    }
}

/// Puts the answer of a preparation into its message when it is dropped, also after a panic.
struct Preparation<T> {
    shared: Arc<Shared<T>>,
    number: u64,
    answer: Option<Result<T, SharedError>>,
}

impl<T> Drop for Preparation<T> {
    fn drop(&mut self) {
        let answer = self.answer.take().unwrap_or_else(|| {
            let text = "the preparation ended without an answer";
            Err(SharedError::message(text))
        });
        let mut state = self.shared.lock();
        // A message that was dropped meanwhile is no longer there.
        let message = state.pending.iter_mut().find(|it| it.number == self.number);
        if let Some(message) = message {
            message.prepared = Some(answer);
        }
        drop(state);
        self.shared.changed.notify_all();
    }
}

/// Brings together what is not submitted yet. The state of a run is always asked of the ports.
pub struct TopicContinuation<T> {
    shared: Arc<Shared<T>>,
}

/// A continuation without a message.
pub fn create_topic_continuation<T: Send + 'static>(
    ports: Arc<dyn TopicContinuationPorts<T>>,
) -> TopicContinuation<T> {
    let state = State {
        pending: Vec::new(),
        next_number: 0,
        seen: std::collections::HashSet::new(),
        generation: 0,
        cancellation: CancelToken::new(),
        is_draining: false,
        kept_error: None,
    };
    TopicContinuation {
        shared: Arc::new(Shared {
            ports,
            state: std::sync::Mutex::new(state),
            changed: std::sync::Condvar::new(),
        }),
    }
}

impl<T: Send + 'static> TopicContinuation<T> {
    /// Takes a message, whose material `prepare` brings; false for one that was taken before.
    pub fn receive(
        &self,
        id: &str,
        prepare: impl FnOnce(&CancelToken) -> Result<T, SharedError> + Send + 'static,
    ) -> bool {
        let (number, cancelled, was_draining) = {
            let mut state = self.shared.lock();
            if !state.seen.insert(id.to_owned()) {
                return false;
            }
            let number = state.next_number;
            state.next_number += 1;
            state.pending.push(Pending {
                number,
                id: id.to_owned(),
                prepared: None,
            });
            let was_draining = std::mem::replace(&mut state.is_draining, true);
            (number, state.cancellation.clone(), was_draining)
        };
        let preparation = Preparation {
            shared: self.shared.clone(),
            number,
            answer: None,
        };
        zc_rt::registry::spawn("topic-preparation", move || {
            // The whole guard goes into the thread: a closure that set the field alone would
            // capture the field alone and drop the guard here.
            let mut preparation = preparation;
            preparation.answer = Some(prepare(&cancelled));
        });
        if !was_draining {
            let shared = self.shared.clone();
            zc_rt::registry::spawn("topic-continuation", move || shared.drain());
        }
        true
    }

    /// Drops every message that is not submitted.
    pub fn cancel(&self) {
        let cancelled = {
            let mut state = self.shared.lock();
            state.generation += 1;
            state.pending.clear();
            std::mem::take(&mut state.cancellation)
        };
        cancelled.cancel(zc_rt::CancelReason::Superseded);
        self.shared.changed.notify_all();
    }

    /// Waits until nothing is left to do. The answer is the error of a drain that nobody has been
    /// given yet, once.
    pub fn settled(&self, cancel: &CancelToken) -> Result<(), SharedError> {
        let shared = self.shared.clone();
        let _woken_by_cancel = cancel.on_cancel(move |_| {
            // Taken once, so that no waiter stands between its look at the token and its sleep.
            drop(shared.lock());
            shared.changed.notify_all();
        });
        let mut state = self.shared.lock();
        loop {
            if let Some(error) = state.kept_error.take() {
                return Err(error);
            }
            if !state.is_draining {
                return Ok(());
            }
            cancel.check()?;
            state = self.shared.wait(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::sync::{Condvar, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use zc_rt::clock::SystemClock;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_h_probe.out");
    /// No wait of a test is longer.
    const LIMIT: Duration = Duration::from_secs(10);

    /// Ports that a row scripts; they note every call.
    #[derive(Default)]
    struct Scripted {
        script: Value,
        /// How many calls of each list of the script there were.
        played: Mutex<HashMap<&'static str, usize>>,
        log: Mutex<Vec<Value>>,
        open: Mutex<HashSet<String>>,
        changed: Condvar,
    }

    impl Scripted {
        fn note(&self, line: Value) {
            self.log.lock().expect("no port panics").push(line);
        }

        /// The next entry of a list; the last one stays.
        fn next(&self, list: &'static str, fallback: Value) -> Value {
            let mut played = self.played.lock().expect("no port panics");
            let at = played.entry(list).or_default();
            let entries = self.script[list].as_array();
            let entry = entries.and_then(|it| it.get(*at).or_else(|| it.last()));
            *at += 1;
            entry.cloned().unwrap_or(fallback)
        }

        fn play(&self, how: &str, name: &str, cancel: &CancelToken) -> Result<(), SharedError> {
            let end = Instant::now() + LIMIT;
            let mut open = self.open.lock().expect("no port panics");
            while how.starts_with("gate") && !open.contains(name) {
                cancel.check()?;
                assert!(Instant::now() < end, "the gate {name} never opened");
                let step = Duration::from_millis(2);
                open = self
                    .changed
                    .wait_timeout(open, step)
                    .expect("no port panics")
                    .0;
            }
            if how.ends_with('!') {
                return Err(SharedError::message(format!("{name} failed")));
            }
            Ok(())
        }

        fn scripted(
            &self,
            list: &'static str,
            name: &str,
            cancel: &CancelToken,
        ) -> Result<(), SharedError> {
            let how = self.next(list, json!("ok"));
            self.play(how.as_str().expect("a way"), name, cancel)
        }

        /// The lines of a step, in no order, for two threads write them; waits for as many as
        /// the row has.
        fn taken(&self, count: usize) -> Vec<String> {
            let end = Instant::now() + LIMIT;
            while self.log.lock().expect("no port panics").len() < count {
                if Instant::now() > end {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            let lines = std::mem::take(&mut *self.log.lock().expect("no port panics"));
            sorted(&lines)
        }
    }

    fn sorted(lines: &[Value]) -> Vec<String> {
        let mut lines: Vec<String> = lines.iter().map(Value::to_string).collect();
        lines.sort();
        lines
    }

    impl TopicContinuationPorts<String> for Scripted {
        fn read_running_run(&self, _cancel: &CancelToken) -> Result<Option<String>, SharedError> {
            self.note(json!(["read"]));
            match self.next("runs", Value::Null).as_str() {
                Some("!") => Err(SharedError::message("read failed")),
                run => Ok(run.map(str::to_owned)),
            }
        }

        fn stop_and_wait(&self, run_id: &str, cancel: &CancelToken) -> Result<(), SharedError> {
            self.note(json!(["stop", run_id]));
            self.scripted("stops", "stop", cancel)
        }

        fn submit(&self, messages: Vec<String>) -> Result<(), SharedError> {
            self.note(json!(["submit", messages]));
            self.scripted("submits", "submit", &CancelToken::new())
        }

        fn failed(&self, message_ids: &[String], error: &SharedError) -> Result<(), SharedError> {
            self.note(json!(["failed", message_ids, error.to_string()]));
            self.scripted("fails", "failed", &CancelToken::new())
        }
    }

    fn settled(topic: &TopicContinuation<String>) -> String {
        let (limit, _timer) = CancelToken::new().with_deadline(&SystemClock::new(), LIMIT);
        topic
            .settled(&limit)
            .map_or_else(|error| error.to_string(), |()| "ok".to_owned())
    }

    #[test]
    fn a_topic_goes_on_as_in_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "continuation" {
                continue;
            }
            count += 1;
            let ports = Arc::new(Scripted {
                script: row["script"].clone(),
                ..Scripted::default()
            });
            let topic = Arc::new(create_topic_continuation(ports.clone()));
            let mut waiting = Vec::new();
            let steps = row["steps"].as_array().expect("steps");
            let lines = row["lines"].as_array().expect("lines");
            for (at, (step, wanted)) in steps.iter().zip(lines).enumerate() {
                match step["op"].as_str().expect("an operation") {
                    "receive" => {
                        let id = step["id"].as_str().expect("an id").to_owned();
                        let how = step["how"].as_str().expect("a way").to_owned();
                        let (name, gates) = (id.clone(), ports.clone());
                        let is_new = topic.receive(&id, move |cancel| {
                            gates.play(&how, &name, cancel)?;
                            Ok(name.to_uppercase())
                        });
                        ports.note(json!(["received", is_new]));
                    }
                    "open" => {
                        let gate = step["gate"].as_str().expect("a gate").to_owned();
                        ports.open.lock().expect("no port panics").insert(gate);
                        ports.changed.notify_all();
                    }
                    "cancel" => topic.cancel(),
                    _ => {
                        let (topic, ports) = (topic.clone(), ports.clone());
                        waiting.push(thread::spawn(move || {
                            let answer = settled(&topic);
                            ports.note(json!(["settled", answer]));
                        }));
                    }
                }
                let wanted = sorted(wanted.as_array().expect("a step's lines"));
                assert_eq!(ports.taken(wanted.len()), wanted, "row {count}, step {at}");
            }
            for thread in waiting {
                thread.join().expect("no waiter panics");
            }
            assert!(ports.taken(0).is_empty(), "row {count} has no line more");
        }
        assert_eq!(count, 24);
    }

    #[test]
    fn an_error_that_nobody_waited_for_is_kept() {
        let ports = Arc::new(Scripted {
            script: json!({ "submits": ["!"], "fails": ["!"] }),
            ..Scripted::default()
        });
        let topic = create_topic_continuation(ports.clone());
        assert!(topic.receive("a", |_| Ok("A".to_owned())));
        let lines = [
            json!(["read"]),
            json!(["submit", ["A"]]),
            json!(["failed", ["a"], "submit failed"]),
        ];
        assert_eq!(ports.taken(lines.len()), sorted(&lines));
        // It is handed out once, however late.
        thread::sleep(Duration::from_millis(50));
        assert_eq!(settled(&topic), "failed failed");
        assert_eq!(settled(&topic), "ok");
    }

    #[test]
    fn a_preparation_that_panics_is_a_failure() {
        let ports = Arc::new(Scripted::default());
        let topic = create_topic_continuation(ports.clone());
        assert!(topic.receive("a", |_| panic!("a preparation of the test panics")));
        let lines = [
            json!(["read"]),
            json!(["failed", ["a"], "the preparation ended without an answer"]),
        ];
        assert_eq!(ports.taken(lines.len()), sorted(&lines));
        assert_eq!(settled(&topic), "ok");
    }
}
