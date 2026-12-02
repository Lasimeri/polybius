//! Port of `apps/zcode-cli/packages/core/src/agent/compact-session.ts` (87 lines): the active
//! messages of a session after a compaction boundary, with the preserved segment put back.
//!
//! WAITS ON: `invalidate_runtime_token_usage` of agent/message_history.rs (lane t5), which waits
//! on `SystemReminderSource`, `SYSTEM_REMINDER_SOURCES` (system_reminder/source.rs, lane t3) and
//! `build_prompt_attachment_reminder_bodies`, `PromptAttachmentReminderInput`
//! (system_reminder/prompt_attachment.rs, lane t3). Written, not compiled.
//!
//! Mapping: `boundaryIndex` is a `usize`; the original's non-null assertion on
//! `messages[boundaryIndex]` is an `expect` naming the caller's invariant.

#[cfg(any())]
mod unverified {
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
        let Some(preserved_segment) =
            boundary.and_then(|boundary| boundary.preserved_segment.as_ref())
        else {
            return active_messages;
        };
        if preserved_messages.is_empty() {
            return active_messages;
        }

        let anchor_index = active_messages.iter().position(|message| {
            Some(message.info.id()) == preserved_segment.anchor_message_id.as_ref()
        });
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
        let Some(segment) = boundary.and_then(|boundary| boundary.preserved_segment.as_ref())
        else {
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
        if let MessageInfo::Assistant(info) = &message.info {
            if info.error.is_some() {
                return false;
            }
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
}
