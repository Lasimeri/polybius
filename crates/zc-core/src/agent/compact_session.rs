//! Port of `apps/zcode-cli/packages/core/src/agent/compact-session.ts` (87 lines): the active
//! messages of a session after a compaction boundary, with the preserved segment put back.
//!
//! Mapping: `boundaryIndex` is a `usize`; the original's non-null assertion on
//! `messages[boundaryIndex]` is an `expect` naming the caller's invariant.

use zc_contracts::compact::index::CompactBoundaryPayload;
use zc_contracts::interfaces::session_store_port::{
    MessageInfo, MessagePart, MessageWithParts, Visibility,
};

use crate::agent::message_history::invalidate_runtime_token_usage;

/// `compactActiveSessionMessages(messages, boundaryIndex, includePreservedSegment)`.
pub fn compact_active_session_messages(
    messages: &[MessageWithParts],
    boundary_index: usize,
    include_preserved_segment: bool,
) -> Vec<MessageWithParts> {
    let active_messages: Vec<MessageWithParts> = messages[boundary_index..].to_vec();
    if !include_preserved_segment {
        return active_messages;
    }

    let boundary = compact_boundary_from_message(
        messages
            .get(boundary_index)
            .expect("the boundary index names a message of the session"),
    );
    let preserved_messages = compact_preserved_segment_messages(messages, boundary_index);
    let Some(preserved_segment) = boundary.and_then(|boundary| boundary.preserved_segment.as_ref())
    else {
        return active_messages;
    };
    if preserved_messages.is_empty() {
        return active_messages;
    }

    let anchor_index = active_messages
        .iter()
        .position(|message| *message.info.id() == preserved_segment.anchor_message_id);
    let insert_index = anchor_index
        .map_or(1, |index| index + 1)
        .min(active_messages.len());
    let mut result = active_messages[..insert_index].to_vec();
    result.extend(preserved_messages);
    result.extend_from_slice(&active_messages[insert_index..]);
    result
}

/// `compactPreservedSegmentMessages(messages, boundaryIndex)`.
pub fn compact_preserved_segment_messages(
    messages: &[MessageWithParts],
    boundary_index: usize,
) -> Vec<MessageWithParts> {
    let boundary = compact_boundary_from_message(
        messages
            .get(boundary_index)
            .expect("the boundary index names a message of the session"),
    );
    let Some(segment) = boundary.and_then(|boundary| boundary.preserved_segment.as_ref()) else {
        return Vec::new();
    };

    let head_index = messages
        .iter()
        .position(|message| *message.info.id() == segment.head_message_id);
    let tail_index = messages
        .iter()
        .position(|message| *message.info.id() == segment.tail_message_id);
    let (Some(head_index), Some(tail_index)) = (head_index, tail_index) else {
        return Vec::new();
    };
    if tail_index < head_index || tail_index >= boundary_index {
        return Vec::new();
    }

    messages[head_index..=tail_index]
        .iter()
        .filter(|message| is_compact_preservable_session_message(message))
        .map(clone_compact_preserved_session_message)
        .collect()
}

fn clone_compact_preserved_session_message(message: &MessageWithParts) -> MessageWithParts {
    let mut message = message.clone();
    if let MessageInfo::Assistant(info) = &mut message.info {
        info.tokens = invalidate_runtime_token_usage(&info.tokens);
    }
    message
}

/// `compactBoundaryFromMessage(message)`: the boundary of the first compaction part that has
/// one.
pub fn compact_boundary_from_message(
    message: &MessageWithParts,
) -> Option<&CompactBoundaryPayload> {
    message.parts.iter().find_map(|part| match part {
        MessagePart::Compaction(part) => part.compact_boundary.as_ref(),
        _ => None,
    })
}

