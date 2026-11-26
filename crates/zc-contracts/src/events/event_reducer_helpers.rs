//! Port of `apps/zcode-cli/packages/contracts/src/events/event-reducer-helpers.ts`: the focused
//! projection transforms the event reducer delegates to.
//!
//! Differences from the TypeScript (lanes/q3/API.md, "event reducer"):
//! - `initialSessionProjection` is a function of the session id and the creation time; the TS
//!   object has no `id` and reads `new Date()` once at module load.
//! - Payloads are JSON values, never in-memory objects, so a spread `{...item, ...next}` keeps
//!   every field `next` leaves absent. In TS a live payload built with explicit `undefined` keys
//!   would clear them; a payload read back from the event log behaves as here.
//! - `applyCompactBoundary` returns the zod 3 parse failure the TS throws.

use serde_json::Value;

use crate::compact::index::{CompactProjectionInfo, parse_compact_boundary_payload};
use crate::errors::index::ContractsError;
use crate::events::session_events::{
    BackgroundTaskCompletedPayload, BackgroundTaskPayloadBase, BackgroundTaskStartedPayload,
    BackgroundTaskUpdatedPayload,
};
use crate::events::stream_recovery_events::{
    StreamRecoveryAnchorPayload, StreamRecoveryAnchorProjectionInfo, StreamingToolLedgerPayload,
    StreamingToolLedgerProjectionInfo,
};
use crate::interfaces::session_port::{
    BackgroundTaskInfo, CollaborationMode, SessionProjection, SessionStatus,
};
use crate::interfaces::shared::SessionId;

/// The context window of a projection before `session_created` (`initialSessionProjection`).
pub const INITIAL_CONTEXT_WINDOW: i64 = 200_000;

/// The empty projection of session `id`, created and updated at `now_ms`
/// (`initialSessionProjection` plus the `id` the reducer adds).
pub fn initial_session_projection(id: SessionId, now_ms: i64) -> SessionProjection {
    SessionProjection {
        id,
        created_at: now_ms,
        updated_at: now_ms,
        mode: CollaborationMode::Build,
        plan_enabled: None,
        status: SessionStatus::Idle,
        turn_count: 0,
        total_token_count: 0,
        context_used: 0,
        context_window: INITIAL_CONTEXT_WINDOW,
        pending_permissions: Vec::new(),
        pending_steer_inputs: Vec::new(),
        active_tool_calls: Vec::new(),
        streaming_tool_ledger: Vec::new(),
        background_tasks: Vec::new(),
        current_turn_id: None,
        last_error: None,
        last_compact: None,
        last_checkpoint: None,
        last_stream_recovery_anchor: None,
        last_rewind: None,
        target: zc_json::Maybe::Absent,
        target_completion_verifications: Vec::new(),
        target_completion_verification_timeline: Vec::new(),
    }
}

/// `applyStreamingToolLedgerUpdate`: replaces the entry of the same attempt and tool call
/// (fields the payload leaves absent keep their value) or appends a new one.
pub fn apply_streaming_tool_ledger_update(
    mut projection: SessionProjection,
    payload: &StreamingToolLedgerPayload,
    timestamp: i64,
) -> SessionProjection {
    let matches = |item: &StreamingToolLedgerProjectionInfo| {
        item.attempt_id == payload.attempt_id && item.tool_call_id == payload.tool_call_id
    };
    if projection.streaming_tool_ledger.iter().any(matches) {
        for item in projection.streaming_tool_ledger.iter_mut() {
            if matches(item) {
                *item = merge_ledger_entry(item, payload, timestamp);
            }
        }
    } else {
        projection
            .streaming_tool_ledger
            .push(ledger_entry_from_payload(payload, timestamp));
    }
    projection.updated_at = timestamp;
    projection
}

/// `{ ...payload, updatedAt: timestamp }`.
fn ledger_entry_from_payload(
    payload: &StreamingToolLedgerPayload,
    timestamp: i64,
) -> StreamingToolLedgerProjectionInfo {
    StreamingToolLedgerProjectionInfo {
        attempt_id: payload.attempt_id.clone(),
        assistant_message_id: payload.assistant_message_id.clone(),
        tool_call_id: payload.tool_call_id.clone(),
        tool_name: payload.tool_name.clone(),
        status: payload.status,
        execution_timing: payload.execution_timing,
        input: payload.input.clone(),
        read_only: payload.read_only,
        destructive: payload.destructive,
        concurrent_safe: payload.concurrent_safe,
        side_effect_scope: payload.side_effect_scope,
        started_at: payload.started_at,
        committed_at: payload.committed_at,
        result_part_id: payload.result_part_id.clone(),
        recovery_anchor_id: payload.recovery_anchor_id.clone(),
        blocked_reason: payload.blocked_reason.clone(),
        updated_at: timestamp,
    }
}

