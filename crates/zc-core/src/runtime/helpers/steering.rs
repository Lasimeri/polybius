//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/steering.ts`: the size limit and
//! preview of a steering input, the latest user message, and the copy of a message and of a part
//! into a forked child session (with every embedded id remapped to the child's identities).
//!
//! A JS `Map` of ids is a `HashMap<String, String>` (lookup only). `strictLocalReferences?` is a
//! `bool` (absent is `false`). A thrown `Error` is `RuntimeError::new` with the original's message.
//! Truthiness of the original's ids is kept: an empty string counts as missing where the original
//! tests `if (id)` or `!mapped`, and as present where it uses `??`. The spread
//! `{ ...part, id, sessionID, messageID }` sets the identity of whichever part variant it is
//! ([`set_part_identity`]; the contracts' `MessagePart` has no setter).

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use zc_contracts::compact::index::CompactPreservedSegment;
use zc_contracts::interfaces::session_store_port::{
    FilePart, MessageInfo, MessagePart, MessageProjectionAnchor, StableForkGoalBoundaryMetadata,
    TimelinePart, TimelinePartCommon, ToolState,
};
use zc_contracts::interfaces::shared::{MessageId, PartId, SessionId, create_part_id};
use zc_contracts::model::index::ModelMessageRole;

use super::conversation::ConversationMessageView;
use zc_json::Maybe;
use zc_json::number::is_js_whitespace;
use zc_json::utf16;

use crate::runtime::types::RuntimeError;

/// `MAX_TURN_STEER_INPUT_BYTES`.
pub const MAX_TURN_STEER_INPUT_BYTES: usize = 200_000;

/// `TURN_STEER_INPUT_PREVIEW_CHARS`.
const TURN_STEER_INPUT_PREVIEW_CHARS: usize = 200;

/// `measureUtf8Bytes`.
pub fn measure_utf8_bytes(value: &str) -> usize {
    value.len()
}

/// `previewInput`: every run of whitespace becomes one space, the ends are trimmed, and the
/// result is cut at 200 UTF-16 units with `...` appended.
pub fn preview_input(value: &str) -> String {
    let mut collapsed = String::with_capacity(value.len());
    let mut in_whitespace = false;
    for c in value.chars() {
        if is_js_whitespace(c) {
            if !in_whitespace {
                collapsed.push(' ');
            }
            in_whitespace = true;
        } else {
            collapsed.push(c);
            in_whitespace = false;
        }
    }
    let normalized = collapsed.trim_matches(is_js_whitespace);
    if utf16::len(normalized) <= TURN_STEER_INPUT_PREVIEW_CHARS {
        return normalized.to_string();
    }
    format!(
        "{}...",
        utf16::slice(normalized, 0, TURN_STEER_INPUT_PREVIEW_CHARS as i64)
    )
}

/// `findLatestUserMessageFromEnd`: how many messages follow the latest user message.
/// Generic over the contract's and the agent's message type (request R-T10-9).
pub fn find_latest_user_message_from_end<M: ConversationMessageView>(
    messages: &[M],
) -> Option<usize> {
    messages
        .iter()
        .rposition(|message| message.message_role() == ModelMessageRole::User)
        .map(|index| messages.len() - 1 - index)
}

/// The `options` of [`clone_message_for_fork`].
#[derive(Clone, Copy)]
pub struct CloneMessageForForkOptions<'a> {
    /// `forkedSessionId`.
    pub forked_session_id: &'a str,
    /// `messageIdMap`.
    pub message_id_map: &'a HashMap<MessageId, MessageId>,
    /// `nextMessageId`.
    pub next_message_id: &'a str,
    /// `turnIdMap`.
    pub turn_id_map: Option<&'a HashMap<String, String>>,
    /// `productTurnIdMap`.
    pub product_turn_id_map: Option<&'a HashMap<String, String>>,
    /// `targetIdMap`.
    pub target_id_map: Option<&'a HashMap<String, String>>,
    /// `verificationEntryIdMap`.
    pub verification_entry_id_map: Option<&'a HashMap<String, String>>,
    /// `strictLocalReferences`.
    pub strict_local_references: bool,
}

/// `!value` for an optional string of the original.
fn is_falsy(value: Option<&String>) -> bool {
    value.is_none_or(|value| value.is_empty())
}

