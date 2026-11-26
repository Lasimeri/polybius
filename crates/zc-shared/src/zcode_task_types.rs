//! Port of `packages/shared/src/zcode-task-types.ts`: the remaining task projection types of the
//! old protocol.
//!
//! Compatibility surface of the old protocol (transition period): 29 exports left: workspace
//! prewarm / workspace events, turn steer results, session binding / import, the trace / input /
//! query id factories, ZCodeError, ZCodeTaskCreateResult and so on. Consumers: the old services
//! stack (zcodeAgentService / zcodeTaskServiceAdapter / zcodeTaskService), the old UI stores /
//! projections. The load-bearing types (ZCodeTaskMeta / ZCodeStreamEvent / ZCodeTaskSnapshot and
//! so on) moved to zcode-task-types-core.ts (the surviving surface). This file lives as long as
//! the old task service group.
//!
//! Differences from the TypeScript: `ZCodeTaskCreateResult extends ZCodeTaskMeta` flattens the
//! meta; `CronTaskIdentity` (a `Pick` plus `automationId`) is [`CronTaskIdentity`] with borrowed
//! fields; unions mixing literals and another enum are untagged enums.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::uuid::create_uuid;
use crate::zcode_task_types_core::{
    InputId, QueryId, TaskRealtimeReason, TraceId, ZCodeConfigOption, ZCodePersistedToolCall,
    ZCodeProvider, ZCodeSlashCommand, ZCodeTaskGoal, ZCodeTaskMeta, ZCodeTaskRuntimeCommand,
    ZCodeTaskRuntimeCommandStatus, ZCodeTaskSnapshotBodyField, ZCodeTaskSnapshotFileContentField,
    ZCodeTaskSnapshotToolField, literal_tag, tagged_union,
};

/// Generates a traceId; the old function name is kept for existing callers, the format matches
/// the agent's UUID trace.
pub fn generate_trace_id(_task_id: &str) -> TraceId {
    create_uuid()
}

/// Creates the session-level observability traceId of ZCode; later prompts only inherit it and
/// never generate a new one.
pub fn create_session_trace_id() -> TraceId {
    create_uuid()
}

/// `createInputId`.
pub fn create_input_id() -> InputId {
    create_uuid()
}

/// `createQueryId`.
pub fn create_query_id() -> QueryId {
    create_uuid()
}

/// The fixed id of the system group the sessions created by cron tasks join by default.
pub const CRON_DEFAULT_GROUP_ID: &str = "zcode-default-group-cron";

/// The fixed id of the system group dispatched off-peak sessions join by default (the same
/// shape as the cron group).
pub const OFF_PEAK_DEFAULT_GROUP_ID: &str = "zcode-default-group-off-peak";

/// What tells a cron task apart (`Pick<ZCodeTaskMeta, "cronAutomationId"> & { automationId? }`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CronTaskIdentity<'a> {
    /// `cronAutomationId` of the persisted meta.
    pub cron_automation_id: Option<&'a str>,
    /// `automationId` of the run-time dispatch.
    pub automation_id: Option<&'a str>,
}

/// Whether a task / session was produced by a scheduled task.
pub fn is_cron_task(task: CronTaskIdentity<'_>) -> bool {
    // The persisted task meta uses cronAutomationId, but the run-time dispatch / old paths call
    // the field automationId. Looking only at the former would leave newly created or just
    // restored scheduled tasks without an icon for a while.
    task.cron_automation_id.is_some_and(|id| !id.is_empty())
        || task.automation_id.is_some_and(|id| !id.is_empty())
}

/// Whether a task / phantom row belongs to an off-peak task (only the persisted meta marker; the
/// UI does not look up the off-peak store).
pub fn is_off_peak_task(off_peak_task_id: Option<&str>) -> bool {
    off_peak_task_id.is_some_and(|id| !id.is_empty())
}

// ZCode provider.

/// `ZCodeTaskTarget`.
pub type ZCodeTaskTarget = ZCodeTaskGoal;

// ZCode task mode; ZCode run-time state.

