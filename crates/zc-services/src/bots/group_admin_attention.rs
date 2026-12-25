//! Port of `packages/services/src/bots/groupAdminAttention.ts` (53 lines): the errors that need a
//! group's administrator, and who has been told of which already.
//!
//! NO DERIVED DEBUG: [`BotReplyError`] holds the texts a bot sends to a chat, and
//! [`BotAdminRequiredError`] a text that is told there; both are written by hand and count.
//! [`GroupAdminAttention`] has none, for its keys name chats and owners. No `BotActor` and no
//! `BotOutboundMessage` is formatted here: both can hold a token.
//!
//! RECORDED DEVIATION: the Display of [`BotReplyError`] counts its replies. The original's `message`
//! is the joined texts of the replies; here that is the method [`BotReplyError::message`], because
//! no error text formats what a bot sends to a chat. A port of a reader of that `message` calls the
//! method and never formats the error; one that logs the error logs the count. READERS IN THE
//! ORIGINAL'S bots DIRECTORY, by search: 0 files name the class beside this one; the eleven files
//! with the ledger's flag and those named after a vendor's messenger are not searched.
//!
//! The functions of the object that the original's factory answers are methods, and its map stands
//! behind a mutex.
//!
//! Proven by the 14 `attention`, 4 `reply-error` and 1 `admin-error` rows of
//! lanes/t26/group_g_probe.out, which hold the 2 cases of the original's botAdminAttention.test.ts
//! (node 26.15.0; 24.14.0, which the original pins, is not measured).

use std::error::Error;
use std::fmt;

use zc_shared::bots::{BotActor, BotOutboundMessage};

/// An error of the configuration or of a connection that the service recognised for certain. Only
/// such an error is raised to the administrator: a model's output is never searched for one.
pub struct BotAdminRequiredError {
    /// What is missing, as a short name.
    pub reason: String,
    /// The text of the error.
    pub message: String,
}

impl fmt::Display for BotAdminRequiredError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl fmt::Debug for BotAdminRequiredError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BotAdminRequiredError")
            .field("reason", &self.reason)
            .field("message_bytes", &self.message.len())
            .finish()
    }
}

impl Error for BotAdminRequiredError {}

/// Keeps the structured replies of a preparation, so that a continued topic does not lose the
/// recipients in a plain text.
pub struct BotReplyError {
    /// The replies.
    pub replies: Vec<BotOutboundMessage>,
}

impl BotReplyError {
    /// The texts of the replies, one below the other: the original's `message`. It is a text for a
    /// chat and never goes into a log line.
    pub fn message(&self) -> String {
        let texts: Vec<&str> = self.replies.iter().map(|it| it.text.as_str()).collect();
        texts.join("\n")
    }
}

impl fmt::Display for BotReplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a bot's answer of {} replies", self.replies.len())
    }
}

impl fmt::Debug for BotReplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BotReplyError")
            .field("replies", &self.replies.len())
            .finish()
    }
}

impl Error for BotReplyError {}

/// Who has been told of what. It takes no part in accepting, authorising or running a task, and
/// after a restart a reminder is allowed again.
#[derive(Default)]
pub struct GroupAdminAttention {
    /// The keys, the oldest first.
    sent: std::sync::Mutex<std::collections::VecDeque<String>>,
}

/// Nobody has been told of anything.
pub fn create_group_admin_attention() -> GroupAdminAttention {
    GroupAdminAttention::default()
}

/// The place and the owner as the original's `JSON.stringify` writes them, with the `:` that ends
/// them in a key.
fn scope(actor: &BotActor, owner: &str) -> String {
    let place = serde_json::json!([actor.bot_id, actor.chat_id, actor.thread_id, owner]);
    format!("{place}:")
}

fn filled(text: Option<&str>) -> Option<&str> {
    text.filter(|it| !it.is_empty())
}