/// `cloneMessageForFork`.
pub fn clone_message_for_fork(
    message: &MessageInfo,
    options: &CloneMessageForForkOptions<'_>,
) -> Result<MessageInfo, RuntimeError> {
    // Copy by value plus provenance: the child sorts, renders and continues with new local ids;
    // forkOrigin only serves tracing and debugging and takes no part in the child's UI placement.
    let fork_origin = json!({
        "sessionId": message.session_id(),
        "messageId": message.id(),
    });
    let with_fork_origin = |metadata: &Option<Map<String, Value>>| {
        let mut metadata = metadata.clone().unwrap_or_default();
        metadata.insert("forkOrigin".to_string(), fork_origin.clone());
        Some(metadata)
    };
    match message {
        MessageInfo::User(user) => {
            let anchor = user
                .anchor
                .as_ref()
                .map(|anchor| clone_message_anchor_for_fork(anchor, options))
                .transpose()?;
            let mut cloned = user.clone();
            cloned.id = options.next_message_id.to_string();
            cloned.session_id = options.forked_session_id.to_string();
            if anchor.is_some() {
                cloned.anchor = anchor;
            }
            cloned.metadata = with_fork_origin(&user.metadata);
            Ok(MessageInfo::User(cloned))
        }
        MessageInfo::Assistant(assistant) => {
            let anchor = assistant
                .anchor
                .as_ref()
                .map(|anchor| clone_message_anchor_for_fork(anchor, options))
                .transpose()?;
            let parent_id = options.message_id_map.get(&assistant.parent_id);
            if is_falsy(parent_id) && options.strict_local_references {
                return Err(RuntimeError::new(format!(
                    "Fork assistant parent is outside child transcript: {}",
                    assistant.parent_id
                )));
            }
            let mut cloned = assistant.clone();
            cloned.id = options.next_message_id.to_string();
            cloned.session_id = options.forked_session_id.to_string();
            cloned.parent_id = parent_id.unwrap_or(&assistant.parent_id).clone();
            if anchor.is_some() {
                cloned.anchor = anchor;
            }
            cloned.metadata = with_fork_origin(&assistant.metadata);
            Ok(MessageInfo::Assistant(cloned))
        }
    }
}

