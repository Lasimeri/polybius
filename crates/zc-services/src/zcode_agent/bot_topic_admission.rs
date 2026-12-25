//! Port of `packages/services/src/zcode-agent/botTopicAdmission.ts` (33 lines): the barrier of the
//! host before the sends that are under way to a topic. That an accepted input and a command's id
//! count once stays with the command line.
//!
//! The sends of one key go out one after the other, in the order in which [`BotTopicAdmission::run`]
//! was called. An invalidation makes every send that has not gone out yet fail, and waits for the
//! one that has: if it returned at once, an old command that still waits inside the agent for its
//! connection or its context could go out after the cancellation had been confirmed.
//!
//! The chain of a key is [`KeyTurns`] of bots/group_queue_card.rs. Counting a version up and taking
//! a place in the line are one step under one lock, so that no send slips in between.
//!
//! Differences:
//! - Both waits take a cancel token, which the original does not have. A cancelled wait is an
//!   answer of its own; it gives its place back and lets no later send pass the one under way. A
//!   cancelled invalidation has raised the version all the same.
//! - The order of the events of one moment (a send's answer, the end of an invalidation, the next
//!   send) is not fixed between threads.
//!
//! No Debug: [`BotTopicAdmission`], and [`BotTopicAdmissionError`], whose sender's error can hold a
//! user's text.
//!
//! Proven by the 11 `script` rows of lanes/t26/bot_topic_admission_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured).

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard};

use zc_rt::CancelToken;
use zc_rt::error::{RtError, RtResult};

use crate::bots::group_queue_card::{KeyTurn, KeyTurns};

/// Why a send has no answer.
pub enum BotTopicAdmissionError<E> {
    /// The key was invalidated before the send went out.
    CancelledDuringPreparation,
    /// The caller's token fired before the send went out.
    Stopped(RtError),
    /// The send's own error.
    Send(E),
}

impl<E: fmt::Display> fmt::Display for BotTopicAdmissionError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CancelledDuringPreparation => {
                f.write_str("Topic input was cancelled during preparation")
            }
            Self::Stopped(error) => error.fmt(f),
            Self::Send(error) => error.fmt(f),
        }
    }
}

/// The versions and the lines of all keys.
#[derive(Default)]
pub struct BotTopicAdmission {
    versions: Mutex<HashMap<String, u64>>,
    turns: KeyTurns,
}

/// A barrier on which nothing is under way.
pub fn create_bot_topic_admission() -> BotTopicAdmission {
    BotTopicAdmission::default()
}

impl BotTopicAdmission {
    fn versions(&self) -> MutexGuard<'_, HashMap<String, u64>> {
        self.versions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The version of a key, to be handed to [`BotTopicAdmission::run`] after the preparation.
    pub fn capture(&self, key: &str) -> u64 {
        self.versions().get(key).copied().unwrap_or(0)
    }

    /// Makes every send of the key that has not gone out yet fail, then waits until the one that
    /// has gone out has ended.
    pub fn invalidate(&self, key: &str, cancel: &CancelToken) -> RtResult<()> {
        self.raise_version(key).wait(cancel)
    }

    /// Sends when every earlier send of the key has ended, if the version is still the key's. The
    /// place in the line is given back also when the send panics.
    pub fn run<T, E>(
        &self,
        key: &str,
        version: u64,
        send: impl FnOnce() -> Result<T, E>,
        cancel: &CancelToken,
    ) -> Result<T, BotTopicAdmissionError<E>> {
        self.send_in_turn(&self.take_turn(key), key, version, send, cancel)
    }

    /// The first half of an invalidation: the version, and the place in the line that is reached
    /// when everything before it has ended.
    fn raise_version(&self, key: &str) -> KeyTurn {
        let mut versions = self.versions();
        *versions.entry(key.to_owned()).or_default() += 1;
        self.turns.take(key)
    }

    /// The first half of a send. Its place is taken under the lock of the versions, so that it
    /// stands wholly before or wholly behind an invalidation.
    fn take_turn(&self, key: &str) -> KeyTurn {
        let _versions = self.versions();
        self.turns.take(key)
    }

