//! Port of `packages/services/src/bots/topicHistory.ts` (93 lines): what was said in a topic before the
//! message that calls the bot.
//!
//! NO DEBUG: [`TopicHistoryPage`] holds messages of users. No error text of this file names a message;
//! the Debug of [`TopicHistoryPermissionError`] is written by hand and counts its text, which comes
//! from a bot's provider.
//!
//! The reader is the trait [`TopicHistoryReader`]. Its `hydrate`, which a reader of the original can
//! lack, answers the message itself by default. The original's errors of any kind are
//! [`TopicHistoryError`], so that a caller can tell a refused permission from the rest.
//!
//! The order of the answer is the order of the list, whichever hydration ends first, and the error
//! that comes first in time is the answer, as with the original's `Promise.all`.
//!
//! RECORDED DEVIATION: at most [`HYDRATIONS_AT_ONCE`] messages are hydrated at the same time; the
//! original starts all, up to 201, which here would be a thread each. With more messages than that
//! another error can win than in the original, for one that waits for its start fails later; two
//! that fail at the same moment have no order here. After a failure or a cancellation no further
//! hydration is started.
//!
//! Difference: a read takes a cancel token, where the original has no signal of its caller. Its firing
//! is `SharedError::Cancelled` in [`TopicHistoryError::Other`], no failure.
//!
//! Proven by the 33 `history` rows of lanes/t26/group_h_probe.out, which hold the 8 cases of the
//! original's botTopicHistory.test.ts (node 26.15.0; 24.14.0, which the original pins, is not
//! measured), and for the bound and the cancellation by tests of its own.

use std::error::Error;
use std::fmt;

use zc_rt::CancelToken;
use zc_shared::bots::{BotTopicHistoryBatch, BotTopicHistoryRequest, BotTopicMessage};
use zc_shared::errors::SharedError;

/// A thread for each of up to 201 messages is no price for a read; eight keep a provider's answers
/// flowing.
pub const HYDRATIONS_AT_ONCE: usize = 8;

/// The provider refuses the history. It is told apart from a passing error of the network, so that
/// a user is not sent to grant a right for nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct TopicHistoryPermissionError(pub String);

impl fmt::Display for TopicHistoryPermissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for TopicHistoryPermissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TopicHistoryPermissionError({} bytes)", self.0.len())
    }
}

impl Error for TopicHistoryPermissionError {}

/// Why a history cannot be read.
#[derive(Debug, Clone)]
pub enum TopicHistoryError {
    /// The provider refuses it.
    Permission(TopicHistoryPermissionError),
    /// Anything else, a cancellation too.
    Other(SharedError),
}

impl fmt::Display for TopicHistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TopicHistoryError::Permission(error) => error.fmt(f),
            TopicHistoryError::Other(error) => error.fmt(f),
        }
    }
}

impl Error for TopicHistoryError {}

impl From<SharedError> for TopicHistoryError {
    fn from(error: SharedError) -> Self {
        TopicHistoryError::Other(error)
    }
}

/// A page of a topic, the youngest message first.
pub struct TopicHistoryPage {
    /// The messages.
    pub messages: Vec<BotTopicMessage>,
    /// The name of the next page.
    pub next: Option<String>,
}