/// `{ ...item, ...payload, updatedAt: timestamp }` over JSON payloads.
fn merge_ledger_entry(
    item: &StreamingToolLedgerProjectionInfo,
    payload: &StreamingToolLedgerPayload,
    timestamp: i64,
) -> StreamingToolLedgerProjectionInfo {
    let mut next = ledger_entry_from_payload(payload, timestamp);
    next.input = next.input.or_else(|| item.input.clone());
    next.read_only = next.read_only.or(item.read_only);
    next.destructive = next.destructive.or(item.destructive);
    next.concurrent_safe = next.concurrent_safe.or(item.concurrent_safe);
    next.side_effect_scope = next.side_effect_scope.or(item.side_effect_scope);
    next.started_at = next.started_at.or(item.started_at);
    next.committed_at = next.committed_at.or(item.committed_at);
    next.result_part_id = next.result_part_id.or_else(|| item.result_part_id.clone());
    next.recovery_anchor_id = next
        .recovery_anchor_id
        .or_else(|| item.recovery_anchor_id.clone());
    next.blocked_reason = next.blocked_reason.or_else(|| item.blocked_reason.clone());
    next
}

/// `applyStreamRecoveryAnchorCreated`: the anchor becomes the last recovery anchor.
pub fn apply_stream_recovery_anchor_created(
    mut projection: SessionProjection,
    payload: &StreamRecoveryAnchorPayload,
    timestamp: i64,
) -> SessionProjection {
    projection.last_stream_recovery_anchor = Some(StreamRecoveryAnchorProjectionInfo {
        anchor_id: payload.anchor_id.clone(),
        attempt_id: payload.attempt_id.clone(),
        kind: payload.kind,
        assistant_message_id: payload.assistant_message_id.clone(),
        tool_call_id: payload.tool_call_id.clone(),
        tool_name: payload.tool_name.clone(),
        result_part_id: payload.result_part_id.clone(),
        committed_tool_call_ids: payload.committed_tool_call_ids.clone(),
        committed_at: payload.committed_at,
        updated_at: timestamp,
    });
    projection.updated_at = timestamp;
    projection
}

/// `applyCompactBoundary`: parses `payload` as a compact boundary (zod 3; the TS throws on
/// failure) and records it as the last compaction. The context in use becomes the true
/// post-compaction count, else the post-compaction count, else stays.
pub fn apply_compact_boundary(
    mut projection: SessionProjection,
    payload: &Value,
    timestamp: i64,
) -> Result<SessionProjection, ContractsError> {
    let boundary = parse_compact_boundary_payload(payload)?;
    projection.context_used = boundary
        .true_post_compact_token_count
        .or(boundary.post_compact_token_count)
        .unwrap_or(projection.context_used);
    projection.last_compact = Some(CompactProjectionInfo {
        boundary_id: boundary.boundary_id,
        trigger: boundary.trigger,
        phase: boundary.phase,
        compact_reason: boundary.compact_reason,
        compacted_at: timestamp,
        pre_compact_token_count: boundary.pre_compact_token_count,
        post_compact_token_count: boundary.post_compact_token_count,
        true_post_compact_token_count: boundary.true_post_compact_token_count,
        summarized_message_count: boundary.summarized_message_count,
        kept_message_count: boundary.kept_message_count,
        will_retrigger_next_turn: boundary.will_retrigger_next_turn,
    });
    projection.updated_at = timestamp;
    Ok(projection)
}

/// `positiveInteger(value)`: a finite JSON number truncated toward zero, if that is above zero.
/// The result is a JS number, so it stays `f64`.
pub fn positive_integer(value: &Value) -> Option<f64> {
    let number = value.as_f64().filter(|number| number.is_finite())?;
    let integer = number.trunc();
    (integer > 0.0).then_some(integer)
}

