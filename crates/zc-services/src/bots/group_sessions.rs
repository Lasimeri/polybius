//! Port of `packages/services/src/bots/groupSessions.ts` (37 lines): which conversation a message
//! belongs to, and who may do what in a group.
//!
//! [`BotConversationActor`] is the original's `Pick` of five fields of a `BotActor`; it holds ids
//! alone. No `BotActor` is formatted here, for one can hold a token, and
//! [`GroupChatIdRequiredError`] names no id.
//!
//! Proven by the 80 `conversation-key`, 5 `state-key`, 15 `owner-command` and 18 `can-answer` rows of
//! lanes/t26/group_g_probe.out, which hold the cases of the original's botsGroupSessions.test.ts
//! but for those of the shared schemas (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use std::error::Error;
use std::fmt;

use zc_json::maybe::Maybe;
use zc_shared::bots::{BotActor, BotChatType, BotContextState};

/// A message from a group came without the group's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupChatIdRequiredError;

impl fmt::Display for GroupChatIdRequiredError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Group chat ID is required")
    }
}

impl Error for GroupChatIdRequiredError {}

/// What of an actor says which conversation it stands in.
#[derive(Debug, Clone, PartialEq)]
pub struct BotConversationActor {
    /// The bot.
    pub bot_id: String,
    /// The chat type.
    pub chat_type: BotChatType,
    /// The chat.
    pub chat_id: Option<String>,
    /// The topic.
    pub thread_id: Option<String>,
    /// The topic of the conversation that is continued, before `thread_id`; null is the group's
    /// default task.
    pub conversation_thread_id: Maybe<String>,
}

impl From<&BotActor> for BotConversationActor {
    fn from(actor: &BotActor) -> Self {
        BotConversationActor {
            bot_id: actor.bot_id.clone(),
            chat_type: actor.chat_type,
            chat_id: actor.chat_id.clone(),
            thread_id: actor.thread_id.clone(),
            conversation_thread_id: actor.conversation_thread_id.clone(),
        }
    }
}

/// The key of a conversation. A group is never named by the sender: several people would end up in
/// a private chat or make a task each.
pub fn get_bot_conversation_key(
    actor: &BotConversationActor,
) -> Result<String, GroupChatIdRequiredError> {
    if actor.chat_type == BotChatType::Private {
        return Ok(actor.bot_id.clone());
    }
    let chat_id = filled(actor.chat_id.as_ref()).ok_or(GroupChatIdRequiredError)?;
    // The old key of a group's default task stays as it was; a topic has a key of its own and never
    // covers that task.
    let thread_id = match &actor.conversation_thread_id {
        Maybe::Absent => actor.thread_id.as_ref(),
        Maybe::Null => None,
        Maybe::Value(thread_id) => Some(thread_id),
    };
    let parts: Vec<String> = [
        Some(actor.bot_id.as_str()),
        Some(chat_id),
        filled(thread_id),
    ]
    .into_iter()
    .flatten()
    .map(zc_json::stringify::quote)
    .collect();
    Ok(format!("[{}]", parts.join(",")))
}

/// A trimmed id that is not empty.
fn filled(id: Option<&String>) -> Option<&str> {
    id.map(|it| it.trim_matches(zc_json::number::is_js_whitespace))
        .filter(|it| !it.is_empty())
}

/// The key of the conversation that a saved state belongs to.
pub fn get_bot_state_key(context: &BotContextState) -> Result<String, GroupChatIdRequiredError> {
    let group = context.group.as_ref();
    get_bot_conversation_key(&BotConversationActor {
        bot_id: context.bot_id.clone(),
        chat_type: match group {
            Some(_) => BotChatType::Group,
            None => BotChatType::Private,
        },
        chat_id: group.map(|it| it.chat_id.clone()),
        thread_id: group.and_then(|it| it.thread_id.clone()),
        conversation_thread_id: Maybe::Absent,
    })
}

/// Whether a command in a group is the owner's alone.
pub fn is_group_owner_command(command: &str) -> bool {
    !["help", "status", "message", "answer"].contains(&command)
}

/// Whether somebody may answer a question in a group: the owner always, the one who started the
/// task unless it is about a plan.
pub fn can_answer_group_question(
    actor_id: &str,
    owner_id: &str,
    initiator_id: Option<&str>,
    is_plan: bool,
) -> bool {
    actor_id == owner_id || (!is_plan && initiator_id == Some(actor_id))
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

    fn told(answer: Result<String, GroupChatIdRequiredError>) -> (&'static str, String) {
        match answer {
            Ok(key) => ("answer", key),
            Err(error) => ("error", error.to_string()),
        }
    }

    #[test]
    fn a_conversation_has_the_originals_key() {
        for row in rows("conversation-key", 80) {
            let mut actor = row["actor"].clone();
            actor["provider"] = json!("telegram");
            actor["providerUserId"] = json!("member");
            let actor: BotActor = serde_json::from_value(actor).expect("an actor");
            let (field, text) = told(get_bot_conversation_key(&(&actor).into()));
            assert_eq!(row[field], json!(text), "{}", row["actor"]);
        }
    }

    #[test]
    fn a_state_has_the_originals_key() {
        for row in rows("state-key", 5) {
            let mut state = json!({
                "botId": row["botId"],
                "workspacePath": "/work",
                "mode": "draft",
                "activeTaskId": null,
                "updatedAt": 1,
            });
            if row["group"].is_object() {
                let mut group = json!({
                    "name": "group",
                    "ownerId": "owner",
                    "enabled": true,
                    "taskIds": [],
                    "currentOptions": {},
                });
                for (key, value) in row["group"].as_object().expect("a group") {
                    group[key] = value.clone();
                }
                state["group"] = group;
            }
            let state: BotContextState = serde_json::from_value(state).expect("a state");
            let (field, text) = told(get_bot_state_key(&state));
            assert_eq!(row[field], json!(text), "{}", row["group"]);
        }
    }

    #[test]
    fn a_command_is_the_owners_as_in_the_original() {
        for row in rows("owner-command", 15) {
            let command = row["command"].as_str().expect("a command");
            assert_eq!(
                json!(is_group_owner_command(command)),
                row["answer"],
                "{command:?}"
            );
        }
    }

    #[test]
    fn a_question_is_answered_by_whom_the_original_lets() {
        for row in rows("can-answer", 18) {
            let answer = can_answer_group_question(
                row["actorId"].as_str().expect("an actor"),
                row["ownerId"].as_str().expect("an owner"),
                row["initiatorId"].as_str(),
                row["isPlan"].as_bool().expect("a plan or not"),
            );
            assert_eq!(json!(answer), row["answer"], "{row}");
        }
    }
}