crate::wire_string_enum! {
    /// The workspace-level ZCode initialization state.
    pub enum ZCodeWorkspaceInitStatus {
        /// `"idle"`
        Idle = "idle",
        /// `"initializing"`
        Initializing = "initializing",
        /// `"ready"`
        Ready = "ready",
        /// `"failed"`
        Failed = "failed",
    }
}

/// The result of prewarming a workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspacePrepareResult {
    /// The workspace path.
    pub workspace_path: String,
    /// The prepared session.
    pub prepared_session_id: String,
    /// The agent version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The provider.
    pub provider: ZCodeProvider,
    /// The initial configOptions returned by session/new, pushed to the UI during the prewarm
    /// so the user can choose a model early.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_options: Option<Vec<ZCodeConfigOption>>,
    /// The slash commands the prewarmed session already broadcast; the draft state can show
    /// them directly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slash_commands: Option<Vec<ZCodeSlashCommand>>,
}

/// The result of the network connectivity check before a Codex prewarm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeCodexConnectivityCheckResult {
    /// The checked target domain.
    pub target: String,
    /// Whether the host reached the target site.
    pub reachable: bool,
    /// The original error on failure, for UI logs and toast diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

// Task metadata.

/// The result of createTask: besides the persisted meta, the temporary initialization data the
/// first render needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskCreateResult {
    /// The persisted meta.
    #[serde(flatten)]
    pub meta: ZCodeTaskMeta,
    /// The first slash commands available at createTask, so the UI does not lose the
    /// initialization commands before its subscription exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_slash_commands: Option<Vec<ZCodeSlashCommand>>,
}

/// The result of "completing an existing session"; it does not switch the active provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSyncTaskSessionBindingResult {
    /// The provider.
    pub provider: ZCodeProvider,
    /// The session.
    pub session_id: String,
    /// The last synced turn.
    pub last_synced_turn_index: u64,
    /// Whether anything changed.
    pub updated: bool,
}

/// The common result of a successful `switchAgent`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSwitchAgentResult {
    /// The task meta.
    pub meta: ZCodeTaskMeta,
    /// The provider.
    pub provider: ZCodeProvider,
    /// The session.
    pub session_id: String,
    /// Whether an existing binding was reused.
    pub reused_binding: bool,
}

crate::wire_string_enum! {
    /// The source provider of imported external native sessions; decoupled from the agent
    /// runtime's ZCodeProvider, currently only Claude Code.
    pub enum ZCodeImportSessionSourceProvider {
        /// `"claude"`
        Claude = "claude",
    }
}

/// An import candidate of an external native session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeImportableSessionCandidate {
    /// The source provider.
    pub provider: ZCodeImportSessionSourceProvider,
    /// The session.
    pub session_id: String,
    /// The workspace.
    pub workspace_path: String,
    /// The source file.
    pub source_path: String,
    /// When it was updated.
    pub updated_at: i64,
    /// When it was created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    /// The preview title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_title: Option<String>,
}

/// An imported session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeImportedSessionResultItem {
    /// The source provider.
    pub provider: ZCodeImportSessionSourceProvider,
    /// The session.
    pub session_id: String,
    /// The created task.
    pub task_id: String,
    /// The workspace.
    pub workspace_path: String,
}

/// A skipped or failed session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeImportedSessionSkippedItem {
    /// The source provider.
    pub provider: ZCodeImportSessionSourceProvider,
    /// The session.
    pub session_id: String,
    /// Why.
    pub reason: String,
    /// The workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
}

/// The result of importing sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeImportSessionsResult {
    /// The imported sessions.
    pub imported: Vec<ZCodeImportedSessionResultItem>,
    /// The skipped sessions.
    pub skipped: Vec<ZCodeImportedSessionSkippedItem>,
    /// The failed sessions.
    pub failed: Vec<ZCodeImportedSessionSkippedItem>,
}

// ZCode configuration and command types; ZCode stream events (Host to Renderer); new stream
// event types.

/// The result of enqueueing a task command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeEnqueueTaskCommandResult {
    /// Always `true`.
    pub accepted: bool,
    /// The queued command.
    pub command: ZCodeTaskRuntimeCommand,
}

