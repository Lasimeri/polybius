//! Port of `packages/shared/src/task-realtime.ts`: the task realtime contract types.
//!
//! Compatibility surface of the old protocol (transition period): the 18 remaining exports are
//! the interface types of realtime events / leases / owner commands. Consumers: desktop
//! taskRealtimeBus / taskRealtimeBridge, services sessionRealtimePort, shared channels.ts (the old
//! host channel table). The run-time zod schemas and resolveWorkspaceKey moved to
//! task-realtime-core.ts (the surviving surface); the basic transport types (TaskRealtimeReason /
//! TaskStreamMirrorOp / TaskStreamWatermark and so on) moved to zcode-task-types-core.ts. This
//! file lives as long as the old realtime bus group.
//!
//! Differences from the TypeScript:
//! - Interface inheritance is spelled out field by field in each struct, in the key order of the
//!   run-time schemas of task-realtime-core.ts.
//! - The intersections `TaskOwnerCommandDelivery` and `TaskRealtimeDeliveredEvent` flatten the
//!   inner union; `TaskOwnerCommandRequest` is internally tagged by `type` with a flattened
//!   [`TaskOwnerCommandTarget`].
//! - The unions discriminated by a boolean (`TaskRunLeaseResult` by `acquired`,
//!   `TaskOwnerCommandResult` by `success`) are one struct each with the member-specific fields
//!   optional.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::zcode_protocol_legacy_types::ZCodePermissionResponse;
use crate::zcode_protocol_v4::workspace_hook_review::WorkspaceHookReviewDecision;
use crate::zcode_task_types_core::{
    TaskRealtimeReason, TaskStreamMirrorBatchType, TaskStreamMirrorOp,
    TaskStreamMirrorStreamEventOp, TaskStreamMirrorUserMessageOp, TaskStreamWatermark, TraceId,
    ZCodeTaskClientMode, ZCodeTaskMeta, ZCodeTaskRuntimeCommand, literal_tag, tagged_union,
};

/// The common envelope of realtime events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRealtimeEnvelope {
    /// The event id.
    pub event_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The workspace key.
    pub workspace_key: String,
    /// The trace.
    pub trace_id: TraceId,
    /// When it was created.
    pub created_at: i64,
}

/// The envelope of an invalidation event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRealtimeInvalidationBaseEvent {
    /// The envelope.
    #[serde(flatten)]
    pub envelope: TaskRealtimeEnvelope,
    /// Why.
    pub reason: TaskRealtimeReason,
    /// The stream watermark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_watermark: Option<TaskStreamWatermark>,
}

literal_tag!(
    /// `type: "task_snapshot_invalidated"`.
    TaskSnapshotInvalidatedType => "task_snapshot_invalidated"
);
literal_tag!(
    /// `type: "workspace_task_list_invalidated"`.
    WorkspaceTaskListInvalidatedType => "workspace_task_list_invalidated"
);

/// The snapshot of a task is stale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSnapshotInvalidatedEvent {
    /// The invalidation envelope.
    #[serde(flatten)]
    pub base: TaskRealtimeInvalidationBaseEvent,
    /// `"task_snapshot_invalidated"`.
    #[serde(rename = "type")]
    pub type_: TaskSnapshotInvalidatedType,
    /// The task.
    pub task_id: String,
}

/// The task list of a workspace is stale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceTaskListInvalidatedEvent {
    /// The invalidation envelope.
    #[serde(flatten)]
    pub base: TaskRealtimeInvalidationBaseEvent,
    /// `"workspace_task_list_invalidated"`.
    #[serde(rename = "type")]
    pub type_: WorkspaceTaskListInvalidatedType,
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// The task meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_meta: Option<ZCodeTaskMeta>,
}

/// The target of a stream mirror.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStreamMirrorTarget {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The workspace key.
    pub workspace_key: String,
    /// The task.
    pub task_id: String,
    /// The run.
    pub run_id: String,
    /// The trace (equals the run).
    pub trace_id: TraceId,
    /// The owning client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_client_id: Option<String>,
    /// The owning device label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_device_label: Option<String>,
}

tagged_union! {
    /// An op published to a stream mirror.
    pub enum TaskStreamMirrorPublishOp ("kind") {
        /// A user message.
        UserMessage(TaskStreamMirrorUserMessageOp) = "user_message",
        /// A stream event.
        StreamEvent(Box<TaskStreamMirrorStreamEventOp>) = "stream_event",
    }
}