/// `isCompactPreservableSessionMessage(message)`.
pub fn is_compact_preservable_session_message(message: &MessageWithParts) -> bool {
    // The UI timeline also uses the assistant role but is not a model turn; it must not
    // shift the start of the preserved group.
    let semantics = match &message.info {
        MessageInfo::User(info) => info.semantics.as_ref(),
        MessageInfo::Assistant(info) => info.semantics.as_ref(),
    };
    if semantics.is_some_and(|semantics| semantics.provider_visibility == Visibility::Hidden) {
        return false;
    }
    if message
        .parts
        .iter()
        .any(|part| matches!(part, MessagePart::Compaction(_)))
    {
        return false;
    }
    // synthetic / model-only only describe the input identity and the UI visibility; the
    // chosen replies, task results and attachments did not enter the summary, and a cold
    // restore must not drop them again because of it.
    if let MessageInfo::Assistant(info) = &message.info
        && info.error.is_some()
    {
        return false;
    }
    matches!(
        message.info,
        MessageInfo::User(_) | MessageInfo::Assistant(_)
    )
}

/// `isActiveCompactionBoundaryPart(part)`.
pub fn is_active_compaction_boundary_part(part: &MessagePart) -> bool {
    match part {
        MessagePart::Compaction(part) => {
            part.compact_boundary.is_some() || part.timeline_status.is_none()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    //! The fixture is the one of `lanes/t5/run3_probe.ts`; every expected value is its printout.

    use serde_json::{Value, json};

    use super::*;

    fn tokens() -> Value {
        json!({ "input": 10, "output": 5, "reasoning": 1, "cache": { "read": 2, "write": 3 }, "total": 21 })
    }

    fn user(id: &str, extra: Value) -> Value {
        let mut info = json!({ "id": id, "sessionID": "s", "role": "user", "time": { "created": 1 }, "agent": "build" });
        merge(&mut info, extra);
        json!({ "info": info, "parts": [] })
    }

    fn assistant(id: &str, extra: Value) -> Value {
        let mut info = json!({
            "id": id, "sessionID": "s", "role": "assistant", "time": { "created": 1 },
            "parentID": "m0", "mode": "build", "agent": "build",
            "path": { "cwd": "/w", "root": "/w" }, "cost": 0, "tokens": tokens()
        });
        merge(&mut info, extra);
        json!({ "info": info, "parts": [] })
    }

    fn merge(target: &mut Value, extra: Value) {
        if let (Some(target), Value::Object(extra)) = (target.as_object_mut(), extra) {
            target.extend(extra);
        }
    }

    fn compaction(id: &str, segment: Option<Value>, timeline_status: Option<&str>) -> Value {
        let mut boundary = json!({
            "boundaryId": "b1", "trigger": "auto", "preCompactTokenCount": 100,
            "summarizedMessageCount": 4, "summaryMessageIds": [], "traceId": "t1"
        });
        if let Some(segment) = segment {
            merge(&mut boundary, json!({ "preservedSegment": segment }));
        }
        let mut part = json!({ "id": format!("p_{id}"), "sessionID": "s", "messageID": id, "type": "compaction", "auto": true });
        if let Some(status) = timeline_status {
            merge(&mut part, json!({ "timelineStatus": status }));
        }
        merge(&mut part, json!({ "compactBoundary": boundary }));
        part
    }

    fn session(segment: Option<Value>) -> Vec<MessageWithParts> {
        let mut boundary = user("m5", json!({}));
        boundary["parts"] = json!([compaction("m5", segment, None)]);
        let hidden = json!({
            "origin": "agent_runtime", "kind": "user_prompt", "uiVisibility": "hidden",
            "providerVisibility": "hidden", "transcriptVisibility": "hidden"
        });
        [
            user("m0", json!({})),
            assistant("m1", json!({})),
            assistant("m2", json!({ "error": { "name": "APIError" } })),
            user("m3", json!({ "semantics": hidden })),
            user("m4", json!({})),
            boundary,
            user("m6", json!({})),
            user("m7", json!({})),
        ]
        .into_iter()
        .map(|message| serde_json::from_value(message).expect("the fixture is a session message"))
        .collect()
    }

    fn ids(messages: &[MessageWithParts]) -> Vec<&str> {
        messages
            .iter()
            .map(|message| message.info.id().as_str())
            .collect()
    }

    fn segment(head: &str, anchor: &str, tail: &str) -> Option<Value> {
        Some(json!({ "headMessageId": head, "anchorMessageId": anchor, "tailMessageId": tail }))
    }

    #[test]
    fn active_and_preserved_messages_are_the_original() {
        let cases = [
            (
                "anchored",
                segment("m0", "m6", "m4"),
                vec!["m5", "m6", "m0", "m1", "m4", "m7"],
                vec!["m0", "m1", "m4"],
            ),
            (
                "anchor_missing",
                segment("m0", "mX", "m4"),
                vec!["m5", "m0", "m1", "m4", "m6", "m7"],
                vec!["m0", "m1", "m4"],
            ),
            (
                "tail_before_head",
                segment("m4", "m6", "m1"),
                vec!["m5", "m6", "m7"],
                vec![],
            ),
            (
                "tail_at_boundary",
                segment("m0", "m6", "m5"),
                vec!["m5", "m6", "m7"],
                vec![],
            ),
            ("no_segment", None, vec!["m5", "m6", "m7"], vec![]),
        ];
        for (name, segment, active_with, preserved) in cases {
            let messages = session(segment);
            assert_eq!(
                ids(&compact_active_session_messages(&messages, 5, true)),
                active_with,
                "{name}"
            );
            assert_eq!(
                ids(&compact_active_session_messages(&messages, 5, false)),
                ["m5", "m6", "m7"],
                "{name}"
            );
            assert_eq!(
                ids(&compact_preserved_segment_messages(&messages, 5)),
                preserved,
                "{name}"
            );
        }
    }

    #[test]
    fn preserved_assistant_tokens_are_zeroed() {
        let preserved = compact_preserved_segment_messages(&session(segment("m0", "m6", "m4")), 5);
        let assistant = preserved
            .iter()
            .find_map(|message| match &message.info {
                MessageInfo::Assistant(info) => Some(info),
                MessageInfo::User(_) => None,
            })
            .expect("the preserved segment holds the assistant m1");
        assert_eq!(
            serde_json::to_value(assistant.tokens).expect("tokens serialize"),
            json!({ "total": 0, "input": 0, "output": 0, "reasoning": 0, "cache": { "read": 0, "write": 0 } })
        );
    }

    #[test]
    fn preservable_boundary_and_part_predicates_are_the_original() {
        let messages = session(None);
        let preservable: Vec<bool> = messages
            .iter()
            .map(is_compact_preservable_session_message)
            .collect();
        assert_eq!(
            preservable,
            [true, true, false, false, true, false, true, true]
        );
        assert_eq!(
            compact_boundary_from_message(&messages[5])
                .map(|boundary| boundary.boundary_id.as_str()),
            Some("b1")
        );
        let without_boundary = |status: Option<&str>| {
            let mut part = compaction("m9", None, status);
            part.as_object_mut()
                .expect("a part is an object")
                .remove("compactBoundary");
            part
        };
        let parts: Vec<MessagePart> = [
            compaction("m9", None, None),
            compaction("m9", None, Some("completed")),
            without_boundary(Some("completed")),
            without_boundary(None),
            json!({ "id": "p_t", "sessionID": "s", "messageID": "m9", "type": "text", "text": "hi" }),
        ]
        .into_iter()
        .map(|part| serde_json::from_value(part).expect("the fixture is a message part"))
        .collect();
        let active: Vec<bool> = parts
            .iter()
            .map(is_active_compaction_boundary_part)
            .collect();
        assert_eq!(active, [true, true, false, true, false]);
    }
}