    fn send_in_turn<T, E>(
        &self,
        turn: &KeyTurn,
        key: &str,
        version: u64,
        send: impl FnOnce() -> Result<T, E>,
        cancel: &CancelToken,
    ) -> Result<T, BotTopicAdmissionError<E>> {
        turn.wait(cancel).map_err(BotTopicAdmissionError::Stopped)?;
        // An invalidation from here on waits for this send: it holds its place until it has ended.
        if version != self.capture(key) {
            return Err(BotTopicAdmissionError::CancelledDuringPreparation);
        }
        send().map_err(BotTopicAdmissionError::Send)
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::{Condvar, mpsc};
    use std::thread;
    use std::time::Duration;

    use serde_json::Value;
    use zc_rt::CancelReason;
    use zc_rt::clock::SystemClock;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/bot_topic_admission_probe.out");
    const LIMIT: Duration = Duration::from_secs(5);

    /// The events of a script, which the test waits for.
    #[derive(Default)]
    struct Events {
        seen: Mutex<Vec<String>>,
        added: Condvar,
    }

    impl Events {
        fn push(&self, event: String) {
            self.seen.lock().expect("the events").push(event);
            self.added.notify_all();
        }

        /// The events from `from` on, sorted, when there are `count` of them or the limit is over.
        fn next(&self, from: usize, count: usize) -> Vec<String> {
            let seen = self.seen.lock().expect("the events");
            let (seen, _) = self
                .added
                .wait_timeout_while(seen, LIMIT, |seen| seen.len() < from + count)
                .expect("the events");
            let mut new = seen[from..].to_vec();
            new.sort();
            new
        }
    }

    /// Plays a script; the answer is the number of the first step with other events.
    fn first_wrong_step(steps: &[Value]) -> Option<usize> {
        let admission = create_bot_topic_admission();
        let (events, cancel) = (Events::default(), CancelToken::new());
        let mut sends = HashMap::new();
        let mut before = 0;
        // The key of each send that is under way.
        let under_way = Mutex::new(Vec::new());
        thread::scope(|scope| {
            let (admission, events, cancel) = (&admission, &events, &cancel);
            let under_way = &under_way;
            let wrong = steps.iter().position(|step| {
                let word = |index: usize| step["step"][index].as_str().unwrap_or_default();
                let (name, key) = (word(1).to_owned(), word(2).to_owned());
                match word(0) {
                    "run" => {
                        let version = step["step"][3].as_u64().expect("a version");
                        let (settle, settled) = mpsc::channel();
                        sends.insert(name.clone(), settle);
                        let turn = admission.take_turn(&key);
                        scope.spawn(move || {
                            let keys = || under_way.lock().expect("the keys");
                            let send = || {
                                let is_alone = !keys().contains(&key);
                                keys().push(key.clone());
                                // No row holds the second text: two sends of one key at once.
                                let text = if is_alone {
                                    "sent"
                                } else {
                                    "sent beside another"
                                };
                                events.push(format!("{text} {name}"));
                                let settled = settled.recv_timeout(LIMIT * 2);
                                keys().retain(|other| *other != key);
                                match settled {
                                    Ok(true) => Ok(name.clone()),
                                    _ => Err("refused"),
                                }
                            };
                            let answer = admission.send_in_turn(&turn, &key, version, send, cancel);
                            // The place is given back first, as at the end of `run`.
                            drop(turn);
                            events.push(match answer {
                                Ok(name) => format!("done {name}"),
                                Err(error) => format!("failed {name}: {error}"),
                            });
                        });
                    }
                    "invalidate" => {
                        let turn = admission.raise_version(&key);
                        scope.spawn(move || {
                            if turn.wait(cancel).is_ok() {
                                events.push(format!("invalidated {name}"));
                            }
                        });
                    }
                    "capture" => events.push(format!("version {}", admission.capture(&name))),
                    what => sends[&name].send(what == "end").unwrap_or_default(),
                }
                let expected: Vec<&str> = step["events"]
                    .as_array()
                    .expect("events")
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                let new = events.next(before, expected.len());
                before += expected.len();
                new != expected
            });
            sends.clear();
            cancel.cancel(CancelReason::Shutdown);
            wrong
        })
    }

    #[test]
    fn the_scripts_give_the_events_of_the_rows() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == "script")
            .collect();
        assert_eq!(rows.len(), 11);
        let failed: Vec<(&str, usize)> = rows
            .iter()
            .filter_map(|row| {
                let steps = row["answers"].as_array().expect("steps");
                let name = row["name"].as_str().expect("a name");
                first_wrong_step(steps).map(|step| (name, step))
            })
            .collect();
        assert!(
            failed.is_empty(),
            "scripts and their first wrong step: {failed:?}"
        );
    }

    #[test]
    fn a_cancelled_wait_lets_no_later_send_pass_the_one_under_way() {
        let admission = create_bot_topic_admission();
        let (clock, never) = (SystemClock::new(), CancelToken::new());
        // The first send is under way as long as this place is held.
        let first = admission.take_turn("k");
        let mut failed = Vec::new();
        for case in ["the second send", "the third send"] {
            let (soon, _scheduled) = never.with_deadline(&clock, Duration::from_millis(30));
            let answer = admission.run("k", 0, || Ok::<_, &str>(()), &soon);
            if !matches!(answer, Err(BotTopicAdmissionError::Stopped(error)) if error.is_cancelled())
            {
                failed.push(case);
            }
        }
        let (soon, _scheduled) = never.with_deadline(&clock, Duration::from_millis(30));
        if admission.invalidate("k", &soon).is_ok() {
            failed.push("the invalidation");
        }
        assert!(failed.is_empty(), "did not wait: {failed:?}");
        drop(first);
        assert_eq!(admission.capture("k"), 1);
        let (limit, _scheduled) = never.with_deadline(&clock, LIMIT);
        let answer = admission.run("k", 1, || Ok::<_, &str>("sent"), &limit);
        assert!(matches!(answer, Ok("sent")));
    }

    #[test]
    fn a_send_that_panics_gives_its_place_back() {
        let admission = create_bot_topic_admission();
        // A place that is not given back would hold the next send until this limit.
        let cancel = CancelToken::new();
        let panicking = || -> Result<(), &str> { panic!("the planned panic of a send") };
        let run = AssertUnwindSafe(|| admission.run("k", 0, panicking, &cancel));
        assert!(catch_unwind(run).is_err());
        assert!(admission.take_turn("k").wait_is_over());
    }

    impl KeyTurn {
        /// Whether nothing stands before this place, asked without a wait.
        fn wait_is_over(&self) -> bool {
            let (over, answer) = mpsc::channel();
            thread::scope(|scope| {
                let cancel = CancelToken::new();
                let token = cancel.clone();
                scope.spawn(move || over.send(self.wait(&token).is_ok()));
                let first = answer.recv_timeout(LIMIT).unwrap_or(false);
                cancel.cancel(CancelReason::Shutdown);
                first
            })
        }
    }
}