/// The projected task of a payload, every field copied (`completedAt` included).
fn task_info_from_payload(payload: &BackgroundTaskPayloadBase) -> BackgroundTaskInfo {
    BackgroundTaskInfo {
        task_id: payload.task_id.clone(),
        tool_call_id: payload.tool_call_id.clone(),
        tool_name: payload.tool_name.clone(),
        task_kind: payload.task_kind,
        child_session_id: payload.child_session_id.clone(),
        blocked: payload.blocked,
        blocked_reason: payload.blocked_reason.clone(),
        cancellable: payload.cancellable,
        cancel_requested_at: payload.cancel_requested_at,
        command: payload.command.clone(),
        description: payload.description.clone(),
        status: payload.status,
        pid: payload.pid,
        started_at: payload.started_at,
        completed_at: payload.completed_at,
        output_path: payload.output_path.clone(),
        stderr_persisted_output_path: payload.stderr_persisted_output_path.clone(),
        stdout_persisted_output_path: payload.stdout_persisted_output_path.clone(),
        output_bytes: payload.output_bytes,
        output_truncated: payload.output_truncated,
        output_tail: payload.output_tail.clone(),
        stderr_bytes: payload.stderr_bytes,
        stderr_tail: payload.stderr_tail.clone(),
        stdout_bytes: payload.stdout_bytes,
        stdout_tail: payload.stdout_tail.clone(),
        terminal_id: payload.terminal_id.clone(),
    }
}

/// `applyBackgroundTaskStarted`: drops any task of the same id and appends the started one.
/// `completedAt` is not copied; `startedAt` defaults to the event time.
pub fn apply_background_task_started(
    mut projection: SessionProjection,
    payload: &BackgroundTaskStartedPayload,
    timestamp: i64,
) -> SessionProjection {
    projection
        .background_tasks
        .retain(|task| task.task_id != payload.task_id);
    let mut task = task_info_from_payload(payload);
    task.completed_at = None;
    task.started_at = payload.started_at.or(Some(timestamp));
    projection.background_tasks.push(task);
    projection.updated_at = timestamp;
    projection
}

/// `applyBackgroundTaskUpdated`: merges the payload's defined fields into the task of the same
/// id; an unknown id changes nothing but `updatedAt`.
pub fn apply_background_task_updated(
    mut projection: SessionProjection,
    payload: &BackgroundTaskUpdatedPayload,
    timestamp: i64,
) -> SessionProjection {
    let next = task_info_from_payload(payload);
    for task in projection.background_tasks.iter_mut() {
        if task.task_id == payload.task_id {
            *task = merge_background_task(task, &next);
        }
    }
    projection.updated_at = timestamp;
    projection
}

/// `applyBackgroundTaskCompleted`: merges the completed task (`completedAt` defaulting to the
/// event time) into the task of the same id, or appends it.
pub fn apply_background_task_completed(
    mut projection: SessionProjection,
    payload: &BackgroundTaskCompletedPayload,
    timestamp: i64,
) -> SessionProjection {
    let mut next = task_info_from_payload(payload);
    next.completed_at = payload.completed_at.or(Some(timestamp));
    if projection
        .background_tasks
        .iter()
        .any(|task| task.task_id == payload.task_id)
    {
        for task in projection.background_tasks.iter_mut() {
            if task.task_id == payload.task_id {
                *task = merge_background_task(task, &next);
            }
        }
    } else {
        projection.background_tasks.push(next);
    }
    projection.updated_at = timestamp;
    projection
}

