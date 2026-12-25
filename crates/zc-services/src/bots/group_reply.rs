//! Port of `packages/services/src/bots/groupReply.ts` (12 lines): where an answer goes when the
//! message it answers is refused as a target.
//!
//! Difference: [`ReplyTarget`] is the original's `Pick` of three fields of an outbound message; a
//! caller puts the answer's three fields back into its message.
//!
//! Proven by the 36 `reply` rows of lanes/t26/group_g_probe.out, every combination of an absent, an
//! empty and a set field (node 26.15.0; 24.14.0, which the original pins, is not measured).

/// The place an answer goes to. It holds ids alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyTarget {
    /// The message that is answered.
    pub reply_to_message_id: Option<String>,
    /// The topic.
    pub thread_id: Option<String>,
    /// The first message of the topic.
    pub root_message_id: Option<String>,
}

/// The one step down after a clear refusal: a topic's answer never lands in the group's main chat,
/// and the target that was refused is never tried again. None where no step is left.
pub fn get_unavailable_reply_fallback(target: &ReplyTarget) -> Option<ReplyTarget> {
    let filled = |id: &Option<String>| id.clone().filter(|it| !it.is_empty());
    let in_topic = filled(&target.thread_id).is_some();
    let root = filled(&target.root_message_id);
    let refused =
        filled(&target.reply_to_message_id).or_else(|| root.clone().filter(|_| in_topic))?;
    let reply_to_message_id = if in_topic {
        Some(root.filter(|it| *it != refused)?)
    } else {
        None
    };
    Some(ReplyTarget {
        reply_to_message_id,
        ..target.clone()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_g_probe.out");

    fn target(value: &Value) -> ReplyTarget {
        let field = |key: &str| value[key].as_str().map(str::to_owned);
        ReplyTarget {
            reply_to_message_id: field("replyToMessageId"),
            thread_id: field("threadId"),
            root_message_id: field("rootMessageId"),
        }
    }

    #[test]
    fn the_fallback_is_the_originals() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "reply" {
                continue;
            }
            count += 1;
            let expected = row["answer"].is_object().then(|| target(&row["answer"]));
            let answer = get_unavailable_reply_fallback(&target(&row["target"]));
            assert_eq!(answer, expected, "{}", row["target"]);
        }
        assert_eq!(count, 36);
    }
}
