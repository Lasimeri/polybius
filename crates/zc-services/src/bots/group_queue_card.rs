//! Port of `packages/services/src/bots/groupQueueCard.ts` (50 lines): the card that shows a group
//! how far a queued input has come.
//!
//! No type of its own holds a user's text; [`GroupQueueCardSync`] has no Debug, for its keys name
//! inputs of a chat.
//!
//! The three functions the original is handed are the trait [`GroupQueueCardDeps`], the object that
//! its factory answers is [`GroupQueueCardSync`].
//!
//! THE ORDER. The original appends every call to the promise of its key. Here a call takes its turn
//! in the line of its key at once ([`KeyTurns::take`]) and then blocks until the calls before it
//! have ended, well or not. Calls for different keys do not wait for each other. The line of a key
//! goes when it is empty, as the original's entry does. providers/group_input_reaction.rs has the
//! same chain in the original and calls [`KeyTurns`].
//!
//! Difference: a call takes a cancel token, where the original has no signal of its caller. Its
//! firing is `SharedError::Cancelled`, no failure; a call that is cancelled in the line leaves it
//! and has changed nothing.
//!
//! Proven by the 68 `queue-card` rows of lanes/t26/group_g_probe.out, which hold the 7 cases of the
//! original's groupQueueCard.test.ts (node 26.15.0; 24.14.0, which the original pins, is not
//! measured), and for the order of threads by tests of its own.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use zc_rt::CancelToken;
use zc_rt::error::RtResult;
use zc_shared::bots::{BotGroupInputProgress, BotGroupInputStatus};
use zc_shared::errors::SharedError;

/// The calls that wait for each key, by their numbers, the one whose turn it is first.
#[derive(Default)]
struct Lines {
    next_number: u64,
    waiting: HashMap<String, VecDeque<u64>>,
}

#[derive(Default)]
struct SharedLines {
    lines: Mutex<Lines>,
    moved: Condvar,
}

impl SharedLines {
    fn lock(&self) -> MutexGuard<'_, Lines> {
        self.lines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// One line of calls for each key.
#[derive(Default)]
pub(crate) struct KeyTurns(Arc<SharedLines>);

impl KeyTurns {
    /// The next turn of a key. It is given back when the answer is dropped.
    pub(crate) fn take(&self, key: &str) -> KeyTurn {
        let mut lines = self.0.lock();
        let number = lines.next_number;
        lines.next_number += 1;
        lines
            .waiting
            .entry(key.to_owned())
            .or_default()
            .push_back(number);
        KeyTurn {
            shared: self.0.clone(),
            key: key.to_owned(),
            number,
        }
    }