impl GroupAdminAttention {
    fn sent(&self) -> std::sync::MutexGuard<'_, std::collections::VecDeque<String>> {
        self.sent
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whom a message mentions for a reason: the owner the first time, nobody afterwards; none
    /// outside a group or without an owner. The 1000 youngest reasons are remembered.
    pub fn mention(
        &self,
        actor: &BotActor,
        owner: Option<&str>,
        reason: &str,
    ) -> Option<Vec<String>> {
        let owner = filled(owner)?;
        if actor.chat_type != zc_shared::bots::BotChatType::Group {
            return None;
        }
        filled(actor.chat_id.as_deref())?;
        let key = scope(actor, owner) + reason;
        let mut sent = self.sent();
        if sent.contains(&key) {
            return Some(Vec::new());
        }
        sent.push_back(key);
        if sent.len() > 1000 {
            sent.pop_front();
        }
        Some(vec![owner.to_owned()])
    }

    /// Forgets a reason, so that it is told again; without a reason all of the owner's in that
    /// place but the requests for a permission and for a plan; without an actor everything.
    pub fn clear(&self, actor: Option<&BotActor>, owner: Option<&str>, reason: Option<&str>) {
        let Some(actor) = actor else {
            self.sent().clear();
            return;
        };
        let Some(owner) = filled(owner) else {
            return;
        };
        let scope = scope(actor, owner);
        self.sent().retain(|key| {
            let Some(told) = key.strip_prefix(&scope) else {
                return true;
            };
            match filled(reason) {
                Some(reason) => told != reason,
                None => told.starts_with("permission:") || told.starts_with("plan:"),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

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

    #[test]
    fn a_reason_is_told_once_until_it_is_cleared() {
        for (at, row) in rows("attention", 14).iter().enumerate() {
            let notices = create_group_admin_attention();
            let mut place = None;
            for (step, wanted) in row["steps"]
                .as_array()
                .expect("steps")
                .iter()
                .zip(row["answers"].as_array().expect("answers"))
            {
                let actor: Option<BotActor> = step
                    .get("actor")
                    .map(|it| serde_json::from_value(it.clone()).expect("an actor"));
                let owner = step["owner"].as_str();
                let reason = step["reason"].as_str();
                let operation = step["op"].as_str().expect("an operation");
                let answer = match operation {
                    "mention" => {
                        let actor = actor.as_ref().expect("a mention has an actor");
                        let answer = notices.mention(actor, owner, reason.expect("a reason"));
                        place = Some(actor.clone());
                        json!(answer)
                    }
                    "clear" => {
                        notices.clear(actor.as_ref(), owner, reason);
                        Value::Null
                    }
                    _ => {
                        let actor = place.as_ref().expect("a mention came first");
                        for index in 0..step["count"].as_u64().expect("a count") {
                            notices.mention(actor, Some("owner"), &format!("{operation}:{index}"));
                        }
                        Value::Null
                    }
                };
                assert!(
                    answer == *wanted,
                    "attention row {at}, a step of {operation}"
                );
            }
        }
    }

    #[test]
    fn an_error_says_its_message_and_formats_no_reply() {
        for (at, row) in rows("reply-error", 4).iter().enumerate() {
            let replies = row["texts"]
                .as_array()
                .expect("texts")
                .iter()
                .map(|text| {
                    serde_json::from_value(json!({
                        "botId": "bot",
                        "provider": "telegram",
                        "providerUserId": "member",
                        "text": text,
                    }))
                    .expect("a reply")
                })
                .collect::<Vec<BotOutboundMessage>>();
            let count = replies.len();
            let error = BotReplyError { replies };
            assert!(
                error.message() == row["message"].as_str().expect("a message"),
                "reply-error row {at}"
            );
            assert_eq!(
                error.to_string(),
                format!("a bot's answer of {count} replies")
            );
            assert_eq!(
                format!("{error:?}"),
                format!("BotReplyError {{ replies: {count} }}")
            );
        }
        let row = &rows("admin-error", 1)[0];
        let text = |key: &str| row[key].as_str().expect("a text").to_owned();
        let error = BotAdminRequiredError {
            reason: text("reason"),
            message: text("message"),
        };
        assert_eq!(error.to_string(), text("message"));
        assert_eq!(
            format!("{error:?}"),
            "BotAdminRequiredError { reason: \"model\", message_bytes: 8 }"
        );
    }
}