/// `mergeBackgroundTask`: `{ ...current, ...next without its undefined fields }`.
fn merge_background_task(
    current: &BackgroundTaskInfo,
    next: &BackgroundTaskInfo,
) -> BackgroundTaskInfo {
    fn pick<T: Clone>(next: &Option<T>, current: &Option<T>) -> Option<T> {
        next.as_ref().or(current.as_ref()).cloned()
    }
    BackgroundTaskInfo {
        task_id: next.task_id.clone(),
        tool_call_id: pick(&next.tool_call_id, &current.tool_call_id),
        tool_name: pick(&next.tool_name, &current.tool_name),
        task_kind: pick(&next.task_kind, &current.task_kind),
        child_session_id: pick(&next.child_session_id, &current.child_session_id),
        blocked: pick(&next.blocked, &current.blocked),
        blocked_reason: pick(&next.blocked_reason, &current.blocked_reason),
        cancellable: pick(&next.cancellable, &current.cancellable),
        cancel_requested_at: pick(&next.cancel_requested_at, &current.cancel_requested_at),
        command: pick(&next.command, &current.command),
        description: pick(&next.description, &current.description),
        status: next.status,
        pid: pick(&next.pid, &current.pid),
        started_at: pick(&next.started_at, &current.started_at),
        completed_at: pick(&next.completed_at, &current.completed_at),
        output_path: pick(&next.output_path, &current.output_path),
        stderr_persisted_output_path: pick(
            &next.stderr_persisted_output_path,
            &current.stderr_persisted_output_path,
        ),
        stdout_persisted_output_path: pick(
            &next.stdout_persisted_output_path,
            &current.stdout_persisted_output_path,
        ),
        output_bytes: pick(&next.output_bytes, &current.output_bytes),
        output_truncated: pick(&next.output_truncated, &current.output_truncated),
        output_tail: pick(&next.output_tail, &current.output_tail),
        stderr_bytes: pick(&next.stderr_bytes, &current.stderr_bytes),
        stderr_tail: pick(&next.stderr_tail, &current.stderr_tail),
        stdout_bytes: pick(&next.stdout_bytes, &current.stdout_bytes),
        stdout_tail: pick(&next.stdout_tail, &current.stdout_tail),
        terminal_id: pick(&next.terminal_id, &current.terminal_id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interfaces::session_port::BackgroundTaskInfoStatus;
    use serde_json::json;

    fn projection() -> SessionProjection {
        initial_session_projection("s1".to_string(), 1_000)
    }

    fn task_payload(value: Value) -> BackgroundTaskPayloadBase {
        serde_json::from_value(value).expect("background task payload")
    }

    #[test]
    fn positive_integer_truncates_and_rejects() {
        assert_eq!(positive_integer(&json!(3.9)), Some(3.0));
        assert_eq!(positive_integer(&json!(0.5)), None);
        assert_eq!(positive_integer(&json!(-2)), None);
        assert_eq!(positive_integer(&json!("4")), None);
        assert_eq!(positive_integer(&Value::Null), None);
    }

    #[test]
    fn background_task_lifecycle_merges_defined_fields() {
        let started = task_payload(json!({
            "taskId": "t1", "status": "running", "command": "sleep 1", "pid": 7,
            "completedAt": "2026-01-01T00:00:00.000Z"
        }));
        let p = apply_background_task_started(projection(), &started, 2_000);
        assert_eq!(p.background_tasks.len(), 1);
        assert_eq!(p.background_tasks[0].started_at, Some(2_000));
        assert_eq!(p.background_tasks[0].completed_at, None);

        let updated = task_payload(json!({"taskId": "t1", "status": "running", "outputTail": "x"}));
        let p = apply_background_task_updated(p, &updated, 3_000);
        assert_eq!(p.background_tasks[0].command.as_deref(), Some("sleep 1"));
        assert_eq!(p.background_tasks[0].output_tail.as_deref(), Some("x"));
        assert_eq!(p.updated_at, 3_000);

        let completed = task_payload(json!({"taskId": "t1", "status": "completed"}));
        let p = apply_background_task_completed(p, &completed, 4_000);
        let task = &p.background_tasks[0];
        assert_eq!(task.status, BackgroundTaskInfoStatus::Completed);
        assert_eq!(task.completed_at, Some(4_000));
        assert_eq!(task.started_at, Some(2_000));
        assert_eq!(task.pid, Some(7));

        let other = task_payload(json!({"taskId": "t2", "status": "failed"}));
        let p = apply_background_task_completed(p, &other, 5_000);
        assert_eq!(p.background_tasks.len(), 2);
        assert_eq!(p.background_tasks[1].completed_at, Some(5_000));
    }

    #[test]
    fn ledger_update_keeps_absent_fields() {
        let first: StreamingToolLedgerPayload = serde_json::from_value(json!({
            "attemptId": "a", "assistantMessageId": "m", "toolCallId": "c", "toolName": "Read",
            "status": "tool_started", "executionTiming": "during_stream",
            "startedAt": "2026-01-01T00:00:00.000Z"
        }))
        .expect("ledger payload");
        let p = apply_streaming_tool_ledger_update(projection(), &first, 2_000);
        let mut second = first.clone();
        second.started_at = None;
        second.recovery_anchor_id = Some("r".to_string());
        let p = apply_streaming_tool_ledger_update(p, &second, 3_000);
        assert_eq!(p.streaming_tool_ledger.len(), 1);
        let entry = &p.streaming_tool_ledger[0];
        assert_eq!(entry.started_at, first.started_at);
        assert_eq!(entry.recovery_anchor_id.as_deref(), Some("r"));
        assert_eq!(entry.updated_at, 3_000);
    }

    #[test]
    fn compact_boundary_rejects_bad_payload() {
        assert!(apply_compact_boundary(projection(), &json!({}), 2_000).is_err());
    }
}
