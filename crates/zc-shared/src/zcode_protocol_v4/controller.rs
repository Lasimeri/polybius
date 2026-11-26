//! Port of `packages/shared/src/zcode-protocol-v4/controller.ts`: the window host controller
//! topics (workspaces and the tasks index): snapshots, deltas, frames and subscriptions.
//!
//! Differences from the TypeScript: the generic `createControllerFrameSchema` is
//! [`create_controller_frame_schema`] over schemas, and the frame types are the generic
//! [`WindowHostControllerFrame`]; inline enums and nested objects get named types.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{
    IssueSpec, PathSegment, RefineCtx, Schema, array, boolean, discriminated_union, enum_, literal,
    number, object, string,
};

use super::sessions_index::{PendingInteractionSummary, pending_interaction_summary_schema};
use super::sessions_index_workflow_activity::{
    SessionWorkflowActivity, session_workflow_activity_schema,
};
use super::snapshot::{SessionPhase, session_phase_schema};
use super::transport::{SubscribeAck, subscribe_ack_schema};
use crate::validation::zcode_task_meta_schema;
use crate::zcode_task_types_core::{ZCodeTaskMeta, js_number, literal_tag, tagged_union};

/// The topic of the workspaces controller.
pub const CONTROLLER_WORKSPACES_TOPIC: &str = "controller/workspaces";
/// The topic of the tasks index controller.
pub const CONTROLLER_TASKS_INDEX_TOPIC: &str = "controller/tasks-index";

/// `windowHostControllerTopicSchema`.
pub fn window_host_controller_topic_schema() -> Schema {
    enum_(&[CONTROLLER_WORKSPACES_TOPIC, CONTROLLER_TASKS_INDEX_TOPIC])
}

crate::wire_string_enum! {
    /// The type inferred from [`window_host_controller_topic_schema`].
    pub enum WindowHostControllerTopic {
        /// `"controller/workspaces"`
        Workspaces = "controller/workspaces",
        /// `"controller/tasks-index"`
        TasksIndex = "controller/tasks-index",
    }
}

fn trimmed() -> Schema {
    string().trim().min(1)
}

fn custom_issue(message: &str, path: &str) -> IssueSpec {
    IssueSpec::custom(message).path(vec![PathSegment::Key(path.to_string())])
}

fn has_text(value: &Value, key: &str) -> bool {
    value
        .get(key)
        .and_then(Value::as_str)
        .is_some_and(|text| !text.is_empty())
}

/// `windowHostTaskAddressSchema`.
pub fn window_host_task_address_schema() -> Schema {
    object([
        ("sourceServerId", trimmed().optional()),
        ("remoteSessionId", trimmed().optional()),
        ("workspacePath", trimmed()),
        ("workspaceIdentity", trimmed().optional()),
        ("taskId", trimmed()),
    ])
    .strict()
    .super_refine(|address, context| {
        if has_text(address, "remoteSessionId") && !has_text(address, "workspaceIdentity") {
            context.add_issue(custom_issue(
                "remote task address requires workspaceIdentity",
                "workspaceIdentity",
            ));
        }
    })
}

/// The type inferred from [`window_host_task_address_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowHostTaskAddress {
    /// The source server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The task.
    pub task_id: String,
}

crate::wire_string_enum! {
    /// Whether the source of a workspace is reachable.
    pub enum WindowHostSourceAvailability {
        /// `"online"`
        Online = "online",
        /// `"offline"`
        Offline = "offline",
    }
}

crate::wire_string_enum! {
    /// The connection state of a workspace.
    pub enum WindowHostConnectionState {
        /// `"connecting"`
        Connecting = "connecting",
        /// `"online"`
        Online = "online",
        /// `"closing"`
        Closing = "closing",
        /// `"failed"`
        Failed = "failed",
        /// `"disconnected"`
        Disconnected = "disconnected",
        /// `"reconnecting"`
        Reconnecting = "reconnecting",
    }
}

/// `windowHostControllerWorkspaceFactSchema`.
pub fn window_host_controller_workspace_fact_schema() -> Schema {
    object([
        ("sourceServerId", trimmed().optional()),
        ("serverDisplayName", trimmed().optional()),
        ("remoteSessionId", trimmed().optional()),
        ("workspacePath", trimmed()),
        ("workspaceIdentity", trimmed().optional()),
        (
            "sourceAvailability",
            enum_(WindowHostSourceAvailability::VALUES),
        ),
        ("connectionState", enum_(WindowHostConnectionState::VALUES)),
    ])
    .strict()
    .super_refine(|workspace, context| {
        if has_text(workspace, "remoteSessionId") && !has_text(workspace, "workspaceIdentity") {
            context.add_issue(custom_issue(
                "remote workspace fact requires workspaceIdentity",
                "workspaceIdentity",
            ));
        }
        let connection_state = workspace.get("connectionState").and_then(Value::as_str);
        if workspace.get("sourceAvailability").and_then(Value::as_str) == Some("offline")
            && connection_state != Some("disconnected")
            && connection_state != Some("failed")
        {
            context.add_issue(custom_issue(
                "offline source must be disconnected or failed",
                "connectionState",
            ));
        }
    })
}