    /// How many calls stand in the line of a key, the running one among them.
    #[cfg(test)]
    pub(crate) fn standing(&self, key: &str) -> usize {
        self.0.lock().waiting.get(key).map_or(0, VecDeque::len)
    }
}

/// A place in the line of a key.
pub(crate) struct KeyTurn {
    shared: Arc<SharedLines>,
    key: String,
    number: u64,
}

impl KeyTurn {
    /// Blocks until every call before this one has ended.
    pub(crate) fn wait(&self, cancel: &CancelToken) -> RtResult<()> {
        let shared = self.shared.clone();
        let _woken_by_cancel = cancel.on_cancel(move |_| {
            // Taken once, so that no waiter stands between its look at the token and its sleep.
            drop(shared.lock());
            shared.moved.notify_all();
        });
        let mut lines = self.shared.lock();
        loop {
            cancel.check()?;
            let first = lines.waiting.get(&self.key).and_then(VecDeque::front);
            if first == Some(&self.number) {
                return Ok(());
            }
            lines = self
                .shared
                .moved
                .wait(lines)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

impl Drop for KeyTurn {
    fn drop(&mut self) {
        let mut lines = self.shared.lock();
        if let Some(line) = lines.waiting.get_mut(&self.key) {
            line.retain(|number| *number != self.number);
            if line.is_empty() {
                lines.waiting.remove(&self.key);
            }
        }
        drop(lines);
        self.shared.moved.notify_all();
    }
}

/// What the card needs of its surroundings.
pub trait GroupQueueCardDeps: Send + Sync {
    /// The progress of an input, if it is known.
    fn read(
        &self,
        key: &str,
        cancel: &CancelToken,
    ) -> Result<Option<BotGroupInputProgress>, SharedError>;

    /// Changes the progress of an input that is known and answers the new one.
    fn mutate(
        &self,
        key: &str,
        update: &dyn Fn(&BotGroupInputProgress) -> BotGroupInputProgress,
        cancel: &CancelToken,
    ) -> Result<Option<BotGroupInputProgress>, SharedError>;

    /// Shows a status on the card that is this message.
    fn render(
        &self,
        key: &str,
        message_id: &str,
        status: BotGroupInputStatus,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;
}

fn rank(state: BotGroupInputStatus) -> u8 {
    match state {
        BotGroupInputStatus::Waiting => 0,
        BotGroupInputStatus::Working => 1,
        _ => 2,
    }
}

/// Keeps the cards of a group's inputs at the state of the inputs.
pub struct GroupQueueCardSync {
    deps: Arc<dyn GroupQueueCardDeps>,
    turns: KeyTurns,
}

/// The cards over their surroundings.
pub fn create_group_queue_card_sync(deps: Arc<dyn GroupQueueCardDeps>) -> GroupQueueCardSync {
    GroupQueueCardSync {
        deps,
        turns: KeyTurns::default(),
    }
}

impl GroupQueueCardSync {
    fn change(
        &self,
        key: &str,
        mutate: &dyn Fn(&BotGroupInputProgress) -> BotGroupInputProgress,
        cancel: &CancelToken,
    ) -> Result<(), SharedError> {
        let turn = self.turns.take(key);
        turn.wait(cancel)?;
        self.deps.mutate(key, mutate, cancel)?;
        let Some(current) = self.deps.read(key, cancel)? else {
            return Ok(());
        };
        let message_id = current.card_message_id.unwrap_or_default();
        let status = current.status;
        if message_id.is_empty() || current.card_status == Some(status) {
            return Ok(());
        }
        self.deps.render(key, &message_id, status, cancel)?;
        let shown = |latest: &BotGroupInputProgress| BotGroupInputProgress {
            card_status: Some(status),
            ..latest.clone()
        };
        self.deps.mutate(key, &shown, cancel)?;
        Ok(())
    }

    /// An input has reached a status. The card, too, only goes forward: an admission that comes
    /// late does not cover a final state.
    pub fn update(
        &self,
        key: &str,
        status: BotGroupInputStatus,
        cancel: &CancelToken,
    ) -> Result<(), SharedError> {
        self.change(
            key,
            &|current| BotGroupInputProgress {
                status: if rank(status) > rank(current.status) {
                    status
                } else {
                    current.status
                },
                ..current.clone()
            },
            cancel,
        )
    }

    /// An input's card has been sent as this message, and it shows that the input waits.
    pub fn attach(
        &self,
        key: &str,
        card_message_id: &str,
        cancel: &CancelToken,
    ) -> Result<(), SharedError> {
        self.change(
            key,
            &|current| BotGroupInputProgress {
                card_message_id: Some(card_message_id.to_owned()),
                card_status: Some(BotGroupInputStatus::Waiting),
                ..current.clone()
            },
            cancel,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use zc_rt::CancelReason;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_g_probe.out");
    /// No wait of a test is longer.
    const LIMIT: Duration = Duration::from_secs(10);

    type Store = BTreeMap<String, BotGroupInputProgress>;

    /// Surroundings that note every call and refuse the calls that `fail` numbers.
    #[derive(Default)]
    struct Noted {
        store: Mutex<Store>,
        calls: Mutex<Vec<Value>>,
        fail: Value,
        /// Told when the first card is shown, which then waits for the second.
        gate: Mutex<Option<(Sender<()>, Receiver<()>)>>,
    }

    impl Noted {
        fn enter(&self, name: &str, call: Value) -> Result<(), SharedError> {
            let mut calls = self.calls.lock().expect("no call panics");
            let number = calls.iter().filter(|it| it[0] == name).count();
            calls.push(call);
            let fails = self.fail[name]
                .as_array()
                .is_some_and(|numbers| numbers.contains(&json!(number)));
            if fails {
                return Err(SharedError::message(format!("{name} failed")));
            }
            Ok(())
        }

        fn shown(&self) -> Vec<Value> {
            let calls = self.calls.lock().expect("no call panics");
            calls
                .iter()
                .filter(|it| it[0] == "render")
                .cloned()
                .collect()
        }
    }

    impl GroupQueueCardDeps for Noted {
        fn read(
            &self,
            key: &str,
            _cancel: &CancelToken,
        ) -> Result<Option<BotGroupInputProgress>, SharedError> {
            self.enter("read", json!(["read", key]))?;
            Ok(self.store.lock().expect("no call panics").get(key).cloned())
        }

        fn mutate(
            &self,
            key: &str,
            update: &dyn Fn(&BotGroupInputProgress) -> BotGroupInputProgress,
            _cancel: &CancelToken,
        ) -> Result<Option<BotGroupInputProgress>, SharedError> {
            self.enter("mutate", json!(["mutate", key]))?;
            let mut store = self.store.lock().expect("no call panics");
            Ok(store.get_mut(key).map(|progress| {
                *progress = update(progress);
                progress.clone()
            }))
        }

        fn render(
            &self,
            key: &str,
            message_id: &str,
            status: BotGroupInputStatus,
            _cancel: &CancelToken,
        ) -> Result<(), SharedError> {
            self.enter("render", json!(["render", key, message_id, status]))?;
            let gate = self.gate.lock().expect("no call panics").take();
            if let Some((entered, open)) = gate {
                entered.send(()).expect("the test listens");
                open.recv_timeout(LIMIT).expect("the test opens the gate");
            }
            Ok(())
        }
    }

    /// The rows whose steps the original started together are run one after the other here: a line
    /// of one key has one order. The order of threads has tests of its own.
    #[test]
    fn a_card_follows_its_input_as_in_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "queue-card" {
                continue;
            }
            count += 1;
            let deps = Arc::new(Noted {
                store: Mutex::new(serde_json::from_value(row["saved"].clone()).expect("a store")),
                fail: row["fail"].clone(),
                ..Noted::default()
            });
            let sync = create_group_queue_card_sync(deps.clone());
            let never = CancelToken::new();
            let mut answers = Vec::new();
            for step in row["steps"].as_array().expect("steps") {
                let key = step[1].as_str().expect("a key");
                let answer = if step[0] == "attach" {
                    sync.attach(key, step[2].as_str().expect("a message"), &never)
                } else {
                    let status = serde_json::from_value(step[2].clone()).expect("a status");
                    sync.update(key, status, &never)
                };
                answers.push(json!(
                    answer.map_or_else(|it| it.to_string(), |()| "ok".into())
                ));
            }
            assert_eq!(json!(answers), row["answers"], "answers of row {count}");
            assert_eq!(
                json!(*deps.calls.lock().expect("no call panics")),
                row["calls"],
                "calls of row {count}"
            );
            assert_eq!(
                json!(*deps.store.lock().expect("no call panics")),
                row["store"],
                "store of row {count}"
            );
            assert!(
                sync.turns.0.lock().waiting.is_empty(),
                "lines of row {count}"
            );
        }
        assert_eq!(count, 68);
    }

    /// Two inputs with a card; the first card that is shown waits at the gate.
    fn at_the_gate() -> (Arc<Noted>, GroupQueueCardSync, Receiver<()>, Sender<()>) {
        let (entered, has_entered) = channel();
        let (open, is_open) = channel();
        let store = json!({
            "a": { "status": "waiting", "cardMessageId": "one", "cardStatus": "waiting" },
            "b": { "status": "waiting", "cardMessageId": "two", "cardStatus": "waiting" },
        });
        let deps = Arc::new(Noted {
            store: Mutex::new(serde_json::from_value(store).expect("a store")),
            gate: Mutex::new(Some((entered, is_open))),
            ..Noted::default()
        });
        let sync = create_group_queue_card_sync(deps.clone());
        (deps, sync, has_entered, open)
    }

    /// Waits until so many calls stand in the line of `a`.
    fn wait_for_line(sync: &GroupQueueCardSync, length: usize) {
        let end = Instant::now() + LIMIT;
        while sync
            .turns
            .0
            .lock()
            .waiting
            .get("a")
            .map_or(0, VecDeque::len)
            != length
        {
            assert!(Instant::now() < end, "the line never held {length} calls");
            thread::yield_now();
        }
    }

    /// THE ORDER IT PROVES: working (held at the gate), then done, then failed, the order of the
    /// calls. `failed` comes after a final state and shows nothing; before `done` it would show.
    #[test]
    fn threads_change_one_card_in_the_order_of_their_calls() {
        let (deps, sync, has_entered, open) = at_the_gate();
        let (sync, never) = (&sync, &CancelToken::new());
        thread::scope(move |scope| {
            let first = scope.spawn(|| sync.update("a", BotGroupInputStatus::Working, never));
            has_entered.recv_timeout(LIMIT).expect("the first is shown");
            let second = scope.spawn(|| sync.update("a", BotGroupInputStatus::Done, never));
            wait_for_line(sync, 2);
            let third = scope.spawn(|| sync.update("a", BotGroupInputStatus::Failed, never));
            wait_for_line(sync, 3);
            // Another input does not wait for this line.
            sync.update("b", BotGroupInputStatus::Done, never)
                .expect("the other card");
            open.send(()).expect("the first waits at the gate");
            for call in [first, second, third] {
                call.join()
                    .expect("no call panics")
                    .expect("a card is shown");
            }
        });
        assert_eq!(
            json!(deps.shown()),
            json!([
                ["render", "a", "one", "working"],
                ["render", "b", "two", "done"],
                ["render", "a", "one", "done"]
            ])
        );
    }

    /// THE ORDER IT PROVES: a call that is cancelled in the line leaves at once, while the one
    /// before it still runs, and the one behind it has its turn.
    #[test]
    fn a_cancelled_call_leaves_the_line() {
        let (deps, sync, has_entered, open) = at_the_gate();
        let (sync, never, gone) = (&sync, &CancelToken::new(), &CancelToken::new());
        thread::scope(move |scope| {
            let first = scope.spawn(|| sync.update("a", BotGroupInputStatus::Working, never));
            has_entered.recv_timeout(LIMIT).expect("the first is shown");
            let second = scope.spawn(|| sync.update("a", BotGroupInputStatus::Failed, gone));
            wait_for_line(sync, 2);
            let third = scope.spawn(|| sync.update("a", BotGroupInputStatus::Done, never));
            wait_for_line(sync, 3);
            gone.cancel(CancelReason::User);
            let answer = second.join().expect("no call panics");
            assert!(matches!(
                answer,
                Err(SharedError::Cancelled(CancelReason::User))
            ));
            open.send(()).expect("the first waits at the gate");
            for call in [first, third] {
                call.join()
                    .expect("no call panics")
                    .expect("a card is shown");
            }
        });
        assert_eq!(
            json!(deps.shown()),
            json!([
                ["render", "a", "one", "working"],
                ["render", "a", "one", "done"]
            ])
        );
    }
}