/// A batch of mirrored stream ops.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStreamMirrorBatchEvent {
    /// The envelope.
    #[serde(flatten)]
    pub envelope: TaskRealtimeEnvelope,
    /// `"task_stream_mirror_batch"`.
    #[serde(rename = "type")]
    pub type_: TaskStreamMirrorBatchType,
    /// The task.
    pub task_id: String,
    /// The run.
    pub run_id: String,
    /// The owning client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_client_id: Option<String>,
    /// The owning device label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_device_label: Option<String>,
    /// The batch sequence.
    pub batch_seq: u64,
    /// The first op sequence.
    pub from_seq: u64,
    /// The last op sequence.
    pub to_seq: u64,
    /// The ops.
    pub ops: Vec<TaskStreamMirrorOp>,
    /// Whether the run ended.
    pub terminal: bool,
}

crate::wire_string_enum! {
    /// Why a realtime event is delivered.
    pub enum TaskRealtimeDeliveryPurpose {
        /// `"observer"`
        Observer = "observer",
        /// `"relay_owner"`
        RelayOwner = "relay_owner",
    }
}

crate::wire_string_enum! {
    /// Where the host delivers realtime events.
    pub enum TaskRealtimeHostDeliveryKind {
        /// `"desktop_window"`
        DesktopWindow = "desktop_window",
        /// `"relay_bridge"`
        RelayBridge = "relay_bridge",
    }
}

/// `TaskRunLeaseTarget`.
pub type TaskRunLeaseTarget = TaskStreamMirrorTarget;

/// A request to acquire the run lease.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRunLeaseAcquireRequest {
    /// The lease target.
    #[serde(flatten)]
    pub target: TaskRunLeaseTarget,
    /// The request id.
    pub lease_request_id: String,
}

crate::wire_string_enum! {
    /// Why a lease was refused.
    pub enum TaskRunLeaseRefusalReason {
        /// `"owned_by_other_host"`
        OwnedByOtherHost = "owned_by_other_host",
    }
}

/// The result of a lease request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRunLeaseResult {
    /// The request id.
    pub lease_request_id: String,
    /// Whether the lease was acquired.
    pub acquired: bool,
    /// The owning host.
    pub owner_host_id: String,
    /// Present only when `acquired` is false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<TaskRunLeaseRefusalReason>,
}

/// The common fields of an owner command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskOwnerCommandTarget {
    /// The request id.
    pub command_request_id: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The workspace key.
    pub workspace_key: String,
    /// The task.
    pub task_id: String,
    /// The run.
    pub run_id: String,
}

crate::wire_string_enum! {
    /// The answer to an elicitation.
    pub enum TaskElicitationAction {
        /// `"accept"`
        Accept = "accept",
        /// `"decline"`
        Decline = "decline",
        /// `"cancel"`
        Cancel = "cancel",
    }
}

/// A command sent to the host owning a task run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum TaskOwnerCommandRequest {
    /// `type: "stop_generation"`.
    #[serde(rename = "stop_generation")]
    StopGeneration {
        /// The common fields.
        #[serde(flatten)]
        target: TaskOwnerCommandTarget,
    },
    /// `type: "respond_permission"`.
    #[serde(rename = "respond_permission")]
    RespondPermission {
        /// The common fields.
        #[serde(flatten)]
        target: TaskOwnerCommandTarget,
        /// The permission request.
        permission_request_id: String,
        /// The chosen option.
        option_id: String,
        /// The response.
        response: ZCodePermissionResponse,
    },
    /// `type: "respond_elicitation"`.
    #[serde(rename = "respond_elicitation")]
    RespondElicitation {
        /// The common fields.
        #[serde(flatten)]
        target: TaskOwnerCommandTarget,
        /// The elicitation request.
        elicitation_request_id: String,
        /// The action.
        action: TaskElicitationAction,
        /// The content.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<Map<String, Value>>,
    },
    /// `type: "respond_workspace_hook_review"`.
    #[serde(rename = "respond_workspace_hook_review")]
    RespondWorkspaceHookReview {
        /// The common fields.
        #[serde(flatten)]
        target: TaskOwnerCommandTarget,
        /// The remote session.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remote_session_id: Option<String>,
        /// The session.
        session_id: String,
        /// The digest of the reviewed bundle.
        bundle_digest: String,
        /// The review flow.
        review_flow_id: String,
        /// The generation.
        generation: u64,
        /// The interaction.
        interaction_id: String,
        /// The decision.
        decision: WorkspaceHookReviewDecision,
    },
    /// `type: "enqueue_task_command"`.
    #[serde(rename = "enqueue_task_command")]
    EnqueueTaskCommand {
        /// The common fields.
        #[serde(flatten)]
        target: TaskOwnerCommandTarget,
        /// The send_prompt command.
        task_command: ZCodeTaskRuntimeCommand,
    },
    /// `type: "promote_task_command"`.
    #[serde(rename = "promote_task_command")]
    PromoteTaskCommand {
        /// The common fields.
        #[serde(flatten)]
        target: TaskOwnerCommandTarget,
        /// The command.
        command_id: String,
        /// Always `web-remote-replayable`.
        client_mode: ZCodeTaskClientMode,
    },
    /// `type: "cancel_task_command"`.
    #[serde(rename = "cancel_task_command")]
    CancelTaskCommand {
        /// The common fields.
        #[serde(flatten)]
        target: TaskOwnerCommandTarget,
        /// The command.
        command_id: String,
        /// Always `web-remote-replayable`.
        client_mode: ZCodeTaskClientMode,
    },
}

