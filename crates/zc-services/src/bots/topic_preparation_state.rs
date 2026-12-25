//! Port of `packages/services/src/bots/topicPreparationState.ts` (76 lines): the messages of a topic
//! that have not been submitted yet, and how far their material is.
//!
//! NO DEBUG: [`TopicPreparationState`] holds messages of users. No `BotInboundMessage` is formatted
//! here, for its actor can hold a token, and [`TopicMessageIdentityError`] names no message.
//!
//! The original's status type is the shared `BotTopicPreparationStatus`, and a snapshot is a list of
//! the shared `BotTopicPreparation`, which has the same six fields. The functions of the object
//! that the original's factory answers are methods, and its maps stand behind one mutex.
//!
//! Proven by the 9 `preparation` rows of lanes/t26/group_h_probe.out, which hold the 2 cases of the
//! original's botTopicPreparationState.test.ts (node 26.15.0; 24.14.0, which the original pins, is
//! not measured).

use std::error::Error;
use std::fmt;

pub use zc_shared::bots::BotTopicPreparationStatus as TopicPreparationStatus;
use zc_shared::bots::{BotInboundMessage, BotTopicPreparation};

/// A message of a topic came without its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopicMessageIdentityError;

impl fmt::Display for TopicMessageIdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Topic message identity is missing")
    }
}

impl Error for TopicMessageIdentityError {}

/// The material that is not submitted. What it shows outside holds no file's content; whether a
/// message is tried again is decided by the chain that authorises incoming messages.
#[derive(Default)]
pub struct TopicPreparationState {
    topics: std::sync::Mutex<Topics>,
}

#[derive(Default)]
struct Topics {
    waiting_stop: std::collections::HashSet<String>,
    /// The messages of each topic by their ids, in the order of their arrival.
    entries: std::collections::HashMap<String, Vec<(String, Entry)>>,
}

struct Entry {
    message: BotInboundMessage,
    status: TopicPreparationStatus,
    error: Option<String>,
}

/// A state without a message.
pub fn create_topic_preparation_state() -> TopicPreparationState {
    TopicPreparationState::default()
}

/// The status of a message whose topic waits for its run to stop, or does not.
fn unfinished(is_waiting: bool) -> TopicPreparationStatus {
    if is_waiting {
        TopicPreparationStatus::WaitingStop
    } else {
        TopicPreparationStatus::Preparing
    }
}

impl TopicPreparationState {
    fn topics(&self) -> std::sync::MutexGuard<'_, Topics> {
        self.topics
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Adds a message to a topic; one that is there already is replaced in its place.
    pub fn add(
        &self,
        key: &str,
        message: BotInboundMessage,
    ) -> Result<(), TopicMessageIdentityError> {
        let id = message.actor.provider_message_id.clone();
        let id = id
            .filter(|it| !it.is_empty())
            .ok_or(TopicMessageIdentityError)?;
        let mut topics = self.topics();
        let entry = Entry {
            message,
            status: unfinished(topics.waiting_stop.contains(key)),
            error: None,
        };
        let entries = topics.entries.entry(key.to_owned()).or_default();
        match entries.iter_mut().find(|(standing, _)| *standing == id) {
            Some((_, standing)) => *standing = entry,
            None => entries.push((id, entry)),
        }
        Ok(())
    }

    /// Whether a topic waits for its run to stop. The confirmation of the stop can come before the
    /// material is authorised, so a message that is added later takes over the state of its topic.
    pub fn set_waiting_stop(&self, key: &str, waiting: bool) {
        let mut topics = self.topics();
        if waiting {
            topics.waiting_stop.insert(key.to_owned());
        } else {
            topics.waiting_stop.remove(key);
        }
        for (_, entry) in topics.entries.get_mut(key).into_iter().flatten() {
            if entry.status != TopicPreparationStatus::Failed {
                entry.status = unfinished(waiting);
            }
        }
    }