crate::wire_string_enum! {
    /// Why a queued command could not be canceled.
    pub enum ZCodeCancelTaskCommandReason {
        /// `"not_found"`
        NotFound = "not_found",
        /// `"already_running"`
        AlreadyRunning = "already_running",
    }
}

/// The result of canceling a task command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeCancelTaskCommandResult {
    /// Whether it was canceled.
    pub canceled: bool,
    /// The command.
    pub command_id: String,
    /// The command status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ZCodeTaskRuntimeCommandStatus>,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ZCodeCancelTaskCommandReason>,
}

// Workspace-level events (the prewarm phase, asynchronous notifications before a task exists).

literal_tag!(
    /// `type: "workspace_slash_commands_update"`.
    ZCodeWorkspaceSlashCommandsUpdateType => "workspace_slash_commands_update"
);
literal_tag!(
    /// `type: "workspace_config_options_update"`.
    ZCodeWorkspaceConfigOptionsUpdateType => "workspace_config_options_update"
);
literal_tag!(
    /// `type: "workspace_task_list_changed"`.
    ZCodeWorkspaceTaskListChangedType => "workspace_task_list_changed"
);
literal_tag!(
    /// `type: "workspace_session_message_send_requested"`.
    ZCodeWorkspaceSessionMessageSendRequestedType => "workspace_session_message_send_requested"
);

/// The slash commands of a workspace changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceSlashCommandsUpdate {
    /// `"workspace_slash_commands_update"`.
    #[serde(rename = "type")]
    pub type_: ZCodeWorkspaceSlashCommandsUpdateType,
    /// The workspace path.
    pub workspace_path: String,
    /// The / commands of a remote workspace are identity-isolated state and cannot be dispatched
    /// by workspacePath alone. The same path may come from different SSH / WSL / Docker
    /// sessions; with workspaceIdentity the service / UI can converge by workspaceKey.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The commands.
    pub commands: Vec<ZCodeSlashCommand>,
}

/// The configOptions of a workspace changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceConfigOptionsUpdate {
    /// `"workspace_config_options_update"`.
    #[serde(rename = "type")]
    pub type_: ZCodeWorkspaceConfigOptionsUpdateType,
    /// The workspace path.
    pub workspace_path: String,
    /// The prewarm configuration is workspace-level identity state as well; remote scenarios
    /// must carry workspaceIdentity with the event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The config options.
    pub config_options: Vec<ZCodeConfigOption>,
}

crate::wire_string_enum! {
    /// The workspace-local reasons of a task list change.
    pub enum ZCodeWorkspaceTaskListLocalReason {
        /// `"auto_archive"`
        AutoArchive = "auto_archive",
        /// `"realtime_sync"`
        RealtimeSync = "realtime_sync",
    }
}

/// `"auto_archive" | "realtime_sync" | TaskRealtimeReason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeWorkspaceTaskListChangedReason {
    /// A local reason.
    Local(ZCodeWorkspaceTaskListLocalReason),
    /// A realtime reason.
    Realtime(TaskRealtimeReason),
}

crate::wire_string_enum! {
    /// The unread signal of a task list change.
    pub enum ZCodeWorkspaceUnreadSignal {
        /// `"background_terminal"`
        BackgroundTerminal = "background_terminal",
    }
}

/// The task list of a workspace changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceTaskListChanged {
    /// `"workspace_task_list_changed"`.
    #[serde(rename = "type")]
    pub type_: ZCodeWorkspaceTaskListChangedType,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// Why.
    pub reason: ZCodeWorkspaceTaskListChangedReason,
    /// The task meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_meta: Option<ZCodeTaskMeta>,
    /// The host confirmed that this terminal state should produce a background unread; ordinary
    /// status / resume / snapshot convergence must not carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread_signal: Option<ZCodeWorkspaceUnreadSignal>,
}

/// The message a session asks to send to another session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceSessionMessageSendRequest {
    /// The content.
    pub content: String,
    /// When it was created (ISO string).
    pub created_at: String,
    /// The sending session.
    pub from_session_id: String,
    /// The message id.
    pub message_id: String,
    /// The request id.
    pub request_id: String,
    /// The receiving session.
    pub to_session_id: String,
}