/// An owner command as delivered to the owning host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskOwnerCommandDelivery {
    /// The command.
    #[serde(flatten)]
    pub command: TaskOwnerCommandRequest,
    /// The requesting host.
    pub requester_host_id: String,
}

crate::wire_string_enum! {
    /// Why an owner command failed.
    pub enum TaskOwnerCommandErrorCode {
        /// `"NO_ACTIVE_TASK_OWNER"`
        NoActiveTaskOwner = "NO_ACTIVE_TASK_OWNER",
        /// `"STALE_TASK_OWNER_COMMAND"`
        StaleTaskOwnerCommand = "STALE_TASK_OWNER_COMMAND",
        /// `"OWNER_COMMAND_FAILED"`
        OwnerCommandFailed = "OWNER_COMMAND_FAILED",
    }
}

/// The result of an owner command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskOwnerCommandResult {
    /// The request id.
    pub command_request_id: String,
    /// Whether it succeeded.
    pub success: bool,
    /// The resulting task command (success only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_command: Option<ZCodeTaskRuntimeCommand>,
    /// The error (failure only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The error code (failure only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<TaskOwnerCommandErrorCode>,
}

tagged_union! {
    /// A realtime event.
    pub enum TaskRealtimeEvent ("type") {
        /// A task snapshot is stale.
        TaskSnapshotInvalidated(Box<TaskSnapshotInvalidatedEvent>) = "task_snapshot_invalidated",
        /// A workspace task list is stale.
        WorkspaceTaskListInvalidated(Box<WorkspaceTaskListInvalidatedEvent>) =
            "workspace_task_list_invalidated",
        /// Mirrored stream ops.
        TaskStreamMirrorBatch(Box<TaskStreamMirrorBatchEvent>) = "task_stream_mirror_batch",
    }
}

/// A realtime event as delivered to a host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRealtimeDeliveredEvent {
    /// The event.
    #[serde(flatten)]
    pub event: TaskRealtimeEvent,
    /// The originating host.
    pub origin_host_id: String,
    /// Why it is delivered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_purpose: Option<TaskRealtimeDeliveryPurpose>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn events_and_commands_round_trip() {
        let delivered = json!({"eventId": "e", "workspacePath": "/w", "workspaceKey": "/w",
            "traceId": "t", "createdAt": 1, "reason": "task_pinned",
            "type": "task_snapshot_invalidated", "taskId": "task", "originHostId": "h"});
        let typed: TaskRealtimeDeliveredEvent =
            serde_json::from_value(delivered.clone()).expect("event");
        assert!(matches!(
            typed.event,
            TaskRealtimeEvent::TaskSnapshotInvalidated(_)
        ));
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), delivered);
        let command = json!({"type": "promote_task_command", "commandRequestId": "c",
            "workspacePath": "/w", "workspaceKey": "/w", "taskId": "t", "runId": "r",
            "commandId": "x", "clientMode": "web-remote-replayable", "requesterHostId": "h"});
        let typed: TaskOwnerCommandDelivery = serde_json::from_value(command).expect("command");
        assert!(matches!(
            typed.command,
            TaskOwnerCommandRequest::PromoteTaskCommand { .. }
        ));
        let lease: TaskRunLeaseResult = serde_json::from_value(json!({"leaseRequestId": "l",
            "acquired": false, "ownerHostId": "h", "reason": "owned_by_other_host"}))
        .expect("lease");
        assert!(!lease.acquired);
    }
}