/// The type inferred from [`window_host_controller_workspace_fact_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowHostControllerWorkspaceFact {
    /// The source server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// The display name of the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_display_name: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The source availability.
    pub source_availability: WindowHostSourceAvailability,
    /// The connection state.
    pub connection_state: WindowHostConnectionState,
}

/// `windowHostControllerTaskActivitySchema`.
pub fn window_host_controller_task_activity_schema() -> Schema {
    object([
        ("phase", session_phase_schema()),
        ("lastActivityAt", number().finite().nonnegative()),
        ("hasBackgroundWork", boolean()),
        (
            "pendingInteractions",
            pending_interaction_summary_schema().optional(),
        ),
        // The workflow run row of the side bar; absent without a run.
        (
            "workflowActivity",
            session_workflow_activity_schema().optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`window_host_controller_task_activity_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowHostControllerTaskActivity {
    /// The session phase.
    pub phase: SessionPhase,
    /// The last activity.
    #[serde(with = "js_number")]
    pub last_activity_at: f64,
    /// Whether background work runs.
    pub has_background_work: bool,
    /// The pending interactions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_interactions: Option<PendingInteractionSummary>,
    /// The workflow activity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_activity: Option<SessionWorkflowActivity>,
}

crate::wire_string_enum! {
    /// The live status of a task row.
    pub enum WindowHostTaskLiveStatus {
        /// `"idle"`
        Idle = "idle",
        /// `"running"`
        Running = "running",
        /// `"waiting"`
        Waiting = "waiting",
        /// `"completed"`
        Completed = "completed",
        /// `"error"`
        Error = "error",
    }
}

/// The list membership of a task row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowHostTaskMembership {
    /// Pinned.
    pub pinned: bool,
    /// Archived.
    pub archived: bool,
    /// Active.
    pub active: bool,
}

/// `windowHostControllerTaskRowSchema`.
pub fn window_host_controller_task_row_schema() -> Schema {
    object([
        ("address", window_host_task_address_schema()),
        ("meta", zcode_task_meta_schema()),
        (
            "membership",
            object([
                ("pinned", boolean()),
                ("archived", boolean()),
                ("active", boolean()),
            ])
            .strict(),
        ),
        (
            "sourceAvailability",
            enum_(WindowHostSourceAvailability::VALUES),
        ),
        ("liveStatus", enum_(WindowHostTaskLiveStatus::VALUES)),
        (
            "activity",
            window_host_controller_task_activity_schema().optional(),
        ),
        ("searchSnippets", array(string()).optional()),
    ])
    .strict()
    .super_refine(|row, context| {
        let address = row.get("address");
        let meta = row.get("meta");
        let field = |value: Option<&Value>, key: &str| value.and_then(|v| v.get(key)).cloned();
        if field(address, "taskId") != field(meta, "taskId")
            || field(address, "workspacePath") != field(meta, "workspacePath")
            || field(address, "workspaceIdentity") != field(meta, "workspaceIdentity")
        {
            context.add_issue(custom_issue(
                "task address and meta identity must match",
                "meta",
            ));
        }
    })
}

/// The type inferred from [`window_host_controller_task_row_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowHostControllerTaskRow {
    /// The address.
    pub address: WindowHostTaskAddress,
    /// The task meta.
    pub meta: ZCodeTaskMeta,
    /// The membership.
    pub membership: WindowHostTaskMembership,
    /// The source availability.
    pub source_availability: WindowHostSourceAvailability,
    /// The live status.
    pub live_status: WindowHostTaskLiveStatus,
    /// The activity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<WindowHostControllerTaskActivity>,
    /// The search snippets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_snippets: Option<Vec<String>>,
}

crate::wire_string_enum! {
    /// Which task list a row belongs to.
    pub enum TaskListMembershipKind {
        /// `"pinned"`
        Pinned = "pinned",
        /// `"archived"`
        Archived = "archived",
        /// `"timeline"`
        Timeline = "timeline",
        /// `"active"`
        Active = "active",
    }
}

/// The task list membership decision shared by host queries and every renderer projection.
pub fn matches_task_list_membership_kind(
    pinned: bool,
    archived: bool,
    kind: TaskListMembershipKind,
) -> bool {
    match kind {
        TaskListMembershipKind::Pinned => pinned && !archived,
        TaskListMembershipKind::Archived => archived,
        TaskListMembershipKind::Timeline => !pinned && !archived,
        TaskListMembershipKind::Active => !archived,
    }
}

/// `windowHostControllerWorkspacesSnapshotSchema`.
pub fn window_host_controller_workspaces_snapshot_schema() -> Schema {
    object([
        ("protocolVersion", literal(1)),
        ("logEpoch", trimmed()),
        (
            "workspaces",
            array(window_host_controller_workspace_fact_schema()),
        ),
    ])
    .strict()
}

/// The type inferred from [`window_host_controller_workspaces_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowHostControllerWorkspacesSnapshot {
    /// Always 1.
    pub protocol_version: u64,
    /// The log epoch.
    pub log_epoch: String,
    /// The workspaces.
    pub workspaces: Vec<WindowHostControllerWorkspaceFact>,
}

/// `windowHostControllerTasksSnapshotSchema`.
pub fn window_host_controller_tasks_snapshot_schema() -> Schema {
    object([
        ("protocolVersion", literal(1)),
        ("logEpoch", trimmed()),
        ("tasks", array(window_host_controller_task_row_schema())),
    ])
    .strict()
}

/// The type inferred from [`window_host_controller_tasks_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowHostControllerTasksSnapshot {
    /// Always 1.
    pub protocol_version: u64,
    /// The log epoch.
    pub log_epoch: String,
    /// The tasks.
    pub tasks: Vec<WindowHostControllerTaskRow>,
}

/// `windowHostControllerWorkspaceDeltaSchema`.
pub fn window_host_controller_workspace_delta_schema() -> Schema {
    discriminated_union(
        "op",
        vec![
            object([
                ("op", literal("workspace.upserted")),
                ("workspace", window_host_controller_workspace_fact_schema()),
            ])
            .strict(),
            object([
                ("op", literal("workspace.removed")),
                ("sourceServerId", trimmed().optional()),
                ("remoteSessionId", trimmed().optional()),
                ("workspacePath", trimmed()),
                ("workspaceIdentity", trimmed().optional()),
            ])
            .strict(),
        ],
    )
}

literal_tag!(
    /// `op: "workspace.upserted"`.
    WorkspaceUpsertedOp => "workspace.upserted"
);
literal_tag!(
    /// `op: "workspace.removed"`.
    WorkspaceRemovedOp => "workspace.removed"
);
literal_tag!(
    /// `op: "task.upserted"`.
    TaskUpsertedOp => "task.upserted"
);
literal_tag!(
    /// `op: "task.removed"`.
    TaskRemovedOp => "task.removed"
);

/// `workspace.upserted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowHostControllerWorkspaceUpserted {
    /// The op.
    pub op: WorkspaceUpsertedOp,
    /// The workspace.
    pub workspace: WindowHostControllerWorkspaceFact,
}

/// `workspace.removed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowHostControllerWorkspaceRemoved {
    /// The op.
    pub op: WorkspaceRemovedOp,
    /// The source server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

tagged_union! {
    /// The type inferred from [`window_host_controller_workspace_delta_schema`].
    pub enum WindowHostControllerWorkspaceDelta ("op") {
        /// `workspace.upserted`.
        Upserted(WindowHostControllerWorkspaceUpserted) = "workspace.upserted",
        /// `workspace.removed`.
        Removed(WindowHostControllerWorkspaceRemoved) = "workspace.removed",
    }
}

/// `windowHostControllerTaskDeltaSchema`.
pub fn window_host_controller_task_delta_schema() -> Schema {
    discriminated_union(
        "op",
        vec![
            object([
                ("op", literal("task.upserted")),
                ("task", window_host_controller_task_row_schema()),
            ])
            .strict(),
            object([
                ("op", literal("task.removed")),
                ("address", window_host_task_address_schema()),
            ])
            .strict(),
        ],
    )
}

/// `task.upserted`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowHostControllerTaskUpserted {
    /// The op.
    pub op: TaskUpsertedOp,
    /// The task row.
    pub task: Box<WindowHostControllerTaskRow>,
}

