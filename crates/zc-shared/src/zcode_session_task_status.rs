//! Port of `packages/shared/src/zcode-session-task-status.ts`: the task status derived from a
//! session snapshot.
//!
//! Compatibility surface of the old protocol (transition period): one export left,
//! deriveZCodeTaskStatusFromSessionSnapshot. Consumers: zcodeTaskServiceAdapter /
//! zcodeTaskIndexSyncer / zcodeSessionProjection (the old projection stack).

use crate::zcode_protocol::index::{ZCodeActiveToolCallStatus, ZCodeSessionStateSnapshot};
use crate::zcode_protocol_legacy_types::{ZCodeMessageInfo, ZCodeSessionStatus};
use crate::zcode_session_visible_content::{
    ZCodeUserVisibleMessagesOptions, get_zcode_user_visible_messages,
};
use crate::zcode_task_types_core::ZCodeTaskPersistStatus;

/// `ZCodeTaskMeta["status"]`.
type ZCodeTaskStatus = Option<ZCodeTaskPersistStatus>;

fn status_from_zcode_session(status: ZCodeSessionStatus) -> ZCodeTaskStatus {
    match status {
        ZCodeSessionStatus::Running | ZCodeSessionStatus::Waiting | ZCodeSessionStatus::Paused => {
            Some(ZCodeTaskPersistStatus::Running)
        }
        ZCodeSessionStatus::Error => Some(ZCodeTaskPersistStatus::Error),
        ZCodeSessionStatus::Completed => Some(ZCodeTaskPersistStatus::Completed),
        ZCodeSessionStatus::Idle => None,
    }
}

fn has_blocking_active_snapshot_runtime(snapshot: &ZCodeSessionStateSnapshot) -> bool {
    let has_active_turn_id = snapshot
        .runtime
        .active_turn_id
        .as_deref()
        .is_some_and(|id| !id.is_empty());
    if has_active_turn_id || snapshot.runtime.active_turn_kind.is_some() {
        return true;
    }
    // projection.currentTurnId is the boundary of the last projected turn and stays after
    // completion; only the runtime active fields, permissions or tool calls prove that a real
    // blocking run is still going on.
    if !snapshot.projection.pending_permissions.is_empty() {
        return true;
    }
    snapshot
        .projection
        .active_tool_calls
        .iter()
        .any(|tool_call| {
            matches!(
                tool_call.status,
                ZCodeActiveToolCallStatus::Pending | ZCodeActiveToolCallStatus::Running
            )
        })
}

fn has_active_snapshot_runtime(snapshot: &ZCodeSessionStateSnapshot) -> bool {
    has_blocking_active_snapshot_runtime(snapshot)
}

fn is_tool_call_continuation_finish(finish: Option<&str>) -> bool {
    finish.is_some_and(|finish| {
        finish
            .trim_matches(zc_json::number::is_js_whitespace)
            .to_lowercase()
            .replace('_', "-")
            == "tool-calls"
    })
}

fn has_completed_visible_assistant_turn(snapshot: &ZCodeSessionStateSnapshot) -> bool {
    let visible_messages = get_zcode_user_visible_messages(
        &snapshot.messages,
        ZCodeUserVisibleMessagesOptions {
            target: snapshot.projection.target.value_ref(),
        },
    );
    let Some(latest_visible_message) = visible_messages.last() else {
        return false;
    };
    let ZCodeMessageInfo::Assistant(info) = &latest_visible_message.info else {
        return false;
    };
    if is_tool_call_continuation_finish(info.finish.as_deref()) {
        return false;
    }
    info.time.completed.is_some()
}

/// `deriveZCodeTaskStatusFromSessionSnapshot`.
pub fn derive_zcode_task_status_from_session_snapshot(
    snapshot: &ZCodeSessionStateSnapshot,
) -> Option<ZCodeTaskPersistStatus> {
    if snapshot.projection.last_error.is_some() {
        return Some(ZCodeTaskPersistStatus::Error);
    }

    let status = status_from_zcode_session(snapshot.session.status);
    if matches!(
        status,
        Some(ZCodeTaskPersistStatus::Error | ZCodeTaskPersistStatus::Completed)
    ) {
        return status;
    }
    if has_completed_visible_assistant_turn(snapshot)
        && !has_blocking_active_snapshot_runtime(snapshot)
    {
        // session/read of desktop continuous depends on the runtime projection. The old
        // projection could replay only up to the model_streaming finish and miss turn_complete,
        // leaving currentTurnId behind briefly or for long. The persisted assistant already has
        // its completed time then, more authoritative than a stale currentTurnId.
        return Some(ZCodeTaskPersistStatus::Completed);
    }
    if has_active_snapshot_runtime(snapshot) {
        return status.or(Some(ZCodeTaskPersistStatus::Running));
    }
    status
}
