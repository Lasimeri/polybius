//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/compact-preservation.ts`: which
//! saved messages a compaction keeps verbatim (the segment the boundary names) and how many.
//!
//! Differences: `selectPersistedCompactTail` reads the session store itself; here the caller
//! passes the active branch's messages (`activeSessionMessages` filtered by
//! `isCompactPreservableSessionMessage`) as [`PreservableMessage`]s, because the session store
//! of the port's screen is its own (polybius `chat_store`). `SYSTEM_REMINDER_PERSISTED_SOURCES`
//! (system-reminder/source.ts, not ported) is copied here.

use zc_contracts::compact::index::CompactPreservedSegment;

use super::compact_selection::CompactRuntimeEntry;
use crate::compact::rounds::group_by_assistant_started_rounds;

/// `SYSTEM_REMINDER_PERSISTED_SOURCES` (system-reminder/source.ts): the reminders that are
/// saved as messages.
pub const SYSTEM_REMINDER_PERSISTED_SOURCES: &[&str] = &[
    "tool_search_announcement",
    "agent_listing_delta",
    "todo_reminder",
    "task_status",
    "tool_result_warning",
    "resume_referenced_session_context",
    "plan_file_reference",
    "resume_goal_state",
    "goal_state_change",
    "plugin_reference",
    "bot_topic_context",
    "target_continuation",
    "goal_completion_verification",
    "rewind_notice",
    "conversation_fork",
    "selection_side_chat",
    "queued_system_notification",
    "shell_environment_change",
];

/// A saved message of the active branch that a compaction may keep: its id and role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreservableMessage {
    /// The message id.
    pub id: String,
    /// `user` or `assistant`.
    pub role: String,
}

/// What [`select_persisted_compact_tail`] answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PersistedCompactTail {
    /// The kept segment, anchored at the summary message.
    pub preserved_segment: Option<CompactPreservedSegment>,
    /// How many saved messages it holds.
    pub kept_message_count: i64,
}

/// `selectPersistedCompactTail`: the last `groups_preserved` assistant-started rounds of the
/// saved messages. The runtime's and the database's message counts differ (attachments,
/// synthetic messages), so the same round grouping is applied to the saved messages.
pub fn select_persisted_compact_tail(
    active_preservable: &[PreservableMessage],
    summary_message_id: &str,
    groups_preserved: usize,
) -> PersistedCompactTail {
    if groups_preserved == 0 {
        return PersistedCompactTail::default();
    }
    let groups =
        group_by_assistant_started_rounds(active_preservable, |m| Some(m.role.as_str()), None);
    let kept: Vec<PreservableMessage> = groups[groups.len().saturating_sub(groups_preserved)..]
        .iter()
        .flatten()
        .cloned()
        .collect();
    let (Some(head), Some(tail)) = (kept.first(), kept.last()) else {
        return PersistedCompactTail::default();
    };
    PersistedCompactTail {
        preserved_segment: Some(CompactPreservedSegment {
            head_message_id: head.id.clone(),
            anchor_message_id: summary_message_id.to_string(),
            tail_message_id: tail.id.clone(),
        }),
        kept_message_count: kept.len() as i64,
    }
}

/// `countCompactPreservedRuntimeMessages`: without a session store, only a count: the kept
/// attachments of a persisted source and the kept user and assistant messages that are not
/// query scoped. Not for choosing the saved segment.
pub fn count_compact_preserved_runtime_messages<E: CompactRuntimeEntry>(entries: &[E]) -> usize {
    entries
        .iter()
        .filter(|entry| {
            if entry.is_attachment() {
                return entry
                    .attachment_source()
                    .is_some_and(|source| SYSTEM_REMINDER_PERSISTED_SOURCES.contains(&source));
            }
            !entry.is_query_scoped() && matches!(entry.compact_role(), "assistant" | "user")
        })
        .count()
}