/// `task.removed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowHostControllerTaskRemoved {
    /// The op.
    pub op: TaskRemovedOp,
    /// The address.
    pub address: WindowHostTaskAddress,
}

tagged_union! {
    /// The type inferred from [`window_host_controller_task_delta_schema`].
    pub enum WindowHostControllerTaskDelta ("op") {
        /// `task.upserted`.
        Upserted(WindowHostControllerTaskUpserted) = "task.upserted",
        /// `task.removed`.
        Removed(WindowHostControllerTaskRemoved) = "task.removed",
    }
}

fn check_frame(frame: &Value, context: &mut RefineCtx) {
    let number = |key: &str| frame.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
    if number("toSeq") < number("fromSeq") {
        context.add_issue(custom_issue(
            "toSeq must not be lower than fromSeq",
            "toSeq",
        ));
    }
    let payload = frame.get("payload");
    if payload.and_then(|p| p.get("kind")).and_then(Value::as_str) == Some("snapshot") {
        if number("fromSeq") != 0.0 {
            context.add_issue(custom_issue(
                "snapshot frame must start at seq zero",
                "fromSeq",
            ));
        }
        let snapshot_epoch = payload
            .and_then(|p| p.get("snapshot"))
            .and_then(|snapshot| snapshot.get("logEpoch"));
        if snapshot_epoch != frame.get("logEpoch") {
            context.add_issue(custom_issue(
                "frame and snapshot logEpoch must match",
                "logEpoch",
            ));
        }
    }
}