/// What reads a topic at a bot's provider.
pub trait TopicHistoryReader: Send + Sync {
    /// A page of the topic, the first when none is named. The providers page by the time of
    /// creation, the youngest first, and cannot filter by time.
    fn list(
        &self,
        page: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<TopicHistoryPage, TopicHistoryError>;

    /// One message.
    fn get(
        &self,
        message_id: &str,
        cancel: &CancelToken,
    ) -> Result<BotTopicMessage, TopicHistoryError>;

    /// A message with its whole content.
    fn hydrate(
        &self,
        message: BotTopicMessage,
        _cancel: &CancelToken,
    ) -> Result<BotTopicMessage, TopicHistoryError> {
        Ok(message)
    }
}

/// Reads the background of a message. It only prepares it: the checkpoint moves on when the input is
/// confirmed as accepted.
pub fn read_topic_history(
    request: &BotTopicHistoryRequest,
    reader: &dyn TopicHistoryReader,
    cancel: &CancelToken,
) -> Result<BotTopicHistoryBatch, TopicHistoryError> {
    let checkpoint = request.checkpoint.as_deref().filter(|it| !it.is_empty());
    // A first call in the root message asks the provider too: that there is nothing older is no
    // reason to skip the check of the permission.
    if request.message_id == request.root_message_id && checkpoint.is_none() {
        reader.list(None, cancel)?;
        return Ok(BotTopicHistoryBatch {
            messages: Vec::new(),
            checkpoint: request.message_id.clone(),
            has_gap: false,
        });
    }
    let validate = |message: &BotTopicMessage| {
        if message.chat_id == request.chat_id && message.thread_id == request.thread_id {
            Ok(())
        } else {
            Err(SharedError::message("Topic history scope mismatch"))
        }
    };
    let mut seen = std::collections::HashSet::new();
    let mut messages = Vec::new();
    let mut boundary_found = false;
    let mut checkpoint_found = checkpoint.is_none();
    let mut has_gap = false;
    let mut page: Option<String> = None;
    let mut examined = 0;
    let mut finished = false;
    // The bound on the pages also bounds the search through what was said after the call, so that a
    // busy topic never keeps the read from its boundary.
    for _ in 0..8 {
        if finished {
            break;
        }
        cancel.check().map_err(SharedError::from)?;
        let batch = reader.list(page.as_deref(), cancel)?;
        for message in batch.messages {
            validate(&message)?;
            if !seen.insert(message.id.clone()) {
                continue;
            }
            if !boundary_found {
                boundary_found = message.id == request.message_id;
                continue;
            }
            if request.checkpoint.as_ref() == Some(&message.id) {
                checkpoint_found = true;
                finished = true;
                break;
            }
            if examined >= 200 {
                has_gap = true;
                finished = true;
                break;
            }
            examined += 1;
            if message.deleted == Some(true) {
                has_gap = true;
            } else if message.id != request.root_message_id {
                messages.push(message);
            }
        }
        page = batch.next.filter(|it| !it.is_empty());
        finished |= page.is_none();
    }
    if !boundary_found {
        let error = SharedError::message("Topic history invocation boundary unavailable");
        return Err(error.into());
    }
    has_gap |= !finished || !checkpoint_found;
    messages.reverse();
    if checkpoint.is_none() {
        let root = reader.get(&request.root_message_id, cancel)?;
        validate(&root)?;
        if root.deleted == Some(true) {
            has_gap = true;
        } else if root.id != request.message_id {
            messages.insert(0, root);
        }
    }
    // What lies outside the window and what was deleted is left out before anything is read whole,
    // so that it cannot keep the input from going on.
    let messages = hydrate_all(messages, reader, cancel)?;
    // The text of a card and the bot's confirmation of it are no part of the discussion. They were
    // examined all the same, so that a checkpoint stays where it is.
    let is_bot =
        |message: &BotTopicMessage| message.sender_type == zc_shared::bots::BotSenderType::App;
    let cards: std::collections::HashSet<String> = messages
        .iter()
        .filter(|message| is_bot(message) && message.control_card == Some(true))
        .map(|message| message.id.clone())
        .collect();
    let answers_card = |message: &BotTopicMessage| {
        is_bot(message)
            && message
                .parent_id
                .as_ref()
                .is_some_and(|it| cards.contains(it))
    };
    Ok(BotTopicHistoryBatch {
        messages: messages
            .into_iter()
            .filter(|message| !cards.contains(&message.id) && !answers_card(message))
            .collect(),
        checkpoint: request.message_id.clone(),
        has_gap,
    })
}

/// Every message with its whole content, in the order of the list; the error that came first in
/// time when one fails.
fn hydrate_all(
    messages: Vec<BotTopicMessage>,
    reader: &dyn TopicHistoryReader,
    cancel: &CancelToken,
) -> Result<Vec<BotTopicMessage>, TopicHistoryError> {
    let first = std::sync::OnceLock::new();
    let hydrated = zc_rt::par::par_try_map(messages, HYDRATIONS_AT_ONCE, |message| {
        cancel
            .check()
            .map_err(|error| SharedError::from(error).into())
            .and_then(|()| reader.hydrate(message, cancel))
            .map_err(|error| {
                // Only the first one stays.
                let _ = first.set(error);
            })
    });
    hydrated.map_err(|()| {
        first
            .into_inner()
            .expect("a hydration that failed has left its error")
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Condvar, Mutex};
    use std::thread;
    use std::time::Duration;

    use serde_json::{Value, json};
    use zc_rt::CancelReason;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_h_probe.out");
    /// No wait of a test is longer.
    const LIMIT: Duration = Duration::from_secs(10);

    /// The message a row names by its id, or by an id with fields.
    fn message(spec: &Value) -> BotTopicMessage {
        let mut whole = json!({
            "chatId": "chat", "threadId": "thread", "senderId": "user", "senderType": "user",
            "text": "text", "createdAt": 1, "kind": "text",
        });
        match spec.as_object() {
            Some(fields) => {
                for (key, value) in fields {
                    whole[key] = value.clone();
                }
            }
            None => whole["id"] = spec.clone(),
        }
        serde_json::from_value(whole).expect("a message")
    }

    /// The reader that a row scripts.
    struct Scripted {
        row: Value,
        calls: Mutex<Vec<Value>>,
        /// How many hydrations have started and how many have ended.
        hydrations: Mutex<(usize, usize)>,
        moved: Condvar,
    }

    impl TopicHistoryReader for Scripted {
        fn list(
            &self,
            page: Option<&str>,
            _cancel: &CancelToken,
        ) -> Result<TopicHistoryPage, TopicHistoryError> {
            let mut calls = self.calls.lock().expect("no call panics");
            calls.push(json!(["list", page]));
            let at: usize = page.map_or(0, |it| it[1..].parse().expect("a page's number"));
            let pages = self.row["pages"].as_array().expect("pages");
            let listed = pages.get(at).unwrap_or(&Value::Null);
            if listed == "!" {
                let error = TopicHistoryPermissionError("no access".to_owned());
                return Err(TopicHistoryError::Permission(error));
            }
            let mut messages = Vec::new();
            for spec in listed.as_array().into_iter().flatten() {
                match spec["bulk"].as_u64() {
                    Some(bulk) => {
                        messages.extend((0..bulk).map(|n| message(&json!(format!("n{n}")))));
                    }
                    None => messages.push(message(spec)),
                }
            }
            let next = if at + 1 < pages.len() || self.row["endless"] == true {
                Some(format!("p{}", at + 1))
            } else {
                self.row["last"].as_str().map(str::to_owned)
            };
            Ok(TopicHistoryPage { messages, next })
        }

        fn get(
            &self,
            message_id: &str,
            _cancel: &CancelToken,
        ) -> Result<BotTopicMessage, TopicHistoryError> {
            let mut calls = self.calls.lock().expect("no call panics");
            calls.push(json!(["get", message_id]));
            let root = &self.row["root"];
            Ok(message(if root.is_null() {
                &calls[calls.len() - 1][1]
            } else {
                root
            }))
        }

        /// Ends when all have started and those before it in the row's order have ended.
        fn hydrate(
            &self,
            mut message: BotTopicMessage,
            _cancel: &CancelToken,
        ) -> Result<BotTopicMessage, TopicHistoryError> {
            let Some(order) = self.row["hydrate"]["order"].as_array() else {
                return Ok(message);
            };
            let id = json!(message.id);
            let place = order.iter().position(|it| *it == id).expect("a place");
            let mut state = self.hydrations.lock().expect("no call panics");
            state.0 += 1;
            self.moved.notify_all();
            let (mut state, waited) = self
                .moved
                .wait_timeout_while(state, LIMIT, |it| it.0 < order.len() || it.1 < place)
                .expect("no call panics");
            assert!(!waited.timed_out(), "a hydration never had its turn");
            // The one before has left this function; now its answer arrives before the next one's.
            thread::sleep(Duration::from_millis(50));
            state.1 += 1;
            drop(state);
            self.moved.notify_all();
            let fails = self.row["hydrate"]["fails"].as_array();
            if fails.is_some_and(|it| it.contains(&id)) {
                return Err(SharedError::message(format!("{} failed", message.id)).into());
            }
            message.text = format!("full {}", message.id);
            Ok(message)
        }
    }

    #[test]
    fn a_topic_is_read_as_in_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "history" {
                continue;
            }
            count += 1;
            let request = serde_json::from_value(row["request"].clone()).expect("a request");
            let reader = Scripted {
                row: row.clone(),
                calls: Mutex::default(),
                hydrations: Mutex::default(),
                moved: Condvar::new(),
            };
            match read_topic_history(&request, &reader, &CancelToken::new()) {
                Ok(batch) => {
                    let messages: Vec<Value> = batch
                        .messages
                        .iter()
                        .map(|it| json!([it.id, it.text, it.sender_type]))
                        .collect();
                    let answer = json!({
                        "messages": messages,
                        "checkpoint": batch.checkpoint,
                        "hasGap": batch.has_gap,
                    });
                    assert!(answer == row["answer"], "answer of history row {count}");
                }
                Err(error) => {
                    let is_permission = matches!(error, TopicHistoryError::Permission(_));
                    assert_eq!(
                        json!(error.to_string()),
                        row["error"],
                        "history row {count}"
                    );
                    assert_eq!(
                        json!(is_permission),
                        row["isPermission"],
                        "history row {count}"
                    );
                }
            }
            let calls = reader.calls.lock().expect("no call panics");
            assert_eq!(json!(*calls), row["calls"], "calls of history row {count}");
        }
        assert_eq!(count, 33);
    }