/// `cloneMessageAnchorForFork`.
fn clone_message_anchor_for_fork(
    anchor: &MessageProjectionAnchor,
    options: &CloneMessageForForkOptions<'_>,
) -> Result<MessageProjectionAnchor, RuntimeError> {
    let map_message = |id: &MessageId, field: &str| -> Result<MessageId, RuntimeError> {
        let mapped = options.message_id_map.get(id);
        if is_falsy(mapped) && options.strict_local_references {
            return Err(RuntimeError::new(format!(
                "Fork {field} is outside child transcript: {id}"
            )));
        }
        Ok(mapped.unwrap_or(id).clone())
    };
    let map_identity = |id: &str,
                        map: Option<&HashMap<String, String>>,
                        field: &str|
     -> Result<String, RuntimeError> {
        let mapped = map.and_then(|map| map.get(id));
        if is_falsy(mapped) && options.strict_local_references {
            return Err(RuntimeError::new(format!(
                "Fork {field} has no child-local identity: {id}"
            )));
        }
        Ok(mapped.map_or_else(|| id.to_string(), Clone::clone))
    };
    let goal_boundary = match &anchor.goal_boundary {
        Some(StableForkGoalBoundaryMetadata::Snapshot {
            target,
            verification_entry_ids,
        }) => {
            let mut next_target = (**target).clone();
            next_target.session_id = options.forked_session_id.to_string();
            next_target.target_id =
                map_identity(&target.target_id, options.target_id_map, "goal target")?;
            next_target.active_input_id = Maybe::Null;
            next_target.active_run_started_at_ms = Maybe::Null;
            next_target.active_run_last_seen_at_ms = Maybe::Null;
            Some(StableForkGoalBoundaryMetadata::Snapshot {
                target: Box::new(next_target),
                verification_entry_ids: verification_entry_ids
                    .iter()
                    .map(|id| {
                        map_identity(id, options.verification_entry_id_map, "goal verifier entry")
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            })
        }
        other => other.clone(),
    };
    let mut cloned = anchor.clone();
    if let Some(turn_id) = anchor.turn_id.as_ref().filter(|id| !id.is_empty()) {
        cloned.turn_id = Some(map_identity(turn_id, options.turn_id_map, "anchor turn")?);
    }
    if let Some(product_turn_id) = anchor.product_turn_id.as_ref().filter(|id| !id.is_empty()) {
        cloned.product_turn_id = Some(map_identity(
            product_turn_id,
            options.product_turn_id_map,
            "anchor product turn",
        )?);
    }
    if let Some(ordered_message_ids) = &anchor.ordered_message_ids {
        cloned.ordered_message_ids = Some(
            ordered_message_ids
                .iter()
                .map(|id| map_message(id, "anchor orderedMessageId"))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    if let Some(boundary_message_id) = anchor
        .boundary_message_id
        .as_ref()
        .filter(|id| !id.is_empty())
    {
        cloned.boundary_message_id = Some(map_message(
            boundary_message_id,
            "anchor boundaryMessageId",
        )?);
    }
    if goal_boundary.is_some() {
        cloned.goal_boundary = goal_boundary;
    }
    Ok(cloned)
}

/// The `options` of [`clone_part_for_fork`].
#[derive(Clone, Copy)]
pub struct ClonePartForForkOptions<'a> {
    /// `forkedSessionId`.
    pub forked_session_id: &'a str,
    /// `nextMessageId`.
    pub next_message_id: &'a str,
    /// `nextPartId`.
    pub next_part_id: Option<&'a str>,
    /// `partIdMap`.
    pub part_id_map: Option<&'a HashMap<PartId, PartId>>,
    /// `messageIdMap`.
    pub message_id_map: Option<&'a HashMap<MessageId, MessageId>>,
    /// `turnIdMap`.
    pub turn_id_map: Option<&'a HashMap<String, String>>,
    /// `targetIdMap`.
    pub target_id_map: Option<&'a HashMap<String, String>>,
    /// `verificationIdMap`.
    pub verification_id_map: Option<&'a HashMap<String, String>>,
    /// `toolCallIdMap`.
    pub tool_call_id_map: Option<&'a HashMap<String, String>>,
    /// `strictLocalReferences`.
    pub strict_local_references: bool,
}

/// `{ ...part, id, sessionID, messageID }` for every variant of a part.
fn set_part_identity(
    part: &mut MessagePart,
    id: PartId,
    session_id: &SessionId,
    message_id: &MessageId,
) {
    macro_rules! set {
        ($p:expr) => {{
            $p.id = id;
            $p.session_id = session_id.clone();
            $p.message_id = message_id.clone();
        }};
    }
    match part {
        MessagePart::Text(p) => set!(p),
        MessagePart::Reasoning(p) => set!(p),
        MessagePart::File(p) => set!(p),
        MessagePart::Agent(p) => set!(p),
        MessagePart::Compaction(p) => set!(p),
        MessagePart::Timeline(TimelinePart::ContextCompaction(p)) => set!(p),
        MessagePart::Timeline(TimelinePart::GoalVerification(p)) => set!(p),
        MessagePart::Timeline(TimelinePart::SessionFork(p)) => set!(p),
        MessagePart::Timeline(TimelinePart::ModelChange(p)) => set!(p),
        MessagePart::Subtask(p) => set!(p),
        MessagePart::Retry(p) => set!(p),
        MessagePart::StepStart(p) => set!(p),
        MessagePart::StepFinish(p) => set!(p),
        MessagePart::Snapshot(p) => set!(p),
        MessagePart::Patch(p) => set!(p),
        MessagePart::Tool(p) => set!(p),
    }
}

/// The common fields of every timeline type.
fn timeline_common_mut(part: &mut TimelinePart) -> &mut TimelinePartCommon {
    match part {
        TimelinePart::ContextCompaction(p) => &mut p.common,
        TimelinePart::GoalVerification(p) => &mut p.common,
        TimelinePart::SessionFork(p) => &mut p.common,
        TimelinePart::ModelChange(p) => &mut p.common,
    }
}

/// `clonePartForFork`.
pub fn clone_part_for_fork(
    part: &MessagePart,
    options: &ClonePartForForkOptions<'_>,
) -> Result<MessagePart, RuntimeError> {
    let mut cloned = part.clone();
    set_part_identity(
        &mut cloned,
        options
            .next_part_id
            .map_or_else(|| create_part_id(None), str::to_string),
        &options.forked_session_id.to_string(),
        &options.next_message_id.to_string(),
    );
    let Some(message_id_map) = options.message_id_map else {
        return Ok(cloned);
    };
    let map_message = |id: &MessageId, field: &str| -> Result<MessageId, RuntimeError> {
        let mapped = message_id_map.get(id);
        if is_falsy(mapped) && options.strict_local_references {
            return Err(RuntimeError::new(format!(
                "Fork {field} is outside child transcript: {id}"
            )));
        }
        Ok(mapped.unwrap_or(id).clone())
    };
    let map_turn = |id: &str, field: &str| -> Result<String, RuntimeError> {
        let mapped = options.turn_id_map.and_then(|map| map.get(id));
        if is_falsy(mapped) && options.strict_local_references {
            return Err(RuntimeError::new(format!(
                "Fork {field} has no child-local identity: {id}"
            )));
        }
        Ok(mapped.map_or_else(|| id.to_string(), Clone::clone))
    };

    // Part-level embedded references are remapped (a parent id is never copied as it is).
    // Anchor-like references take part in the child's placement: a remappable one gets the local
    // id; one that cannot be remapped must be cleared and degraded to originAnchorMessageId (a
    // parent id is never a local anchor of the child).
    if let MessagePart::Timeline(timeline) = &mut cloned {
        let common = timeline_common_mut(timeline);
        if let Some(anchor_message_id) =
            common.anchor_message_id.clone().filter(|id| !id.is_empty())
        {
            match message_id_map
                .get(&anchor_message_id)
                .filter(|mapped| !mapped.is_empty())
            {
                Some(mapped) => common.anchor_message_id = Some(mapped.clone()),
                None if options.strict_local_references => {
                    return Err(RuntimeError::new(format!(
                        "Fork timeline anchorMessageId is outside child transcript: {anchor_message_id}"
                    )));
                }
                None => {
                    common.origin_anchor_message_id = common.anchor_message_id.take();
                }
            }
        }
        if let Some(anchor_turn_id) = common.anchor_turn_id.clone().filter(|id| !id.is_empty()) {
            if options
                .turn_id_map
                .is_some_and(|map| map.contains_key(&anchor_turn_id))
            {
                common.anchor_turn_id = Some(map_turn(&anchor_turn_id, "timeline anchorTurnId")?);
            } else if options.strict_local_references {
                return Err(RuntimeError::new(format!(
                    "Fork timeline anchorTurnId has no child-local identity: {anchor_turn_id}"
                )));
            } else {
                // A legacy workspace fork has no complete turn identity map; it can only degrade
                // explicitly to provenance.
                common.origin_anchor_turn_id = common.anchor_turn_id.take();
            }
        }
        match timeline {
            TimelinePart::ContextCompaction(compaction) => {
                if let Some(summary_message_id) = compaction
                    .fields
                    .summary_message_id
                    .clone()
                    .filter(|id| !id.is_empty())
                {
                    compaction.fields.summary_message_id = Some(map_message(
                        &summary_message_id,
                        "timeline summaryMessageId",
                    )?);
                }
            }
            TimelinePart::GoalVerification(verification) => {
                let target_id = options
                    .target_id_map
                    .and_then(|map| map.get(&verification.fields.target_id))
                    .cloned();
                let verification_id = options
                    .verification_id_map
                    .and_then(|map| map.get(&verification.fields.verification_id))
                    .cloned();
                if (is_falsy(target_id.as_ref()) || is_falsy(verification_id.as_ref()))
                    && options.strict_local_references
                {
                    return Err(RuntimeError::new(
                        "Fork goal verification timeline has no child-local identity",
                    ));
                }
                if let Some(target_id) = target_id {
                    verification.fields.target_id = target_id;
                }
                if let Some(verification_id) = verification_id {
                    verification.fields.verification_id = verification_id;
                }
            }
            TimelinePart::SessionFork(_) | TimelinePart::ModelChange(_) => {}
        }
    }
    // Compaction's inner references carry provider-context meaning (not UI placement): a
    // remappable one is replaced, otherwise the value is kept (existing meaning, no breaking
    // change).
    if let MessagePart::Compaction(compaction) = &mut cloned {
        if let Some(summary_message_id) = compaction
            .summary_message_id
            .clone()
            .filter(|id| !id.is_empty())
        {
            compaction.summary_message_id = Some(map_message(
                &summary_message_id,
                "compaction summaryMessageId",
            )?);
        }
        if let Some(tail_start_id) = compaction.tail_start_id.clone().filter(|id| !id.is_empty()) {
            compaction.tail_start_id =
                Some(map_message(&tail_start_id, "compaction tail_start_id")?);
        }
        if let Some(boundary) = &compaction.compact_boundary {
            let mut next = boundary.clone();
            if let Some(last_summarized_message_id) = boundary
                .last_summarized_message_id
                .as_ref()
                .filter(|id| !id.is_empty())
            {
                next.last_summarized_message_id = Some(map_message(
                    last_summarized_message_id,
                    "compact boundary lastSummarizedMessageId",
                )?);
            }
            next.summary_message_ids = boundary
                .summary_message_ids
                .iter()
                .map(|id| map_message(id, "compact boundary summaryMessageId"))
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(attachment_message_ids) = &boundary.attachment_message_ids {
                next.attachment_message_ids = Some(
                    attachment_message_ids
                        .iter()
                        .map(|id| map_message(id, "compact boundary attachmentMessageId"))
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            if let Some(hook_result_message_ids) = &boundary.hook_result_message_ids {
                next.hook_result_message_ids = Some(
                    hook_result_message_ids
                        .iter()
                        .map(|id| map_message(id, "compact boundary hookResultMessageId"))
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            if let Some(preserved_segment) = &boundary.preserved_segment {
                next.preserved_segment = Some(CompactPreservedSegment {
                    head_message_id: map_message(
                        &preserved_segment.head_message_id,
                        "compact preserved headMessageId",
                    )?,
                    anchor_message_id: map_message(
                        &preserved_segment.anchor_message_id,
                        "compact preserved anchorMessageId",
                    )?,
                    tail_message_id: map_message(
                        &preserved_segment.tail_message_id,
                        "compact preserved tailMessageId",
                    )?,
                });
            }
            if let Some(turn_id) = boundary.turn_id.as_ref().filter(|id| !id.is_empty()) {
                next.turn_id = Some(map_turn(turn_id, "compact boundary turnId")?);
            }
            compaction.compact_boundary = Some(next);
        }
    }
    if let MessagePart::Tool(tool) = &mut cloned {
        let call_id = options
            .tool_call_id_map
            .and_then(|map| map.get(&tool.call_id))
            .cloned();
        if is_falsy(call_id.as_ref()) && options.strict_local_references {
            return Err(RuntimeError::new(format!(
                "Fork tool call has no child-local identity: {}",
                tool.call_id
            )));
        }
        if let Some(call_id) = call_id {
            tool.call_id = call_id;
        }
        if let ToolState::Completed(state) = &mut tool.state
            && let Some(attachments) = &state.attachments
        {
            let attachments = attachments
                .iter()
                .map(|attachment| -> Result<FilePart, RuntimeError> {
                    let next_part_id = options
                        .part_id_map
                        .and_then(|map| map.get(&attachment.id))
                        .cloned();
                    if is_falsy(next_part_id.as_ref()) && options.strict_local_references {
                        return Err(RuntimeError::new(format!(
                            "Fork tool attachment has no child-local part identity: {}",
                            attachment.id
                        )));
                    }
                    let mut cloned_attachment = attachment.clone();
                    cloned_attachment.id = next_part_id.unwrap_or_else(|| create_part_id(None));
                    cloned_attachment.session_id = options.forked_session_id.to_string();
                    cloned_attachment.message_id = options.next_message_id.to_string();
                    Ok(cloned_attachment)
                })
                .collect::<Result<Vec<_>, _>>()?;
            state.attachments = Some(attachments);
        }
    }
    Ok(cloned)
}

#[cfg(test)]
mod tests {
    use zc_contracts::model::index::ModelInputMessage;

    use super::*;

    fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(from, to)| (from.to_string(), to.to_string()))
            .collect()
    }

    fn message(value: Value) -> MessageInfo {
        serde_json::from_value(value).expect("the probe's message parses")
    }

    fn part(value: Value) -> MessagePart {
        serde_json::from_value(value).expect("the probe's part parses")
    }

    fn printed<T: serde::Serialize>(value: &T) -> Value {
        serde_json::to_value(value).expect("the clone serializes")
    }

    #[test]
    fn steering_input_helpers_match_the_original() {
        assert_eq!(MAX_TURN_STEER_INPUT_BYTES, 200_000);
        let bytes = [("abc", 3), ("h\u{e9}", 3), ("\u{1F600}", 4), ("", 0)];
        for (value, expected) in bytes {
            assert_eq!(measure_utf8_bytes(value), expected);
        }
        let x200 = "x".repeat(200);
        let previews = [
            ("  a \n\t b  ".to_string(), "a b".to_string()),
            (x200.clone(), x200.clone()),
            ("x".repeat(201), format!("{x200}...")),
            ("\u{a0}a\u{3000}b\u{feff}".to_string(), "a b".to_string()),
            // The original cuts the emoji's surrogate pair and keeps the lone high half;
            // a Rust string holds U+FFFD in its place (zc_json::utf16::slice).
            (
                format!("{}\u{1F600}z", "y".repeat(199)),
                format!("{}\u{FFFD}...", "y".repeat(199)),
            ),
        ];
        for (value, expected) in previews {
            assert_eq!(preview_input(&value), expected);
        }
        let message = |role: &str| -> ModelInputMessage {
            serde_json::from_value(json!({"role": role, "content": "a"}))
                .expect("a minimal input message parses")
        };
        assert_eq!(
            find_latest_user_message_from_end(&[
                message("user"),
                message("assistant"),
                message("tool"),
            ]),
            Some(2)
        );
        assert_eq!(
            find_latest_user_message_from_end(&[message("assistant")]),
            None
        );
    }

    #[test]
    fn messages_fork_as_the_original() {
        let message_id_map = map(&[("msg_u1", "msg_c1"), ("msg_a1", "msg_c2")]);
        let turn_id_map = map(&[("turn_1", "turn_c1")]);
        let product_turn_id_map = map(&[("pt_1", "pt_c1")]);
        let target_id_map = map(&[("tgt_1", "tgt_c1")]);
        let verification_entry_id_map = map(&[("ve_1", "ve_c1")]);
        let options = CloneMessageForForkOptions {
            forked_session_id: "ses_child",
            message_id_map: &message_id_map,
            next_message_id: "msg_c9",
            turn_id_map: Some(&turn_id_map),
            product_turn_id_map: Some(&product_turn_id_map),
            target_id_map: Some(&target_id_map),
            verification_entry_id_map: Some(&verification_entry_id_map),
            strict_local_references: false,
        };
        let strict = CloneMessageForForkOptions {
            strict_local_references: true,
            ..options
        };

        let user = message(
            json!({"id":"msg_u1","sessionID":"ses_parent","role":"user","time":{"created":1},"agent":"build","anchor":{"turnId":"turn_1","productTurnId":"pt_1","orderedMessageIds":["msg_u1","msg_x"],"boundaryMessageId":"msg_u1","goalBoundary":{"kind":"snapshot","target":{"sessionID":"ses_parent","targetID":"tgt_1","objective":"o","summaryTitle":null,"status":"active","tokenBudget":null,"tokensUsed":1,"timeUsedSeconds":2,"activeInputId":"in_1","activeRunStartedAtMs":5,"activeRunLastSeenAtMs":6,"time":{"created":1,"updated":2}},"verificationEntryIds":["ve_1","ve_2"]}},"metadata":{"k":1}}),
        );
        assert_eq!(
            printed(&clone_message_for_fork(&user, &options).expect("a lenient fork succeeds")),
            json!({"id":"msg_c9","sessionID":"ses_child","role":"user","time":{"created":1},"agent":"build","anchor":{"turnId":"turn_c1","productTurnId":"pt_c1","orderedMessageIds":["msg_c1","msg_x"],"boundaryMessageId":"msg_c1","goalBoundary":{"kind":"snapshot","target":{"sessionID":"ses_child","targetID":"tgt_c1","objective":"o","summaryTitle":null,"status":"active","tokenBudget":null,"tokensUsed":1,"timeUsedSeconds":2,"activeInputId":null,"activeRunStartedAtMs":null,"activeRunLastSeenAtMs":null,"time":{"created":1,"updated":2}},"verificationEntryIds":["ve_c1","ve_2"]}},"metadata":{"k":1,"forkOrigin":{"sessionId":"ses_parent","messageId":"msg_u1"}}})
        );
        assert_eq!(
            clone_message_for_fork(&user, &strict)
                .expect_err("a strict fork rejects an unmapped verifier entry")
                .message(),
            "Fork goal verifier entry has no child-local identity: ve_2"
        );

        let assistant = message(
            json!({"id":"msg_a1","sessionID":"ses_parent","role":"assistant","time":{"created":2},"parentID":"msg_u1","mode":"build","agent":"build","path":{"cwd":"/w","root":"/w"},"cost":0,"tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}}),
        );
        assert_eq!(
            printed(&clone_message_for_fork(&assistant, &options).expect("a mapped parent forks")),
            json!({"id":"msg_c9","sessionID":"ses_child","role":"assistant","time":{"created":2},"parentID":"msg_c1","mode":"build","agent":"build","path":{"cwd":"/w","root":"/w"},"cost":0,"tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},"metadata":{"forkOrigin":{"sessionId":"ses_parent","messageId":"msg_a1"}}})
        );

        let orphan = message(
            json!({"id":"msg_a2","sessionID":"ses_parent","role":"assistant","time":{"created":2},"parentID":"msg_gone","mode":"build","agent":"build","path":{"cwd":"/w","root":"/w"},"cost":0,"tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}}),
        );
        assert_eq!(
            printed(
                &clone_message_for_fork(&orphan, &options)
                    .expect("a lenient fork keeps the parent")
            ),
            json!({"id":"msg_c9","sessionID":"ses_child","role":"assistant","time":{"created":2},"parentID":"msg_gone","mode":"build","agent":"build","path":{"cwd":"/w","root":"/w"},"cost":0,"tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},"metadata":{"forkOrigin":{"sessionId":"ses_parent","messageId":"msg_a2"}}})
        );
        assert_eq!(
            clone_message_for_fork(&orphan, &strict)
                .expect_err("a strict fork rejects an outside parent")
                .message(),
            "Fork assistant parent is outside child transcript: msg_gone"
        );
    }

    #[test]
    fn parts_fork_as_the_original() {
        let part_id_map = map(&[("prt_f1", "prt_cf1")]);
        let message_id_map = map(&[("msg_u1", "msg_c1"), ("msg_a1", "msg_c2")]);
        let turn_id_map = map(&[("turn_1", "turn_c1")]);
        let target_id_map = map(&[("tgt_1", "tgt_c1")]);
        let verification_id_map = map(&[("ver_1", "ver_c1")]);
        let tool_call_id_map = map(&[("call_1", "call_c1")]);
        let options = ClonePartForForkOptions {
            forked_session_id: "ses_child",
            next_message_id: "msg_c9",
            next_part_id: Some("prt_c1"),
            part_id_map: Some(&part_id_map),
            message_id_map: Some(&message_id_map),
            turn_id_map: Some(&turn_id_map),
            target_id_map: Some(&target_id_map),
            verification_id_map: Some(&verification_id_map),
            tool_call_id_map: Some(&tool_call_id_map),
            strict_local_references: false,
        };
        let strict = ClonePartForForkOptions {
            strict_local_references: true,
            ..options
        };
        let timeline = part(
            json!({"id":"prt_1","sessionID":"ses_parent","messageID":"msg_a1","type":"timeline","display":"separator","anchorMessageId":"msg_gone","anchorTurnId":"turn_x","timelineType":"context_compaction","operationId":"op_1","trigger":"manual","summaryMessageId":"msg_u1"}),
        );
        let goal_timeline = part(
            json!({"id":"prt_1","sessionID":"ses_parent","messageID":"msg_a1","type":"timeline","display":"worklog","anchorMessageId":"msg_u1","anchorTurnId":"turn_1","timelineType":"goal_verification","targetId":"tgt_1","verificationId":"ver_1"}),
        );
        let compaction = part(
            json!({"id":"prt_1","sessionID":"ses_parent","messageID":"msg_a1","type":"compaction","auto":true,"summaryMessageId":"msg_u1","tail_start_id":"msg_gone","compactBoundary":{"boundaryId":"b_1","trigger":"auto","preCompactTokenCount":10,"summarizedMessageCount":2,"lastSummarizedMessageId":"msg_a1","summaryMessageIds":["msg_u1","msg_gone"],"attachmentMessageIds":["msg_a1"],"hookResultMessageIds":["msg_x"],"preservedSegment":{"headMessageId":"msg_u1","anchorMessageId":"msg_a1","tailMessageId":"msg_q"},"traceId":"trace_1","turnId":"turn_1"}}),
        );
        let tool = part(
            json!({"id":"prt_1","sessionID":"ses_parent","messageID":"msg_a1","type":"tool","callID":"call_1","tool":"Read","state":{"status":"completed","input":{},"output":"o","title":"t","metadata":{},"time":{"start":1,"end":2},"attachments":[{"id":"prt_f1","sessionID":"ses_parent","messageID":"msg_a1","type":"file","mime":"image/png","url":"u"}]}}),
        );

        let goal_expected = json!({"id":"prt_c1","sessionID":"ses_child","messageID":"msg_c9","type":"timeline","display":"worklog","anchorMessageId":"msg_c1","anchorTurnId":"turn_c1","timelineType":"goal_verification","targetId":"tgt_c1","verificationId":"ver_c1"});
        let tool_expected = json!({"id":"prt_c1","sessionID":"ses_child","messageID":"msg_c9","type":"tool","callID":"call_c1","tool":"Read","state":{"status":"completed","input":{},"output":"o","title":"t","metadata":{},"time":{"start":1,"end":2},"attachments":[{"id":"prt_cf1","sessionID":"ses_child","messageID":"msg_c9","type":"file","mime":"image/png","url":"u"}]}});
        let lenient = [
            (
                &timeline,
                json!({"id":"prt_c1","sessionID":"ses_child","messageID":"msg_c9","type":"timeline","display":"separator","timelineType":"context_compaction","operationId":"op_1","trigger":"manual","summaryMessageId":"msg_c1","originAnchorMessageId":"msg_gone","originAnchorTurnId":"turn_x"}),
            ),
            (&goal_timeline, goal_expected.clone()),
            (
                &compaction,
                json!({"id":"prt_c1","sessionID":"ses_child","messageID":"msg_c9","type":"compaction","auto":true,"summaryMessageId":"msg_c1","tail_start_id":"msg_gone","compactBoundary":{"boundaryId":"b_1","trigger":"auto","preCompactTokenCount":10,"summarizedMessageCount":2,"lastSummarizedMessageId":"msg_c2","summaryMessageIds":["msg_c1","msg_gone"],"attachmentMessageIds":["msg_c2"],"hookResultMessageIds":["msg_x"],"preservedSegment":{"headMessageId":"msg_c1","anchorMessageId":"msg_c2","tailMessageId":"msg_q"},"traceId":"trace_1","turnId":"turn_c1"}}),
            ),
            (&tool, tool_expected.clone()),
        ];
        for (input, expected) in lenient {
            assert_eq!(
                printed(&clone_part_for_fork(input, &options).expect("a lenient fork succeeds")),
                expected
            );
        }

        let strict_ok = [(&goal_timeline, goal_expected), (&tool, tool_expected)];
        for (input, expected) in strict_ok {
            assert_eq!(
                printed(&clone_part_for_fork(input, &strict).expect("every id is mapped")),
                expected
            );
        }
        let strict_errors = [
            (
                &timeline,
                "Fork timeline anchorMessageId is outside child transcript: msg_gone",
            ),
            (
                &compaction,
                "Fork compaction tail_start_id is outside child transcript: msg_gone",
            ),
        ];
        for (input, expected) in strict_errors {
            assert_eq!(
                clone_part_for_fork(input, &strict)
                    .expect_err("a strict fork rejects an outside reference")
                    .message(),
                expected
            );
        }

        let without_map = ClonePartForForkOptions {
            forked_session_id: "ses_child",
            next_message_id: "msg_c9",
            next_part_id: Some("prt_c1"),
            part_id_map: None,
            message_id_map: None,
            turn_id_map: None,
            target_id_map: None,
            verification_id_map: None,
            tool_call_id_map: None,
            strict_local_references: false,
        };
        assert_eq!(
            printed(
                &clone_part_for_fork(&timeline, &without_map).expect("no map only re-identifies")
            ),
            json!({"id":"prt_c1","sessionID":"ses_child","messageID":"msg_c9","type":"timeline","display":"separator","anchorMessageId":"msg_gone","anchorTurnId":"turn_x","timelineType":"context_compaction","operationId":"op_1","trigger":"manual","summaryMessageId":"msg_u1"})
        );
    }
}