/// `createControllerFrameSchema`.
pub fn create_controller_frame_schema(
    topic: WindowHostControllerTopic,
    snapshot_schema: Schema,
    delta_schema: Schema,
) -> Schema {
    object([
        ("topic", literal(topic.as_str())),
        ("subscriptionId", trimmed()),
        ("logEpoch", trimmed()),
        ("fromSeq", number().int().nonnegative()),
        ("toSeq", number().int().nonnegative()),
        ("sentAt", number()),
        (
            "payload",
            discriminated_union(
                "kind",
                vec![
                    object([("kind", literal("snapshot")), ("snapshot", snapshot_schema)]).strict(),
                    object([("kind", literal("deltas")), ("deltas", array(delta_schema))]).strict(),
                ],
            ),
        ),
    ])
    .strict()
    .super_refine(check_frame)
}

/// The payload of a controller frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum WindowHostControllerFramePayload<S, D> {
    /// `kind: "snapshot"`.
    #[serde(rename = "snapshot")]
    Snapshot {
        /// The snapshot.
        snapshot: S,
    },
    /// `kind: "deltas"`.
    #[serde(rename = "deltas")]
    Deltas {
        /// The deltas.
        deltas: Vec<D>,
    },
}

/// A controller frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WindowHostControllerFrame<S, D> {
    /// The topic.
    pub topic: WindowHostControllerTopic,
    /// The subscription.
    pub subscription_id: String,
    /// The log epoch.
    pub log_epoch: String,
    /// The first sequence.
    pub from_seq: u64,
    /// The last sequence.
    pub to_seq: u64,
    /// When it was sent.
    #[serde(with = "js_number")]
    pub sent_at: f64,
    /// The payload.
    pub payload: WindowHostControllerFramePayload<S, D>,
}

/// `windowHostControllerWorkspaceFrameSchema`.
pub fn window_host_controller_workspace_frame_schema() -> Schema {
    create_controller_frame_schema(
        WindowHostControllerTopic::Workspaces,
        window_host_controller_workspaces_snapshot_schema(),
        window_host_controller_workspace_delta_schema(),
    )
}

/// The type inferred from [`window_host_controller_workspace_frame_schema`].
pub type WindowHostControllerWorkspaceFrame = WindowHostControllerFrame<
    WindowHostControllerWorkspacesSnapshot,
    WindowHostControllerWorkspaceDelta,
>;

/// `windowHostControllerTaskFrameSchema`.
pub fn window_host_controller_task_frame_schema() -> Schema {
    create_controller_frame_schema(
        WindowHostControllerTopic::TasksIndex,
        window_host_controller_tasks_snapshot_schema(),
        window_host_controller_task_delta_schema(),
    )
}

/// The type inferred from [`window_host_controller_task_frame_schema`].
pub type WindowHostControllerTaskFrame =
    WindowHostControllerFrame<WindowHostControllerTasksSnapshot, WindowHostControllerTaskDelta>;

fn cursor_base_schema() -> Schema {
    object([
        ("logEpoch", trimmed()),
        ("seq", number().int().nonnegative()),
    ])
    .strict()
}

/// The base cursor of a subscription.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControllerCursorBase {
    /// The log epoch.
    pub log_epoch: String,
    /// The sequence.
    pub seq: u64,
}

/// `controllerSubscribeParamsSchema`.
pub fn controller_subscribe_params_schema() -> Schema {
    object([
        ("topic", window_host_controller_topic_schema()),
        ("base", cursor_base_schema().optional()),
        (
            "visibility",
            enum_(&["foreground", "background"]).optional(),
        ),
    ])
    .strict()
}