/// `selectPersistedCompactTail({ sessionStore, sessionId, summaryMessageId, groupsPreserved })`
/// as the runtime calls it: the active branch read from the session store (with the session's
/// rewind state), filtered by `isCompactPreservableSessionMessage`, then the core above.
pub mod on_runtime {
    use zc_contracts::interfaces::session_store_port::SessionStorePort;
    use zc_contracts::interfaces::shared::{MessageId, SessionId};

    use super::{PersistedCompactTail, PreservableMessage};
    use crate::agent::compact_session::is_compact_preservable_session_message;
    use crate::agent::session_history_hydrator::{
        ActiveSessionMessagesOptions, active_session_messages,
    };
    use crate::runtime::types::RuntimeError;

    /// `selectPersistedCompactTail(input)`.
    pub fn select_persisted_compact_tail(
        session_store: &dyn SessionStorePort,
        session_id: &SessionId,
        groups_preserved: usize,
        summary_message_id: &MessageId,
    ) -> Result<PersistedCompactTail, RuntimeError> {
        if groups_preserved == 0 {
            return Ok(PersistedCompactTail::default());
        }
        let messages = session_store.messages(session_id)?;
        let session = session_store.get_session(session_id)?;
        let revert = session.as_ref().and_then(|session| session.revert.as_ref());
        let active: Vec<PreservableMessage> = active_session_messages(
            &messages,
            &ActiveSessionMessagesOptions {
                branch_cut_after_message_id: revert
                    .and_then(|revert| revert.branch_cut_after_message_id.clone()),
                include_compact_preserved_segment: None,
                rewind_created_message_id: revert
                    .and_then(|revert| revert.created_message_id.clone()),
                rewind_kept_message_ids: revert.and_then(|revert| revert.kept_message_ids.clone()),
                rewind_target_message_id: revert
                    .and_then(|revert| revert.target_message_id.clone()),
            },
        )
        .iter()
        .filter(|message| is_compact_preservable_session_message(message))
        .map(|message| PreservableMessage {
            id: message.info.id().as_str().to_string(),
            role: message.info.role().to_string(),
        })
        .collect();
        Ok(super::select_persisted_compact_tail(
            &active,
            summary_message_id.as_str(),
            groups_preserved,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::compact_selection::tests::{entry, probe_entries};
    use super::*;

    fn message(id: &str, role: &str) -> PreservableMessage {
        PreservableMessage {
            id: id.to_string(),
            role: role.to_string(),
        }
    }

    #[test]
    fn the_tail_is_the_last_rounds() {
        let saved = [
            message("m1", "user"),
            message("m2", "assistant"),
            message("m3", "user"),
            message("m4", "assistant"),
            message("m5", "user"),
        ];
        assert_eq!(
            select_persisted_compact_tail(&saved, "sum", 0),
            PersistedCompactTail::default()
        );
        let one = select_persisted_compact_tail(&saved, "sum", 1);
        assert_eq!(one.kept_message_count, 2);
        let segment = one.preserved_segment.expect("a kept round");
        assert_eq!(
            (
                segment.head_message_id.as_str(),
                segment.anchor_message_id.as_str(),
                segment.tail_message_id.as_str()
            ),
            ("m4", "sum", "m5")
        );
        let all = select_persisted_compact_tail(&saved, "sum", 9);
        assert_eq!(all.kept_message_count, 5);
        assert_eq!(
            select_persisted_compact_tail(&[], "sum", 1),
            PersistedCompactTail::default()
        );
    }

    #[test]
    fn the_count_takes_user_and_assistant_messages() {
        let entries = probe_entries();
        assert_eq!(count_compact_preserved_runtime_messages(&entries[9..]), 2);
        assert_eq!(count_compact_preserved_runtime_messages(&entries[3..5]), 1);
        assert_eq!(
            count_compact_preserved_runtime_messages(&[entry("system", "s")]),
            0
        );
    }
}