    /// Sets the status and the error of messages that are there.
    pub fn update(
        &self,
        key: &str,
        ids: &[&str],
        status: TopicPreparationStatus,
        error: Option<&str>,
    ) {
        for (id, entry) in self.topics().entries.get_mut(key).into_iter().flatten() {
            if ids.contains(&id.as_str()) {
                entry.status = status;
                entry.error = error.map(str::to_owned);
            }
        }
    }

    /// The messages of a topic as a user sees them, in the order of their arrival.
    pub fn snapshot(&self, key: &str) -> Vec<BotTopicPreparation> {
        let topics = self.topics();
        let entries = topics.entries.get(key).into_iter().flatten();
        entries
            .map(
                |(
                    id,
                    Entry {
                        message,
                        status,
                        error,
                    },
                )| BotTopicPreparation {
                    content_parts: message.content_parts.clone(),
                    message_id: id.clone(),
                    sender_name: message
                        .actor
                        .display_name
                        .clone()
                        .unwrap_or_else(|| message.actor.provider_user_id.clone()),
                    text: message.text.clone(),
                    status: *status,
                    error: error.clone().filter(|it| !it.is_empty()),
                },
            )
            .collect()
    }

    /// A message that failed, to try it again.
    pub fn retry(&self, key: &str, id: &str) -> Option<BotInboundMessage> {
        let topics = self.topics();
        let (_, entry) = topics.entries.get(key)?.iter().find(|(it, _)| it == id)?;
        (entry.status == TopicPreparationStatus::Failed).then(|| entry.message.clone())
    }

    /// Forgets messages of a topic.
    pub fn remove(&self, key: &str, ids: &[&str]) {
        let mut topics = self.topics();
        if let Some(entries) = topics.entries.get_mut(key) {
            entries.retain(|(id, _)| !ids.contains(&id.as_str()));
            if entries.is_empty() {
                topics.entries.remove(key);
            }
        }
    }

    /// Forgets a topic, or everything when none is named.
    pub fn clear(&self, key: Option<&str>) {
        let mut topics = self.topics();
        match key.filter(|it| !it.is_empty()) {
            Some(key) => {
                topics.entries.remove(key);
                topics.waiting_stop.remove(key);
            }
            None => *topics = Topics::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_h_probe.out");

    #[test]
    fn a_topic_is_prepared_as_in_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "preparation" {
                continue;
            }
            count += 1;
            let state = create_topic_preparation_state();
            let steps = row["steps"].as_array().expect("steps");
            let answers = row["answers"].as_array().expect("answers");
            for (at, (step, wanted)) in steps.iter().zip(answers).enumerate() {
                let key = step["key"].as_str();
                let topic = key.unwrap_or_default();
                let ids: Vec<&str> = step["ids"]
                    .as_array()
                    .map(|ids| ids.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let mut answer = Value::Null;
                match step["op"].as_str().expect("an operation") {
                    "add" => {
                        // The shared type asks for the bot, which this file never reads.
                        let mut message = step["message"].clone();
                        message["botId"] = json!("bot");
                        let message = serde_json::from_value(message);
                        if let Err(error) = state.add(topic, message.expect("a message")) {
                            answer = json!({ "error": error.to_string() });
                        }
                    }
                    "wait" => state.set_waiting_stop(topic, step["waiting"] == true),
                    "update" => {
                        let status = serde_json::from_value(step["status"].clone());
                        state.update(
                            topic,
                            &ids,
                            status.expect("a status"),
                            step["error"].as_str(),
                        );
                    }
                    "retry" => {
                        let message = state.retry(topic, step["id"].as_str().expect("an id"));
                        answer = json!(message.map(|it| it.text));
                    }
                    "remove" => state.remove(topic, &ids),
                    _ => state.clear(key),
                }
                let told = json!({
                    "answer": answer,
                    "a": state.snapshot("a"),
                    "b": state.snapshot("b"),
                });
                assert!(told == *wanted, "preparation row {count}, step {at}");
            }
        }
        assert_eq!(count, 9);
    }
}
