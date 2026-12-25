//! Port of `packages/services/src/bots/providers/groupInputReaction.ts` (45 lines): the reaction on a
//! message shows how far the input in it has come.
//!
//! No type of its own holds a user's text; [`GroupInputReactionUpdater`] has no Debug, for its keys
//! name messages of a chat.
//!
//! The function that the original's factory answers is [`GroupInputReactionUpdater::update`]. The
//! states of one message are applied one after the other, in the order of the calls, by the turns
//! of group_queue_card.rs ([`KeyTurns`]); whether a state is accepted at all is decided at the call.
//!
//! Difference: a call takes a cancel token, where the original has no signal of its caller. Its
//! firing is `SharedError::Cancelled`, no failure; the state stays the one that is wished for, and
//! a later call with it applies it.
//!
//! Kept from the original: a message that was seen once is remembered for good.
//!
//! Proven by the 33 `reaction` rows of lanes/t26/group_g_probe.out, which hold the 3 cases of the
//! original's groupInputReaction.test.ts (node 26.15.0; 24.14.0, which the original pins, is not
//! measured), and for the order of threads by a test of its own.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use zc_rt::CancelToken;
use zc_shared::errors::SharedError;

use crate::bots::group_queue_card::KeyTurns;

/// How far an input has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupInputReaction {
    /// It waits.
    Waiting,
    /// It is worked on.
    Working,
    /// It is done.
    Done,
    /// It failed.
    Failed,
    /// It was cancelled.
    Cancelled,
}

impl GroupInputReaction {
    fn rank(self) -> u8 {
        match self {
            GroupInputReaction::Waiting => 0,
            GroupInputReaction::Working => 1,
            GroupInputReaction::Done
            | GroupInputReaction::Failed
            | GroupInputReaction::Cancelled => 2,
        }
    }
}

struct Entry {
    desired: GroupInputReaction,
    applied: Option<GroupInputReaction>,
}

type Apply =
    Box<dyn Fn(&str, GroupInputReaction, &CancelToken) -> Result<(), SharedError> + Send + Sync>;

/// Keeps the reactions on messages at the state of the inputs.
pub struct GroupInputReactionUpdater {
    apply: Apply,
    entries: Mutex<HashMap<String, Entry>>,
    turns: KeyTurns,
}

/// The reactions over the function that sets one on a message.
pub fn create_group_input_reaction_updater(
    apply: impl Fn(&str, GroupInputReaction, &CancelToken) -> Result<(), SharedError>
    + Send
    + Sync
    + 'static,
) -> GroupInputReactionUpdater {
    GroupInputReactionUpdater {
        apply: Box::new(apply),
        entries: Mutex::default(),
        turns: KeyTurns::default(),
    }
}

impl GroupInputReactionUpdater {
    fn entries(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Shows a state on a message. A step back and a second final state are ignored: the
    /// confirmation of an input can come later than its beginning and its end.
    pub fn update(
        &self,
        key: &str,
        state: GroupInputReaction,
        cancel: &CancelToken,
    ) -> Result<(), SharedError> {
        // The turn is taken under the lock of the decision, so that both have one order.
        let turn = {
            let mut entries = self.entries();
            let entry = entries.entry(key.to_owned()).or_insert(Entry {
                desired: state,
                applied: None,
            });
            let is_over = entry.desired.rank() == 2 && state != entry.desired;
            if is_over || state.rank() < entry.desired.rank() {
                return Ok(());
            }
            entry.desired = state;
            self.turns.take(key)
        };
        turn.wait(cancel)?;
        let applied = self.entries().get(key).and_then(|entry| entry.applied);
        if applied == Some(state) {
            return Ok(());
        }
        (self.apply)(key, state, cancel)?;
        if let Some(entry) = self.entries().get_mut(key) {
            entry.applied = Some(state);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc::channel;
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/group_g_probe.out");
    /// No wait of a test is longer.
    const LIMIT: Duration = Duration::from_secs(10);

    fn note(calls: &Mutex<Vec<Value>>, call: Value) -> usize {
        let mut calls = calls.lock().expect("no call panics");
        calls.push(call);
        calls.len() - 1
    }

    /// The rows whose steps the original started together are run one after the other here: the
    /// states of one message have one order. The order of threads has a test of its own.
    #[test]
    fn a_reaction_follows_its_input_as_in_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "reaction" {
                continue;
            }
            count += 1;
            let calls = Arc::new(Mutex::new(Vec::new()));
            let (noted, fail) = (calls.clone(), row["fail"].clone());
            let updater = create_group_input_reaction_updater(move |key, state, _| {
                let number = note(&noted, json!([key, state]));
                if fail.as_array().expect("numbers").contains(&json!(number)) {
                    return Err(SharedError::message("apply failed"));
                }
                Ok(())
            });
            let mut answers = Vec::new();
            for step in row["steps"].as_array().expect("steps") {
                let state = serde_json::from_value(step[1].clone()).expect("a state");
                let key = step[0].as_str().expect("a key");
                let answer = updater.update(key, state, &CancelToken::new());
                answers.push(answer.map_or_else(|it| it.to_string(), |()| "ok".to_owned()));
            }
            assert_eq!(json!(answers), row["answers"], "answers of row {count}");
            assert_eq!(
                json!(*calls.lock().expect("no call panics")),
                row["calls"],
                "calls of row {count}"
            );
        }
        assert_eq!(count, 33);
    }

    /// THE ORDER IT PROVES: working begins and ends before done begins, though done is asked for
    /// while working is still being shown; a late state and another message wait for neither.
    #[test]
    fn threads_change_one_message_in_the_order_of_their_calls() {
        let (entered, has_entered) = channel();
        let (open, is_open) = channel::<()>();
        let gate = Mutex::new(Some((entered, is_open)));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let noted = calls.clone();
        let updater = create_group_input_reaction_updater(move |key, state, _| {
            note(&noted, json!(["begin", key, state]));
            let gate = gate.lock().expect("no call panics").take();
            if let Some((entered, is_open)) = gate {
                entered.send(()).expect("the test listens");
                is_open
                    .recv_timeout(LIMIT)
                    .expect("the test opens the gate");
            }
            note(&noted, json!(["end", key, state]));
            Ok(())
        });
        let (updater, never) = (&updater, &CancelToken::new());
        thread::scope(move |scope| {
            let first = scope.spawn(|| updater.update("a", GroupInputReaction::Working, never));
            has_entered.recv_timeout(LIMIT).expect("the first is shown");
            let second = scope.spawn(|| updater.update("a", GroupInputReaction::Done, never));
            let end = Instant::now() + LIMIT;
            while updater.entries()["a"].desired != GroupInputReaction::Done {
                assert!(Instant::now() < end, "done was never asked for");
                thread::yield_now();
            }
            for (key, state) in [
                ("a", GroupInputReaction::Waiting),
                ("a", GroupInputReaction::Failed),
                ("b", GroupInputReaction::Waiting),
            ] {
                updater
                    .update(key, state, never)
                    .expect("nothing to wait for");
            }
            open.send(()).expect("the first waits at the gate");
            for call in [first, second] {
                call.join()
                    .expect("no call panics")
                    .expect("a reaction is shown");
            }
        });
        assert_eq!(
            json!(*calls.lock().expect("no call panics")),
            json!([
                ["begin", "a", "working"],
                ["begin", "b", "waiting"],
                ["end", "b", "waiting"],
                ["end", "a", "working"],
                ["begin", "a", "done"],
                ["end", "a", "done"],
            ])
        );
    }
}