    /// A topic of 40 messages; the first hydration cancels when it is told to.
    struct Crowded {
        cancels: bool,
        /// How many hydrations run, the most that ran at once, and how many were started.
        running: Mutex<(usize, usize, usize)>,
    }

    impl TopicHistoryReader for Crowded {
        fn list(
            &self,
            _page: Option<&str>,
            _cancel: &CancelToken,
        ) -> Result<TopicHistoryPage, TopicHistoryError> {
            let ids = (0..40).map(|n| message(&json!(format!("n{n}"))));
            let messages = [message(&json!("now"))].into_iter().chain(ids).collect();
            Ok(TopicHistoryPage {
                messages,
                next: None,
            })
        }

        fn get(
            &self,
            message_id: &str,
            _cancel: &CancelToken,
        ) -> Result<BotTopicMessage, TopicHistoryError> {
            Ok(message(&json!(message_id)))
        }

        fn hydrate(
            &self,
            message: BotTopicMessage,
            cancel: &CancelToken,
        ) -> Result<BotTopicMessage, TopicHistoryError> {
            {
                let mut running = self.running.lock().expect("no call panics");
                running.0 += 1;
                running.1 = running.1.max(running.0);
                running.2 += 1;
            }
            if self.cancels {
                cancel.cancel(CancelReason::User);
            }
            thread::sleep(Duration::from_millis(5));
            self.running.lock().expect("no call panics").0 -= 1;
            Ok(message)
        }
    }

    #[test]
    fn hydrations_are_bounded_and_end_with_a_cancellation() {
        let request = BotTopicHistoryRequest {
            chat_id: "chat".to_owned(),
            thread_id: "thread".to_owned(),
            root_message_id: "root".to_owned(),
            message_id: "now".to_owned(),
            checkpoint: None,
        };
        for cancels in [false, true] {
            let reader = Crowded {
                cancels,
                running: Mutex::default(),
            };
            let answer = read_topic_history(&request, &reader, &CancelToken::new());
            let (_, most, started) = *reader.running.lock().expect("no call panics");
            assert!((1..=HYDRATIONS_AT_ONCE).contains(&most), "{most} at once");
            if cancels {
                let is_cancelled = matches!(
                    answer,
                    Err(TopicHistoryError::Other(SharedError::Cancelled(
                        CancelReason::User
                    )))
                );
                assert!(is_cancelled, "a cancelled read answers its cancellation");
                assert!(started <= HYDRATIONS_AT_ONCE, "{started} were started");
            } else {
                let batch = answer.unwrap_or_else(|_| panic!("the topic is read"));
                assert_eq!((started, batch.messages.len()), (41, 41));
            }
        }
    }
}