crate::wire_string_enum! {
    /// The visibility of a subscribing window.
    pub enum ControllerSubscribeVisibility {
        /// `"foreground"`
        Foreground = "foreground",
        /// `"background"`
        Background = "background",
    }
}

/// The type inferred from [`controller_subscribe_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControllerSubscribeParams {
    /// The topic.
    pub topic: WindowHostControllerTopic,
    /// The base cursor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<ControllerCursorBase>,
    /// The visibility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<ControllerSubscribeVisibility>,
}

/// `controllerSubscribeResultSchema`.
pub fn controller_subscribe_result_schema() -> Schema {
    object([("ack", subscribe_ack_schema())]).strict()
}

/// The type inferred from [`controller_subscribe_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControllerSubscribeResult {
    /// The ACK.
    pub ack: SubscribeAck,
}

/// `controllerResyncParamsSchema`.
pub fn controller_resync_params_schema() -> Schema {
    object([
        ("subscriptionId", trimmed()),
        ("base", cursor_base_schema().nullable()),
        ("forceSnapshot", boolean().optional()),
    ])
    .strict()
}

/// The type inferred from [`controller_resync_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControllerResyncParams {
    /// The subscription.
    pub subscription_id: String,
    /// The base cursor (null for a full snapshot).
    pub base: Option<ControllerCursorBase>,
    /// Force a snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_snapshot: Option<bool>,
}

/// `controllerResyncResultSchema`.
pub fn controller_resync_result_schema() -> Schema {
    object([("ack", subscribe_ack_schema())]).strict()
}

/// The type inferred from [`controller_resync_result_schema`].
pub type ControllerResyncResult = ControllerSubscribeResult;

/// `controllerUnsubscribeParamsSchema`.
pub fn controller_unsubscribe_params_schema() -> Schema {
    object([("subscriptionId", trimmed())]).strict()
}

/// The type inferred from [`controller_unsubscribe_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControllerUnsubscribeParams {
    /// The subscription.
    pub subscription_id: String,
}

/// Where a consumer stands in a controller topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowHostControllerCursor {
    /// The subscription.
    pub subscription_id: String,
    /// The log epoch.
    pub log_epoch: String,
    /// The sequence.
    pub seq: u64,
}

/// Where a frame starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowHostControllerFrameStart {
    /// The subscription.
    pub subscription_id: String,
    /// The log epoch.
    pub log_epoch: String,
    /// The first sequence.
    pub from_seq: u64,
}

/// `isWindowHostControllerFrameGap`.
pub fn is_window_host_controller_frame_gap(
    cursor: &WindowHostControllerCursor,
    frame: &WindowHostControllerFrameStart,
) -> bool {
    cursor.subscription_id != frame.subscription_id
        || cursor.log_epoch != frame.log_epoch
        || cursor.seq != frame.from_seq
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn frames_and_facts() {
        let frame = json!({"topic": "controller/workspaces", "subscriptionId": "s",
            "logEpoch": "e", "fromSeq": 0, "toSeq": 0, "sentAt": 1,
            "payload": {"kind": "snapshot", "snapshot": {"protocolVersion": 1,
                "logEpoch": "e", "workspaces": [{"workspacePath": "/w",
                "sourceAvailability": "online", "connectionState": "online"}]}}});
        let parsed = window_host_controller_workspace_frame_schema()
            .parse(&frame)
            .expect("valid frame");
        let typed: WindowHostControllerWorkspaceFrame =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let mut bad = frame.clone();
        bad["logEpoch"] = json!("other");
        let error = window_host_controller_workspace_frame_schema()
            .parse(&bad)
            .expect_err("epochs differ");
        assert!(
            error
                .to_string()
                .contains("frame and snapshot logEpoch must match")
        );
        let offline = json!({"workspacePath": "/w", "sourceAvailability": "offline",
            "connectionState": "online"});
        assert!(
            !window_host_controller_workspace_fact_schema()
                .safe_parse(&offline)
                .success
        );
        assert!(matches_task_list_membership_kind(
            false,
            false,
            TaskListMembershipKind::Timeline
        ));
        assert!(is_window_host_controller_frame_gap(
            &WindowHostControllerCursor {
                subscription_id: "s".to_string(),
                log_epoch: "e".to_string(),
                seq: 3,
            },
            &WindowHostControllerFrameStart {
                subscription_id: "s".to_string(),
                log_epoch: "e".to_string(),
                from_seq: 4,
            }
        ));
    }
}