/// A session requested sending a message to another session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceSessionMessageSendRequested {
    /// `"workspace_session_message_send_requested"`.
    #[serde(rename = "type")]
    pub type_: ZCodeWorkspaceSessionMessageSendRequestedType,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The request.
    pub request: ZCodeWorkspaceSessionMessageSendRequest,
}

tagged_union! {
    /// A workspace-level event that carries the notifications the ZCode Agent pushes
    /// asynchronously (slash commands, configOptions) to the UI before a task is created.
    ///
    /// Unlike ZCodeStreamEvent, which is bound to a taskId, ZCodeWorkspaceEvent is bound to the
    /// workspacePath and covers the gap before a task exists.
    pub enum ZCodeWorkspaceEvent ("type") {
        /// `workspace_slash_commands_update`.
        SlashCommandsUpdate(ZCodeWorkspaceSlashCommandsUpdate) = "workspace_slash_commands_update",
        /// `workspace_config_options_update`.
        ConfigOptionsUpdate(ZCodeWorkspaceConfigOptionsUpdate) = "workspace_config_options_update",
        /// `workspace_task_list_changed`.
        TaskListChanged(Box<ZCodeWorkspaceTaskListChanged>) = "workspace_task_list_changed",
        /// `workspace_session_message_send_requested`.
        SessionMessageSendRequested(ZCodeWorkspaceSessionMessageSendRequested) =
            "workspace_session_message_send_requested",
    }
}

// Errors.

/// A ZCode error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeError {
    /// The code.
    pub code: String,
    /// The message.
    pub message: String,
    /// The trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<TraceId>,
    /// The task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

// Persisted format.

/// A persisted body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSnapshotBody {
    /// The reference id.
    pub ref_id: String,
    /// The field.
    pub field: ZCodeTaskSnapshotBodyField,
    /// The content.
    pub content: String,
    /// The content hash.
    pub hash: String,
    /// The full size.
    pub full_bytes: u64,
}

crate::wire_string_enum! {
    /// The kind of a snapshot reference.
    pub enum ZCodeTaskSnapshotRefKind {
        /// `"tool_field"`
        ToolField = "tool_field",
        /// `"file_change_field"`
        FileChangeField = "file_change_field",
    }
}

/// `ZCodeTaskSnapshotToolField | ZCodeTaskSnapshotFileContentField`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeTaskSnapshotRefField {
    /// A tool field.
    Tool(ZCodeTaskSnapshotToolField),
    /// A file content field.
    FileContent(ZCodeTaskSnapshotFileContentField),
}

/// The content of a snapshot reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSnapshotRefContent {
    /// The kind.
    pub kind: ZCodeTaskSnapshotRefKind,
    /// The reference id.
    pub ref_id: String,
    /// The field.
    pub field: ZCodeTaskSnapshotRefField,
    /// The content.
    pub content: Value,
    /// The content hash.
    pub hash: String,
    /// The full size.
    pub full_bytes: u64,
}

/// A slice of the tool calls of one message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskSnapshotToolCallsSlice {
    /// The task.
    pub task_id: String,
    /// The message.
    pub message_index: u64,
    /// The number of tools of the message.
    pub total_tools: u64,
    /// The first tool of the slice.
    pub start_tool_index: u64,
    /// The end of the slice (exclusive).
    pub end_tool_index_exclusive: u64,
    /// The tools.
    pub tools: Vec<ZCodePersistedToolCall>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn identities_and_events() {
        assert!(is_cron_task(CronTaskIdentity {
            cron_automation_id: None,
            automation_id: Some("a"),
        }));
        assert!(!is_cron_task(CronTaskIdentity::default()));
        assert!(!is_off_peak_task(Some("")));
        assert_ne!(create_input_id(), create_query_id());
        let event = json!({"type": "workspace_task_list_changed", "workspacePath": "/w",
            "reason": "auto_archive"});
        let typed: ZCodeWorkspaceEvent = serde_json::from_value(event.clone()).expect("event");
        assert!(matches!(typed, ZCodeWorkspaceEvent::TaskListChanged(_)));
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), event);
    }
}
