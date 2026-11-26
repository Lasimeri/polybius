//! Port of `packages/shared/src/zcodePersistedMessageMerge.ts`: merging consecutive assistant
//! messages of one turn back into one.
//!
//! The ZCode runtime persists **every LLM call** of one user turn as a separate assistant message
//! (each with time.created / completed). The old task projection model has only one assistant per
//! turn, and the UI was designed for it (one assistant, one "worked X seconds" block). Adjacent
//! assistants after the mapping are merged back into one here, restoring the invariant "one
//! assistant per turn"; the old projection data alternates strictly anyway, and for it this is a
//! no-op.
//!
//! On the way turnIndex is assigned explicitly by counting users, fixing the minor bug of the
//! `Math.floor(index / 2)` fallback of `toTaskChatMessages` with several assistants.

use crate::zcode_task_types_core::{
    ZCodePersistedMessage, ZCodePersistedMessagePart, ZCodePersistedMessageRole,
};

/// `coalesceConsecutiveZCodeAssistants`.
pub fn coalesce_consecutive_zcode_assistants(
    messages: &[ZCodePersistedMessage],
) -> Vec<ZCodePersistedMessage> {
    let mut merged: Vec<ZCodePersistedMessage> = Vec::new();
    for message in messages {
        // Synthetic timelines like compact / fork / goal verifier have the assistant role, but
        // they are message boundaries, not the body of the same round; merging them would
        // swallow the divider line and add the maintenance time to the previous reply.
        if let Some(last) = merged.last_mut()
            && message.role == ZCodePersistedMessageRole::Assistant
            && last.role == ZCodePersistedMessageRole::Assistant
            && last.synthetic_timeline.is_none()
            && message.synthetic_timeline.is_none()
            && last.goal_iteration == message.goal_iteration
        {
            *last = merge_assistant_pair(last, message);
            continue;
        }
        merged.push(message.clone());
    }

    let mut turn: i64 = -1;
    merged
        .into_iter()
        .map(|mut message| {
            if message.role == ZCodePersistedMessageRole::User {
                turn += 1;
            }
            let effective_turn = turn.max(0) as u64;
            message.turn_index = Some(effective_turn);
            message
        })
        .collect()
}

fn merge_assistant_pair(
    first: &ZCodePersistedMessage,
    next: &ZCodePersistedMessage,
) -> ZCodePersistedMessage {
    let first_tools = first.tools.clone().unwrap_or_default();
    let next_tools = next.tools.clone().unwrap_or_default();
    let tool_index_offset = first_tools.len() as u64;
    let merged_tools = if first_tools.len() + next_tools.len() > 0 {
        Some([first_tools, next_tools].concat())
    } else {
        None
    };

    let first_parts = first.parts.clone().unwrap_or_default();
    let shifted_next_parts: Vec<ZCodePersistedMessagePart> = next
        .parts
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|part| match part {
            ZCodePersistedMessagePart::ToolCall { tool_index } => {
                ZCodePersistedMessagePart::ToolCall {
                    tool_index: tool_index + tool_index_offset,
                }
            }
            other => other,
        })
        .collect();
    let merged_parts = if first_parts.len() + shifted_next_parts.len() > 0 {
        Some([first_parts, shifted_next_parts].concat())
    } else {
        None
    };

    let merged_content = format!("{}{}", first.content, next.content);
    let merged_thought = if first.thought.is_none() && next.thought.is_none() {
        None
    } else {
        Some(format!(
            "{}{}",
            first.thought.as_deref().unwrap_or(""),
            next.thought.as_deref().unwrap_or("")
        ))
    };

    // A round without a completed time yet means the whole turn is not over; the duration stays
    // empty so the UI shows "working".
    let duration_ms = match (first.duration_ms, next.duration_ms) {
        (Some(_), Some(next_duration)) => {
            Some((next.timestamp as f64 + next_duration - first.timestamp as f64).max(0.0))
        }
        _ => None,
    };

    let character_count = if first.character_count.is_none() && next.character_count.is_none() {
        None
    } else {
        Some(zc_json::utf16::len(&merged_content) as u64)
    };
    let merged_message_ids = collect_merged_message_ids(first, next);

    ZCodePersistedMessage {
        content: merged_content,
        timestamp: first.timestamp,
        model: next.model.clone().or_else(|| first.model.clone()),
        duration_ms,
        character_count,
        interrupted: next.interrupted.or(first.interrupted),
        feedback: next.feedback.or(first.feedback),
        merged_message_ids: (!merged_message_ids.is_empty()).then_some(merged_message_ids),
        goal_iteration: next.goal_iteration.or(first.goal_iteration),
        attachments: next
            .attachments
            .clone()
            .or_else(|| first.attachments.clone()),
        tools: merged_tools,
        thought: merged_thought,
        parts: merged_parts,
        checkpoint_state: next.checkpoint_state.or(first.checkpoint_state),
        checkpoint_reason: next.checkpoint_reason.or(first.checkpoint_reason),
        checkpoint_updated_at: next.checkpoint_updated_at.or(first.checkpoint_updated_at),
        body_refs: next.body_refs.clone().or_else(|| first.body_refs.clone()),
        tool_slice: next.tool_slice.clone().or_else(|| first.tool_slice.clone()),
        ..first.clone()
    }
}

fn collect_merged_message_ids(
    first: &ZCodePersistedMessage,
    next: &ZCodePersistedMessage,
) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let candidates = first
        .id
        .iter()
        .chain(first.merged_message_ids.iter().flatten())
        .chain(next.id.iter())
        .chain(next.merged_message_ids.iter().flatten());
    for id in candidates {
        if !id.is_empty() && !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn message(value: serde_json::Value) -> ZCodePersistedMessage {
        serde_json::from_value(value).expect("message")
    }

    #[test]
    fn merges_consecutive_assistants_and_numbers_turns() {
        let messages = [
            message(json!({"id": "u1", "role": "user", "content": "q", "timestamp": 0})),
            message(
                json!({"id": "a1", "role": "assistant", "content": "x", "timestamp": 10,
                "durationMs": 5, "tools": [{"toolName": "Bash", "input": {"command": "ls"}}],
                "parts": [{"type": "tool-call", "toolIndex": 0}]}),
            ),
            message(
                json!({"id": "a2", "role": "assistant", "content": "y", "timestamp": 20,
                "durationMs": 5, "tools": [{"toolName": "Read", "input": {"path": "/x"}}],
                "parts": [{"type": "tool-call", "toolIndex": 0}], "characterCount": 1}),
            ),
        ];
        let merged = coalesce_consecutive_zcode_assistants(&messages);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[1].content, "xy");
        assert_eq!(merged[1].duration_ms, Some(15.0));
        assert_eq!(merged[1].character_count, Some(2));
        assert_eq!(
            merged[1].merged_message_ids,
            Some(vec!["a1".to_string(), "a2".to_string()])
        );
        assert_eq!(
            merged[1].parts.as_ref().map(|parts| parts[1].clone()),
            Some(ZCodePersistedMessagePart::ToolCall { tool_index: 1 })
        );
        assert_eq!(merged[0].turn_index, Some(0));
        assert_eq!(merged[1].turn_index, Some(0));
    }
}
