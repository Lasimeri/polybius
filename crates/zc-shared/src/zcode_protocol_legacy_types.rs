//! Port of `packages/shared/src/zcode-protocol-legacy-types.ts`: the load-bearing types and
//! schemas of the old ZCode Protocol that the living stack (validation,
//! background-task-notifications, the v4 projection and others) still consumes:
//! ZCodeSessionInfo, ZCodeMessageWithParts, ZCodePermissionResponse,
//! ZCodeInteractionRequestOrigin and their dependency closure. A re-home artefact that clears
//! the way to delete the old protocol tree; once the old protocol (zcode-protocol/index) is
//! deleted, this is the only surviving surface of that protocol.
//!
//! Differences from the TypeScript:
//! - The discriminated unions are tagged enums: [`ZCodeMessageInfo`] (on `role`) holds the two
//!   message info structs, which carry no `role` field; [`ZCodeToolState`] (on `status`) and
//!   [`ZCodeMessagePart`] (on `type`) have their fields inline, except the timeline part, which
//!   is the struct [`ZCodeTimelinePart`] without its `type`.
//! - Literal fields of standalone objects are one-variant enums; `.nullable().optional()` fields
//!   are `zc_json::Maybe`.
//! - Records of unknown values are `serde_json::Map`; `tools` (a record of booleans) is a
//!   `BTreeMap`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_schema::{
    Schema, array, boolean, discriminated_union, enum_, literal, number, object, record, string,
    unknown,
};

use super::model_selection::{ModelSelection, model_selection_schema};

fn non_empty_string() -> Schema {
    string().trim().min(1)
}

fn json_object_schema() -> Schema {
    record(string(), unknown())
}

fn timestamp_ms_schema() -> Schema {
    number().int().nonnegative()
}

fn non_negative_int() -> Schema {
    number().int().nonnegative()
}

/// A JSON object of unknown values.
pub type JsonObject = Map<String, Value>;

/// How a client receives deliveries.
pub fn zcode_delivery_kind_schema() -> Schema {
    enum_(&["desktop-continuous", "web-remote-replayable"])
}

/// The type inferred from [`zcode_delivery_kind_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ZCodeDeliveryKind {
    /// `"desktop-continuous"`
    DesktopContinuous,
    /// `"web-remote-replayable"`
    WebRemoteReplayable,
}

/// Who sees a message.
pub fn zcode_message_visibility_schema() -> Schema {
    enum_(&["user-visible", "model-only"])
}

/// The type inferred from [`zcode_message_visibility_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ZCodeMessageVisibility {
    /// `"user-visible"`
    UserVisible,
    /// `"model-only"`
    ModelOnly,
}

/// The sources of synthetic user messages.
pub fn zcode_synthetic_user_message_source_schema() -> Schema {
    enum_(&[
        "agent_listing_delta",
        "background_task",
        "fork",
        "goal_state_change",
        "goal-continuation",
        "plugin_reference",
        "bot_topic_context",
        "rewind",
        "selection_side_chat",
        "subagent",
        // A child reply is persisted as a model-only synthetic user message; the load-bearing
        // message schema shared by app and agent must use the same source vocabulary as the CLI
        // contracts.
        "subagent_message",
        "todo_reminder",
        // The source of the launch turn when the hub starts a workflow directly; the same
        // vocabulary as SYNTHETIC_USER_MESSAGE_SOURCES of the contracts, or the v3 mapper fails
        // tsc when it narrows the source.
        "workflow_launch",
        "shared_context",
    ])
}

/// The type inferred from [`zcode_synthetic_user_message_source_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeSyntheticUserMessageSource {
    /// `"agent_listing_delta"`
    #[serde(rename = "agent_listing_delta")]
    AgentListingDelta,
    /// `"background_task"`
    #[serde(rename = "background_task")]
    BackgroundTask,
    /// `"fork"`
    #[serde(rename = "fork")]
    Fork,
    /// `"goal_state_change"`
    #[serde(rename = "goal_state_change")]
    GoalStateChange,
    /// `"goal-continuation"`
    #[serde(rename = "goal-continuation")]
    GoalContinuation,
    /// `"plugin_reference"`
    #[serde(rename = "plugin_reference")]
    PluginReference,
    /// `"bot_topic_context"`
    #[serde(rename = "bot_topic_context")]
    BotTopicContext,
    /// `"rewind"`
    #[serde(rename = "rewind")]
    Rewind,
    /// `"selection_side_chat"`
    #[serde(rename = "selection_side_chat")]
    SelectionSideChat,
    /// `"subagent"`
    #[serde(rename = "subagent")]
    Subagent,
    /// `"subagent_message"`
    #[serde(rename = "subagent_message")]
    SubagentMessage,
    /// `"todo_reminder"`
    #[serde(rename = "todo_reminder")]
    TodoReminder,
    /// `"workflow_launch"`
    #[serde(rename = "workflow_launch")]
    WorkflowLaunch,
    /// `"shared_context"`
    #[serde(rename = "shared_context")]
    SharedContext,
}

/// The workspace a session belongs to.
pub fn zcode_workspace_ref_schema() -> Schema {
    object([
        ("workspacePath", non_empty_string()),
        ("workspaceIdentity", non_empty_string().optional()),
        ("remoteSessionId", non_empty_string().optional()),
        ("workspaceKey", non_empty_string()),
    ])
    .strict()
}

/// The type inferred from [`zcode_workspace_ref_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceRef {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The workspace key.
    pub workspace_key: String,
}

/// The decisions of a permission response.
pub fn zcode_permission_decision_schema() -> Schema {
    enum_(&["allow", "deny", "escalate", "modify"])
}

/// The type inferred from [`zcode_permission_decision_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodePermissionDecision {
    /// `"allow"`
    Allow,
    /// `"deny"`
    Deny,
    /// `"escalate"`
    Escalate,
    /// `"modify"`
    Modify,
}

/// The behaviours of a permission rule.
pub fn zcode_permission_rule_behavior_schema() -> Schema {
    enum_(&["allow", "deny", "ask"])
}

/// The type inferred from [`zcode_permission_rule_behavior_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodePermissionRuleBehavior {
    /// `"allow"`
    Allow,
    /// `"deny"`
    Deny,
    /// `"ask"`
    Ask,
}

/// Backward-compatible wire/storage key interpreted only for trusted official CUA tools.
pub const OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME: &str = "zcode:permission-capability:official_cua";

/// The stable optionId of the third option "Refine" (deny with change notes) of the workflow
/// run confirmation. The synthesised option of the CLI v4 projection, the broker answer mapping
/// and the GUI special case share this constant; the option is offered only on the v4 path.
pub const WORKFLOW_REFINE_PERMISSION_OPTION_ID: &str = "workflowRefine";

/// One permission rule.
pub fn zcode_permission_rule_value_schema() -> Schema {
    object([
        ("toolName", non_empty_string()),
        ("ruleContent", string().optional()),
    ])
    .strict()
}

/// The type inferred from [`zcode_permission_rule_value_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePermissionRuleValue {
    /// The tool.
    pub tool_name: String,
    /// The rule content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_content: Option<String>,
}

/// A permission update that adds rules.
pub fn zcode_permission_update_schema() -> Schema {
    object([
        ("type", literal("addRules")),
        ("behavior", zcode_permission_rule_behavior_schema()),
        ("rules", array(zcode_permission_rule_value_schema()).min(1)),
    ])
    .strict()
}

/// The literal `type: "addRules"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodePermissionUpdateType {
    /// `"addRules"`
    #[default]
    #[serde(rename = "addRules")]
    AddRules,
}

/// The type inferred from [`zcode_permission_update_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodePermissionUpdate {
    /// Always `"addRules"`.
    #[serde(rename = "type")]
    pub type_: ZCodePermissionUpdateType,
    /// The behaviour of the rules.
    pub behavior: ZCodePermissionRuleBehavior,
    /// The rules (at least one).
    pub rules: Vec<ZCodePermissionRuleValue>,
}

/// The answer to a permission request.
pub fn zcode_permission_response_schema() -> Schema {
    object([
        ("decision", zcode_permission_decision_schema()),
        ("reason", string().optional()),
        ("modifiedInput", unknown().optional()),
        (
            "permissionUpdates",
            array(zcode_permission_update_schema()).optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`zcode_permission_response_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePermissionResponse {
    /// The decision.
    pub decision: ZCodePermissionDecision,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The modified tool input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_input: Option<Value>,
    /// Rules to add.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_updates: Option<Vec<ZCodePermissionUpdate>>,
}

/// The session modes.
pub fn zcode_session_mode_schema() -> Schema {
    enum_(&["plan", "build", "edit", "yolo", "guarded", "auto"])
}

/// The type inferred from [`zcode_session_mode_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeSessionMode {
    /// `"plan"`
    Plan,
    /// `"build"`
    Build,
    /// `"edit"`
    Edit,
    /// `"yolo"`
    Yolo,
    /// `"guarded"`
    Guarded,
    /// `"auto"`
    Auto,
}

/// The session statuses.
pub fn zcode_session_status_schema() -> Schema {
    enum_(&["idle", "running", "waiting", "paused", "completed", "error"])
}

/// The type inferred from [`zcode_session_status_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeSessionStatus {
    /// `"idle"`
    Idle,
    /// `"running"`
    Running,
    /// `"waiting"`
    Waiting,
    /// `"paused"`
    Paused,
    /// `"completed"`
    Completed,
    /// `"error"`
    Error,
}

/// The session kinds.
pub fn zcode_session_kind_schema() -> Schema {
    enum_(&[
        "interactive",
        "fork",
        "selection_side_chat",
        "workflow_parent",
        "workflow_child",
        "subagent_child",
        "nested_workflow_child",
    ])
}

/// The type inferred from [`zcode_session_kind_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeSessionKind {
    /// `"interactive"`
    Interactive,
    /// `"fork"`
    Fork,
    /// `"selection_side_chat"`
    SelectionSideChat,
    /// `"workflow_parent"`
    WorkflowParent,
    /// `"workflow_child"`
    WorkflowChild,
    /// `"subagent_child"`
    SubagentChild,
    /// `"nested_workflow_child"`
    NestedWorkflowChild,
}

/// Fix: recognising only subagent_child missed the parent ownership and the hidden index rules
/// of workflow and side-chat sessions. fork and workflow_parent are independent tasks; even with
/// a parentSessionId they must not rewrite the project along the parent chain.
pub fn is_auxiliary_session_kind(kind: Option<&str>) -> bool {
    is_readonly_agent_session_kind(kind) || kind == Some("selection_side_chat")
}

/// A side chat can take more input; only child sessions driven by an agent or a workflow are
/// read-only to the user.
pub fn is_readonly_agent_session_kind(kind: Option<&str>) -> bool {
    matches!(
        kind,
        Some("subagent_child" | "workflow_child" | "nested_workflow_child")
    )
}

/// The goal (target) of a session.
pub fn zcode_session_goal_schema() -> Schema {
    object([
        ("sessionId", non_empty_string()),
        ("targetId", non_empty_string()),
        ("objective", non_empty_string()),
        // Session targets persisted by older versions have no summaryTitle; reading a
        // historical snapshot fills in null so old sessions still restore.
        (
            "summaryTitle",
            string().min(1).nullable().default_(Value::Null),
        ),
        (
            "status",
            enum_(&["active", "paused", "budget_limited", "complete"]),
        ),
        ("tokenBudget", number().int().positive().nullable()),
        ("tokensUsed", non_negative_int()),
        ("timeUsedSeconds", non_negative_int()),
        ("activeInputId", non_empty_string().nullable().optional()),
        (
            "activeRunStartedAtMs",
            timestamp_ms_schema().nullable().optional(),
        ),
        (
            "activeRunLastSeenAtMs",
            timestamp_ms_schema().nullable().optional(),
        ),
        ("createdAt", timestamp_ms_schema()),
        ("updatedAt", timestamp_ms_schema()),
    ])
    .strict()
}

/// The status of a session goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeSessionGoalStatus {
    /// `"active"`
    Active,
    /// `"paused"`
    Paused,
    /// `"budget_limited"`
    BudgetLimited,
    /// `"complete"`
    Complete,
}

/// The type inferred from [`zcode_session_goal_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionGoal {
    /// The session.
    pub session_id: String,
    /// The goal id.
    pub target_id: String,
    /// The objective.
    pub objective: String,
    /// The summary title, `null` for older goals.
    #[serde(default)]
    pub summary_title: Option<String>,
    /// The status.
    pub status: ZCodeSessionGoalStatus,
    /// The token budget, `null` for none.
    pub token_budget: Option<u64>,
    /// Tokens used.
    pub tokens_used: u64,
    /// Seconds used.
    pub time_used_seconds: u64,
    /// The input running the goal.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub active_input_id: Maybe<String>,
    /// When the active run started.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub active_run_started_at_ms: Maybe<u64>,
    /// When the active run was last seen.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub active_run_last_seen_at_ms: Maybe<u64>,
    /// When the goal was created.
    pub created_at: u64,
    /// When the goal was updated.
    pub updated_at: u64,
}

/// The verdict of a goal verification.
pub fn zcode_session_goal_verification_schema() -> Schema {
    object([
        ("nextAction", string().nullable().optional()),
        ("passed", boolean()),
        ("reason", string()),
    ])
    .strict()
}

/// The type inferred from [`zcode_session_goal_verification_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionGoalVerification {
    /// The next action.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub next_action: Maybe<String>,
    /// Whether the goal passed.
    pub passed: bool,
    /// Why.
    pub reason: String,
}

/// A goal verification entry of the timeline.
pub fn zcode_session_goal_verification_timeline_schema() -> Schema {
    object([
        ("version", literal(1)),
        ("kind", literal("synthetic")),
        ("type", literal("goal_verification")),
        ("display", literal("separator")),
        ("targetId", non_empty_string()),
        ("verificationId", non_empty_string()),
        (
            "status",
            enum_(&["started", "completed", "failed_closed", "cancelled"]),
        ),
        (
            "verification",
            zcode_session_goal_verification_schema().optional(),
        ),
        ("goalIteration", number().int().positive().optional()),
        ("anchorAssistantMessageId", non_empty_string().optional()),
        ("anchorTurnId", non_empty_string().optional()),
        ("startedAt", timestamp_ms_schema().optional()),
        ("updatedAt", timestamp_ms_schema()),
    ])
    .strict()
}

/// The literal `kind: "synthetic"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeTimelineSyntheticKind {
    /// `"synthetic"`
    #[default]
    #[serde(rename = "synthetic")]
    Synthetic,
}

/// The literal `type: "goal_verification"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeGoalVerificationTimelineType {
    /// `"goal_verification"`
    #[default]
    #[serde(rename = "goal_verification")]
    GoalVerification,
}

/// The literal `display: "separator"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeSeparatorDisplay {
    /// `"separator"`
    #[default]
    #[serde(rename = "separator")]
    Separator,
}

/// The status of a goal verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeGoalVerificationStatus {
    /// `"started"`
    Started,
    /// `"completed"`
    Completed,
    /// `"failed_closed"`
    FailedClosed,
    /// `"cancelled"`
    Cancelled,
}

/// The type inferred from [`zcode_session_goal_verification_timeline_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionGoalVerificationTimeline {
    /// Always 1.
    pub version: i64,
    /// Always `"synthetic"`.
    pub kind: ZCodeTimelineSyntheticKind,
    /// Always `"goal_verification"`.
    #[serde(rename = "type")]
    pub type_: ZCodeGoalVerificationTimelineType,
    /// Always `"separator"`.
    pub display: ZCodeSeparatorDisplay,
    /// The goal.
    pub target_id: String,
    /// The verification.
    pub verification_id: String,
    /// The status.
    pub status: ZCodeGoalVerificationStatus,
    /// The verdict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<ZCodeSessionGoalVerification>,
    /// The goal iteration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_iteration: Option<u64>,
    /// The anchor assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_assistant_message_id: Option<String>,
    /// The anchor turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_turn_id: Option<String>,
    /// When it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    /// When it was updated.
    pub updated_at: u64,
}

/// The information of a session.
pub fn zcode_session_info_schema() -> Schema {
    object([
        ("sessionId", non_empty_string()),
        ("workspace", zcode_workspace_ref_schema()),
        ("parentSessionId", non_empty_string().optional()),
        ("traceId", non_empty_string().optional()),
        ("sessionKind", zcode_session_kind_schema()),
        ("title", string()),
        (
            "titleSource",
            enum_(&["default", "first_input", "generated", "custom"]).optional(),
        ),
        ("mode", zcode_session_mode_schema()),
        ("status", zcode_session_status_schema()),
        ("model", model_selection_schema().optional()),
        ("target", zcode_session_goal_schema().nullable().optional()),
        ("createdAt", timestamp_ms_schema()),
        ("updatedAt", timestamp_ms_schema()),
    ])
    .strict()
}

/// Where a session title comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeSessionTitleSource {
    /// `"default"`
    Default,
    /// `"first_input"`
    FirstInput,
    /// `"generated"`
    Generated,
    /// `"custom"`
    Custom,
}

/// The type inferred from [`zcode_session_info_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionInfo {
    /// The session.
    pub session_id: String,
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The parent session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    /// The trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// The session kind.
    pub session_kind: ZCodeSessionKind,
    /// The title.
    pub title: String,
    /// Where the title comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_source: Option<ZCodeSessionTitleSource>,
    /// The mode.
    pub mode: ZCodeSessionMode,
    /// The status.
    pub status: ZCodeSessionStatus,
    /// The model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelSelection>,
    /// The goal.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub target: Maybe<ZCodeSessionGoal>,
    /// When the session was created.
    pub created_at: u64,
    /// When the session was updated.
    pub updated_at: u64,
}

/// Where an interaction request comes from (a subagent).
pub fn zcode_interaction_request_origin_schema() -> Schema {
    object([
        ("kind", literal("subagent")),
        ("agentId", non_empty_string()),
        ("agentType", non_empty_string()),
        ("childSessionId", non_empty_string()),
        ("childTurnId", non_empty_string().optional()),
        ("description", string().optional()),
        ("parentSessionId", non_empty_string()),
        ("parentToolCallId", non_empty_string().optional()),
        ("parentTurnId", non_empty_string().optional()),
    ])
    .strict()
}

/// The literal `kind: "subagent"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeInteractionRequestOriginKind {
    /// `"subagent"`
    #[default]
    #[serde(rename = "subagent")]
    Subagent,
}

/// The type inferred from [`zcode_interaction_request_origin_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeInteractionRequestOrigin {
    /// Always `"subagent"`.
    pub kind: ZCodeInteractionRequestOriginKind,
    /// The agent.
    pub agent_id: String,
    /// The agent type.
    pub agent_type: String,
    /// The child session.
    pub child_session_id: String,
    /// The child turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_turn_id: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The parent session.
    pub parent_session_id: String,
    /// The parent tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<String>,
    /// The parent turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_turn_id: Option<String>,
}

fn message_time_schema() -> Schema {
    object([
        ("created", timestamp_ms_schema()),
        ("completed", timestamp_ms_schema().optional()),
    ])
    .strict()
}

/// The type of `messageTimeSchema`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeMessageTime {
    /// When the message was created.
    pub created: u64,
    /// When it completed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed: Option<u64>,
}

/// Token usage.
pub fn zcode_token_usage_schema() -> Schema {
    object([
        ("total", non_negative_int().optional()),
        ("input", non_negative_int()),
        ("output", non_negative_int()),
        ("reasoning", non_negative_int()),
        (
            "cache",
            object([("read", non_negative_int()), ("write", non_negative_int())]).strict(),
        ),
    ])
    .strict()
}

/// Cache token usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeTokenCacheUsage {
    /// Tokens read from the cache.
    pub read: u64,
    /// Tokens written to the cache.
    pub write: u64,
}

/// The type inferred from [`zcode_token_usage_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeTokenUsage {
    /// Total tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// Input tokens.
    pub input: u64,
    /// Output tokens.
    pub output: u64,
    /// Reasoning tokens.
    pub reasoning: u64,
    /// Cache usage.
    pub cache: ZCodeTokenCacheUsage,
}

/// The semantics of a message.
pub fn zcode_message_semantics_schema() -> Schema {
    object([
        (
            "origin",
            enum_(&[
                "real_user",
                "agent_runtime",
                "system",
                "migration",
                "import",
            ]),
        ),
        (
            "kind",
            enum_(&[
                "user_prompt",
                "slash_command",
                "system_reminder",
                "background_notification",
                "subagent_notification",
                "todo_reminder",
                "rewind_notice",
                "fork_notice",
                "timeline_event",
                "compact_summary",
                "shared_context",
                "assistant_response",
            ]),
        ),
        ("source", string().optional()),
        ("commandName", string().optional()),
        ("uiVisibility", enum_(&["visible", "hidden", "debug"])),
        ("providerVisibility", enum_(&["visible", "hidden"])),
        ("transcriptVisibility", enum_(&["visible", "hidden"])),
    ])
    .strict()
}

/// Where a message originates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeMessageOrigin {
    /// `"real_user"`
    RealUser,
    /// `"agent_runtime"`
    AgentRuntime,
    /// `"system"`
    System,
    /// `"migration"`
    Migration,
    /// `"import"`
    Import,
}

/// The semantic kind of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeMessageSemanticKind {
    /// `"user_prompt"`
    UserPrompt,
    /// `"slash_command"`
    SlashCommand,
    /// `"system_reminder"`
    SystemReminder,
    /// `"background_notification"`
    BackgroundNotification,
    /// `"subagent_notification"`
    SubagentNotification,
    /// `"todo_reminder"`
    TodoReminder,
    /// `"rewind_notice"`
    RewindNotice,
    /// `"fork_notice"`
    ForkNotice,
    /// `"timeline_event"`
    TimelineEvent,
    /// `"compact_summary"`
    CompactSummary,
    /// `"shared_context"`
    SharedContext,
    /// `"assistant_response"`
    AssistantResponse,
}

/// The UI visibility of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeUiVisibility {
    /// `"visible"`
    Visible,
    /// `"hidden"`
    Hidden,
    /// `"debug"`
    Debug,
}

/// The provider or transcript visibility of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeVisibility {
    /// `"visible"`
    Visible,
    /// `"hidden"`
    Hidden,
}

/// The type inferred from [`zcode_message_semantics_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMessageSemantics {
    /// The origin.
    pub origin: ZCodeMessageOrigin,
    /// The kind.
    pub kind: ZCodeMessageSemanticKind,
    /// The source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The slash command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_name: Option<String>,
    /// The UI visibility.
    pub ui_visibility: ZCodeUiVisibility,
    /// The provider visibility.
    pub provider_visibility: ZCodeVisibility,
    /// The transcript visibility.
    pub transcript_visibility: ZCodeVisibility,
}

/// The information of a user message.
pub fn zcode_user_message_info_schema() -> Schema {
    object([
        ("messageId", non_empty_string()),
        ("sessionId", non_empty_string()),
        ("role", literal("user")),
        ("time", message_time_schema()),
        ("agent", non_empty_string()),
        // Old messages, or synthetic messages without a bound session, may have no request
        // source; the default model is never written in instead.
        ("model", model_selection_schema().optional()),
        ("system", string().optional()),
        ("tools", record(string(), boolean()).optional()),
        ("synthetic", boolean().optional()),
        (
            "source",
            zcode_synthetic_user_message_source_schema().optional(),
        ),
        ("visibility", zcode_message_visibility_schema().optional()),
        ("semantics", zcode_message_semantics_schema().optional()),
        ("metadata", json_object_schema().optional()),
    ])
    .strict()
}

/// The type inferred from [`zcode_user_message_info_schema`] without its `role`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeUserMessageInfo {
    /// The message.
    pub message_id: String,
    /// The session.
    pub session_id: String,
    /// The times.
    pub time: ZCodeMessageTime,
    /// The agent.
    pub agent: String,
    /// The model selection of the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelSelection>,
    /// The system prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    /// The tools enabled per name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<BTreeMap<String, bool>>,
    /// Whether the message is synthetic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synthetic: Option<bool>,
    /// The synthetic source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ZCodeSyntheticUserMessageSource>,
    /// Who sees the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<ZCodeMessageVisibility>,
    /// The semantics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantics: Option<ZCodeMessageSemantics>,
    /// Metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<JsonObject>,
}

/// The information of an assistant message.
pub fn zcode_assistant_message_info_schema() -> Schema {
    object([
        ("messageId", non_empty_string()),
        ("sessionId", non_empty_string()),
        ("role", literal("assistant")),
        ("time", message_time_schema()),
        ("parentMessageId", non_empty_string()),
        ("agent", non_empty_string()),
        ("model", model_selection_schema().optional()),
        (
            "path",
            object([("cwd", non_empty_string()), ("root", non_empty_string())]).strict(),
        ),
        ("cost", number().nonnegative()),
        ("tokens", zcode_token_usage_schema()),
        ("finish", string().optional()),
        ("error", json_object_schema().optional()),
        ("semantics", zcode_message_semantics_schema().optional()),
        ("structured", unknown().optional()),
    ])
    .strict()
}

/// The paths of an assistant message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeAssistantMessagePath {
    /// The working directory.
    pub cwd: String,
    /// The project root.
    pub root: String,
}

/// The type inferred from [`zcode_assistant_message_info_schema`] without its `role`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAssistantMessageInfo {
    /// The message.
    pub message_id: String,
    /// The session.
    pub session_id: String,
    /// The times.
    pub time: ZCodeMessageTime,
    /// The user message it answers.
    pub parent_message_id: String,
    /// The agent.
    pub agent: String,
    /// The model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelSelection>,
    /// The paths.
    pub path: ZCodeAssistantMessagePath,
    /// The cost.
    pub cost: f64,
    /// The token usage.
    pub tokens: ZCodeTokenUsage,
    /// The finish reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonObject>,
    /// The semantics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantics: Option<ZCodeMessageSemantics>,
    /// Structured output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured: Option<Value>,
}

/// The information of a message, by `role`.
pub fn zcode_message_info_schema() -> Schema {
    discriminated_union(
        "role",
        vec![
            zcode_user_message_info_schema(),
            zcode_assistant_message_info_schema(),
        ],
    )
}

/// The type inferred from [`zcode_message_info_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role")]
pub enum ZCodeMessageInfo {
    /// `role: "user"`
    #[serde(rename = "user")]
    User(ZCodeUserMessageInfo),
    /// `role: "assistant"`
    #[serde(rename = "assistant")]
    Assistant(ZCodeAssistantMessageInfo),
}

fn part_base_schema() -> Schema {
    object([
        ("partId", non_empty_string()),
        ("sessionId", non_empty_string()),
        ("messageId", non_empty_string()),
    ])
}

/// The state of a tool part, by `status`.
pub fn zcode_tool_state_schema() -> Schema {
    discriminated_union(
        "status",
        vec![
            object([
                ("status", literal("pending")),
                ("input", json_object_schema()),
                ("raw", string()),
            ])
            .strict(),
            object([
                ("status", literal("running")),
                ("input", json_object_schema()),
                ("title", string().optional()),
                ("metadata", json_object_schema().optional()),
                ("startedAt", timestamp_ms_schema()),
            ])
            .strict(),
            object([
                ("status", literal("completed")),
                ("input", json_object_schema()),
                ("output", string()),
                ("title", string()),
                ("metadata", json_object_schema()),
                ("startedAt", timestamp_ms_schema()),
                ("completedAt", timestamp_ms_schema()),
            ])
            .strict(),
            object([
                ("status", literal("error")),
                ("input", json_object_schema()),
                ("error", string()),
                ("metadata", json_object_schema().optional()),
                ("startedAt", timestamp_ms_schema()),
                ("completedAt", timestamp_ms_schema()),
            ])
            .strict(),
        ],
    )
}

/// The type inferred from [`zcode_tool_state_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all_fields = "camelCase")]
pub enum ZCodeToolState {
    /// `status: "pending"`
    #[serde(rename = "pending")]
    Pending {
        /// The input so far.
        input: JsonObject,
        /// The raw input text.
        raw: String,
    },
    /// `status: "running"`
    #[serde(rename = "running")]
    Running {
        /// The input.
        input: JsonObject,
        /// The title.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        metadata: Option<JsonObject>,
        /// When it started.
        started_at: u64,
    },
    /// `status: "completed"`
    #[serde(rename = "completed")]
    Completed {
        /// The input.
        input: JsonObject,
        /// The output.
        output: String,
        /// The title.
        title: String,
        /// Metadata.
        metadata: JsonObject,
        /// When it started.
        started_at: u64,
        /// When it completed.
        completed_at: u64,
    },
    /// `status: "error"`
    #[serde(rename = "error")]
    Error {
        /// The input.
        input: JsonObject,
        /// The error.
        error: String,
        /// Metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        metadata: Option<JsonObject>,
        /// When it started.
        started_at: u64,
        /// When it failed.
        completed_at: u64,
    },
}

fn zcode_timeline_model_selection_schema() -> Schema {
    model_selection_schema().extend([("label", string().optional())])
}

fn zcode_timeline_part_time_schema() -> Schema {
    object([
        ("start", timestamp_ms_schema().optional()),
        ("end", timestamp_ms_schema().optional()),
    ])
    .strict()
}

/// A timeline part (separators and worklog entries).
pub fn zcode_timeline_part_schema() -> Schema {
    part_base_schema()
        .extend([
            ("type", literal("timeline")),
            (
                "timelineType",
                enum_(&[
                    "context_compaction",
                    "goal_verification",
                    "session_fork",
                    "model_change",
                ]),
            ),
            ("display", enum_(&["separator", "worklog"])),
            ("status", string().optional()),
            ("anchorMessageId", non_empty_string().optional()),
            ("anchorTurnId", non_empty_string().optional()),
            ("time", zcode_timeline_part_time_schema().optional()),
            ("operationId", string().optional()),
            (
                "trigger",
                enum_(&["manual", "auto", "partial", "reactive", "session_memory"]).optional(),
            ),
            (
                "phase",
                enum_(&["standalone_turn", "pre_request", "mid_turn", "reactive"]).optional(),
            ),
            ("compactReason", string().optional()),
            ("boundaryId", string().optional()),
            ("summaryMessageId", non_empty_string().optional()),
            ("preCompactTokenCount", non_negative_int().optional()),
            ("postCompactTokenCount", non_negative_int().optional()),
            ("truePostCompactTokenCount", non_negative_int().optional()),
            ("attempt", non_negative_int().optional()),
            ("maxAttempts", non_negative_int().optional()),
            ("reason", string().optional()),
            ("targetId", string().optional()),
            ("verificationId", string().optional()),
            ("goalIteration", non_negative_int().optional()),
            (
                "verification",
                object([
                    ("passed", boolean()),
                    ("reason", string()),
                    ("nextAction", string().nullable().optional()),
                ])
                .strict()
                .optional(),
            ),
            ("parentSessionId", non_empty_string().optional()),
            ("targetMessageId", non_empty_string().optional()),
            ("targetCheckpointId", string().optional()),
            ("restoredFileCount", non_negative_int().optional()),
            (
                "fromModel",
                zcode_timeline_model_selection_schema().optional(),
            ),
            (
                "toModel",
                zcode_timeline_model_selection_schema()
                    .extend([("label", non_empty_string())])
                    .optional(),
            ),
        ])
        .strict()
}

/// The kind of a timeline part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeTimelineType {
    /// `"context_compaction"`
    ContextCompaction,
    /// `"goal_verification"`
    GoalVerification,
    /// `"session_fork"`
    SessionFork,
    /// `"model_change"`
    ModelChange,
}

/// How a timeline part is displayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeTimelineDisplay {
    /// `"separator"`
    Separator,
    /// `"worklog"`
    Worklog,
}

/// What triggered a compaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeCompactionTrigger {
    /// `"manual"`
    Manual,
    /// `"auto"`
    Auto,
    /// `"partial"`
    Partial,
    /// `"reactive"`
    Reactive,
    /// `"session_memory"`
    SessionMemory,
}

/// When a compaction ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeCompactionPhase {
    /// `"standalone_turn"`
    StandaloneTurn,
    /// `"pre_request"`
    PreRequest,
    /// `"mid_turn"`
    MidTurn,
    /// `"reactive"`
    Reactive,
}

/// The times of a timeline part.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeTimelinePartTime {
    /// The start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u64>,
    /// The end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
}

/// The verdict of a goal verification timeline part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTimelineVerification {
    /// Whether the goal passed.
    pub passed: bool,
    /// Why.
    pub reason: String,
    /// The next action.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub next_action: Maybe<String>,
}

/// A model selection with a display label (`zcodeTimelineModelSelectionSchema`; `label` is
/// required on `toModel`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTimelineModelSelection {
    /// The provider id.
    pub provider_id: String,
    /// The model id.
    pub model_id: String,
    /// The selection options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<super::model_selection::ModelSelectionOptions>,
    /// The display label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The type inferred from [`zcode_timeline_part_schema`] without its `type`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTimelinePart {
    /// The part.
    pub part_id: String,
    /// The session.
    pub session_id: String,
    /// The message.
    pub message_id: String,
    /// The timeline kind.
    pub timeline_type: ZCodeTimelineType,
    /// How it is displayed.
    pub display: ZCodeTimelineDisplay,
    /// The status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The anchor message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_message_id: Option<String>,
    /// The anchor turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_turn_id: Option<String>,
    /// The times.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<ZCodeTimelinePartTime>,
    /// The operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// What triggered a compaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<ZCodeCompactionTrigger>,
    /// When a compaction ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<ZCodeCompactionPhase>,
    /// Why it compacted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_reason: Option<String>,
    /// The compaction boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary_id: Option<String>,
    /// The summary message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_message_id: Option<String>,
    /// Tokens before compaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_compact_token_count: Option<u64>,
    /// Tokens after compaction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_compact_token_count: Option<u64>,
    /// Tokens after compaction, measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub true_post_compact_token_count: Option<u64>,
    /// The attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u64>,
    /// The attempt limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_attempts: Option<u64>,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The goal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    /// The verification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification_id: Option<String>,
    /// The goal iteration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_iteration: Option<u64>,
    /// The verdict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<ZCodeTimelineVerification>,
    /// The parent session of a fork.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    /// The message a fork or rewind targets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_message_id: Option<String>,
    /// The checkpoint a rewind targets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_checkpoint_id: Option<String>,
    /// Files restored by a rewind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_file_count: Option<u64>,
    /// The model before a change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_model: Option<ZCodeTimelineModelSelection>,
    /// The model after a change (with a label).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_model: Option<ZCodeTimelineModelSelection>,
}

/// One part of a message, by `type`.
pub fn zcode_message_part_schema() -> Schema {
    let base = part_base_schema;
    discriminated_union(
        "type",
        vec![
            base()
                .extend([
                    ("type", literal("text")),
                    ("text", string()),
                    ("synthetic", boolean().optional()),
                    ("ignored", boolean().optional()),
                    ("metadata", json_object_schema().optional()),
                ])
                .strict(),
            base()
                .extend([
                    ("type", literal("reasoning")),
                    ("text", string()),
                    ("metadata", json_object_schema().optional()),
                ])
                .strict(),
            base()
                .extend([
                    ("type", literal("file")),
                    ("mime", non_empty_string()),
                    ("filename", string().optional()),
                    ("url", non_empty_string()),
                    ("metadata", json_object_schema().optional()),
                ])
                .strict(),
            base()
                .extend([
                    ("type", literal("tool")),
                    ("callId", non_empty_string()),
                    ("tool", non_empty_string()),
                    ("state", zcode_tool_state_schema()),
                    ("metadata", json_object_schema().optional()),
                ])
                .strict(),
            base()
                .extend([
                    ("type", literal("step-start")),
                    ("snapshot", string().optional()),
                ])
                .strict(),
            base()
                .extend([
                    ("type", literal("step-finish")),
                    ("reason", string()),
                    ("snapshot", string().optional()),
                    ("cost", number().nonnegative()),
                    ("tokens", zcode_token_usage_schema()),
                ])
                .strict(),
            base()
                .extend([("type", literal("snapshot")), ("snapshot", string())])
                .strict(),
            base()
                .extend([
                    ("type", literal("patch")),
                    ("hash", non_empty_string()),
                    ("files", array(string())),
                ])
                .strict(),
            base()
                .extend([
                    ("type", literal("compaction")),
                    ("auto", boolean()),
                    ("reason", string().optional()),
                    ("summaryMessageId", non_empty_string().optional()),
                    ("metadata", json_object_schema().optional()),
                ])
                .strict(),
            zcode_timeline_part_schema(),
            base()
                .extend([
                    ("type", literal("subagent")),
                    ("prompt", string()),
                    ("description", string()),
                    ("agent", non_empty_string()),
                    ("model", model_selection_schema().optional()),
                    ("command", string().optional()),
                ])
                .strict(),
            base()
                .extend([("type", literal("agent")), ("name", non_empty_string())])
                .strict(),
            base()
                .extend([
                    ("type", literal("retry")),
                    ("attempt", non_negative_int()),
                    ("error", json_object_schema()),
                ])
                .strict(),
        ],
    )
}

/// The type inferred from [`zcode_message_part_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum ZCodeMessagePart {
    /// `type: "text"`
    #[serde(rename = "text")]
    Text {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The text.
        text: String,
        /// Whether the text is synthetic.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        synthetic: Option<bool>,
        /// Whether the text is ignored.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ignored: Option<bool>,
        /// Metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        metadata: Option<JsonObject>,
    },
    /// `type: "reasoning"`
    #[serde(rename = "reasoning")]
    Reasoning {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The reasoning text.
        text: String,
        /// Metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        metadata: Option<JsonObject>,
    },
    /// `type: "file"`
    #[serde(rename = "file")]
    File {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The media type.
        mime: String,
        /// The file name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filename: Option<String>,
        /// The URL.
        url: String,
        /// Metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        metadata: Option<JsonObject>,
    },
    /// `type: "tool"`
    #[serde(rename = "tool")]
    Tool {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The tool call.
        call_id: String,
        /// The tool.
        tool: String,
        /// The tool state.
        state: ZCodeToolState,
        /// Metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        metadata: Option<JsonObject>,
    },
    /// `type: "step-start"`
    #[serde(rename = "step-start")]
    StepStart {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The snapshot.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        snapshot: Option<String>,
    },
    /// `type: "step-finish"`
    #[serde(rename = "step-finish")]
    StepFinish {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The finish reason.
        reason: String,
        /// The snapshot.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        snapshot: Option<String>,
        /// The cost.
        cost: f64,
        /// The token usage.
        tokens: ZCodeTokenUsage,
    },
    /// `type: "snapshot"`
    #[serde(rename = "snapshot")]
    Snapshot {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The snapshot.
        snapshot: String,
    },
    /// `type: "patch"`
    #[serde(rename = "patch")]
    Patch {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The patch hash.
        hash: String,
        /// The files.
        files: Vec<String>,
    },
    /// `type: "compaction"`
    #[serde(rename = "compaction")]
    Compaction {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// Whether it ran automatically.
        auto: bool,
        /// Why.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// The summary message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary_message_id: Option<String>,
        /// Metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        metadata: Option<JsonObject>,
    },
    /// `type: "timeline"`
    #[serde(rename = "timeline")]
    Timeline(Box<ZCodeTimelinePart>),
    /// `type: "subagent"`
    #[serde(rename = "subagent")]
    Subagent {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The prompt.
        prompt: String,
        /// The description.
        description: String,
        /// The agent.
        agent: String,
        /// The model selection.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<ModelSelection>,
        /// The command.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// `type: "agent"`
    #[serde(rename = "agent")]
    Agent {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The agent name.
        name: String,
    },
    /// `type: "retry"`
    #[serde(rename = "retry")]
    Retry {
        /// The part.
        part_id: String,
        /// The session.
        session_id: String,
        /// The message.
        message_id: String,
        /// The attempt.
        attempt: u64,
        /// The error.
        error: JsonObject,
    },
}

/// A message with its parts.
pub fn zcode_message_with_parts_schema() -> Schema {
    object([
        ("info", zcode_message_info_schema()),
        ("parts", array(zcode_message_part_schema())),
    ])
    .strict()
}

/// The type inferred from [`zcode_message_with_parts_schema`].
///
/// Serialized in the key order a parse of the schema outputs: the discriminators `role` and
/// `type` sit at their place in the shape (after `sessionId` / `messageId`), not first as a serde
/// tag would put them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeMessageWithParts {
    /// The message information.
    #[serde(serialize_with = "serialize_message_info")]
    pub info: ZCodeMessageInfo,
    /// The parts.
    #[serde(serialize_with = "serialize_message_parts")]
    pub parts: Vec<ZCodeMessagePart>,
}

/// Moves `key` of a serialized object right after `after` (when both exist).
fn move_key_after(value: Value, key: &str, after: &str) -> Value {
    let Value::Object(map) = value else {
        return value;
    };
    let Some(moved) = map.get(key).cloned() else {
        return Value::Object(map);
    };
    if !map.contains_key(after) {
        return Value::Object(map);
    }
    let mut ordered = Map::new();
    for (name, entry) in map {
        if name == key {
            continue;
        }
        let is_anchor = name == after;
        ordered.insert(name, entry);
        if is_anchor {
            ordered.insert(key.to_string(), moved.clone());
        }
    }
    Value::Object(ordered)
}

fn serialize_message_info<S: serde::Serializer>(
    info: &ZCodeMessageInfo,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let value = serde_json::to_value(info).map_err(serde::ser::Error::custom)?;
    move_key_after(value, "role", "sessionId").serialize(serializer)
}

fn serialize_message_parts<S: serde::Serializer>(
    parts: &[ZCodeMessagePart],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let values = parts
        .iter()
        .map(|part| {
            serde_json::to_value(part)
                .map(|value| move_key_after(value, "type", "messageId"))
                .map_err(serde::ser::Error::custom)
        })
        .collect::<Result<Vec<Value>, S::Error>>()?;
    values.serialize(serializer)
}

/// The status of an API retry.
pub fn zcode_session_api_retry_status_schema() -> Schema {
    object([
        ("kind", literal("api_retry")),
        ("attempt", number().int().positive()),
        ("maxRetries", non_negative_int()),
        ("retryDelayMs", non_negative_int()),
        ("errorStatus", non_negative_int().nullable()),
        ("error", string()),
    ])
    .strict()
}

/// The literal `kind: "api_retry"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeSessionApiRetryKind {
    /// `"api_retry"`
    #[default]
    #[serde(rename = "api_retry")]
    ApiRetry,
}

/// The type inferred from [`zcode_session_api_retry_status_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionApiRetryStatus {
    /// Always `"api_retry"`.
    pub kind: ZCodeSessionApiRetryKind,
    /// The attempt.
    pub attempt: u64,
    /// The retry limit.
    pub max_retries: u64,
    /// The delay before the retry.
    pub retry_delay_ms: u64,
    /// The HTTP status, `null` when none.
    pub error_status: Option<u64>,
    /// The error.
    pub error: String,
}

/// The cache usage of the session context.
pub fn zcode_session_context_cache_usage_schema() -> Schema {
    object([
        ("inputTokens", non_negative_int()),
        ("cacheReadTokens", non_negative_int()),
        ("cacheWriteTokens", non_negative_int()),
        (
            "latestHitRate",
            number().nonnegative().nullable().optional(),
        ),
        ("hitRateRequestCount", non_negative_int().optional()),
        ("totalInputTokens", non_negative_int().optional()),
        ("totalCacheReadTokens", non_negative_int().optional()),
        ("totalCacheWriteTokens", non_negative_int().optional()),
        ("hitRate", number().nonnegative().nullable()),
    ])
    .strict()
}

/// The type inferred from [`zcode_session_context_cache_usage_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionContextCacheUsage {
    /// Input tokens.
    pub input_tokens: u64,
    /// Tokens read from the cache.
    pub cache_read_tokens: u64,
    /// Tokens written to the cache.
    pub cache_write_tokens: u64,
    /// The latest hit rate.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub latest_hit_rate: Maybe<f64>,
    /// Requests counted in the hit rate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_rate_request_count: Option<u64>,
    /// Total input tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_input_tokens: Option<u64>,
    /// Total tokens read from the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_cache_read_tokens: Option<u64>,
    /// Total tokens written to the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_cache_write_tokens: Option<u64>,
    /// The hit rate, `null` when unknown.
    pub hit_rate: Option<f64>,
}

/// The sources of the context usage breakdown.
pub fn zcode_context_usage_breakdown_source_schema() -> Schema {
    enum_(&[
        "system_prompt",
        "meta_user_context",
        "skills",
        "tool_prompt",
        "system_tool_schemas",
        "mcp_tool_schemas",
        "messages",
    ])
}

/// The type inferred from [`zcode_context_usage_breakdown_source_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeContextUsageBreakdownSource {
    /// `"system_prompt"`
    SystemPrompt,
    /// `"meta_user_context"`
    MetaUserContext,
    /// `"skills"`
    Skills,
    /// `"tool_prompt"`
    ToolPrompt,
    /// `"system_tool_schemas"`
    SystemToolSchemas,
    /// `"mcp_tool_schemas"`
    McpToolSchemas,
    /// `"messages"`
    Messages,
}

/// One item of the context usage breakdown.
pub fn zcode_context_usage_breakdown_item_schema() -> Schema {
    object([
        ("source", zcode_context_usage_breakdown_source_schema()),
        ("chars", non_negative_int()),
    ])
    .strict()
}

/// The type inferred from [`zcode_context_usage_breakdown_item_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeContextUsageBreakdownItem {
    /// The source.
    pub source: ZCodeContextUsageBreakdownSource,
    /// Its size in characters.
    pub chars: u64,
}

/// The context usage breakdown.
pub fn zcode_context_usage_breakdown_schema() -> Schema {
    array(zcode_context_usage_breakdown_item_schema())
}

/// The context usage of a session.
pub fn zcode_session_context_usage_schema() -> Schema {
    object([
        ("used", non_negative_int()),
        ("size", number().int().positive()),
        (
            "cost",
            object([
                ("amount", number().nonnegative()),
                ("currency", non_empty_string()),
            ])
            .strict()
            .nullable()
            .optional(),
        ),
        (
            "cache",
            zcode_session_context_cache_usage_schema().optional(),
        ),
        (
            "breakdown",
            zcode_context_usage_breakdown_schema().optional(),
        ),
    ])
    .strict()
}

/// The cost of the session context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeSessionContextCost {
    /// The amount.
    pub amount: f64,
    /// The currency.
    pub currency: String,
}

/// The type inferred from [`zcode_session_context_usage_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeSessionContextUsage {
    /// Tokens used.
    pub used: u64,
    /// The context size.
    pub size: u64,
    /// The cost.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub cost: Maybe<ZCodeSessionContextCost>,
    /// The cache usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<ZCodeSessionContextCacheUsage>,
    /// The breakdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breakdown: Option<Vec<ZCodeContextUsageBreakdownItem>>,
}

/// The runtime state of a session.
pub fn zcode_session_runtime_state_schema() -> Schema {
    object([
        ("eventSeq", non_negative_int()),
        ("stateRevision", non_negative_int()),
        ("deliveryKind", zcode_delivery_kind_schema().optional()),
        ("activeTurnId", non_empty_string().optional()),
        (
            "activeTurnKind",
            enum_(&["regular", "compact", "rewind"]).optional(),
        ),
        ("pendingRequestIds", array(non_empty_string())),
        (
            "apiRetry",
            zcode_session_api_retry_status_schema()
                .nullable()
                .optional(),
        ),
        (
            "contextUsage",
            zcode_session_context_usage_schema().optional(),
        ),
        (
            "goalVerifications",
            array(zcode_session_goal_verification_schema()).optional(),
        ),
        (
            "goalVerificationTimeline",
            array(zcode_session_goal_verification_timeline_schema()).optional(),
        ),
    ])
    .strict()
}

/// The kind of the active turn (`NonNullable<ZCodeSessionRuntimeState["activeTurnKind"]>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeSessionActiveTurnKind {
    /// `"regular"`
    Regular,
    /// `"compact"`
    Compact,
    /// `"rewind"`
    Rewind,
}

/// The type inferred from [`zcode_session_runtime_state_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionRuntimeState {
    /// The event sequence.
    pub event_seq: u64,
    /// The state revision.
    pub state_revision: u64,
    /// The delivery kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_kind: Option<ZCodeDeliveryKind>,
    /// The active turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_turn_id: Option<String>,
    /// The kind of the active turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_turn_kind: Option<ZCodeSessionActiveTurnKind>,
    /// The pending requests.
    pub pending_request_ids: Vec<String>,
    /// The API retry in progress.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub api_retry: Maybe<ZCodeSessionApiRetryStatus>,
    /// The context usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_usage: Option<ZCodeSessionContextUsage>,
    /// The goal verifications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_verifications: Option<Vec<ZCodeSessionGoalVerification>>,
    /// The goal verification timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_verification_timeline: Option<Vec<ZCodeSessionGoalVerificationTimeline>>,
}

/// The joined text of the `text` parts.
pub fn text_from_zcode_message_parts(parts: &[ZCodeMessagePart]) -> String {
    parts
        .iter()
        .filter_map(|part| match part {
            ZCodeMessagePart::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;
    use serde_json::json;

    use super::*;

    fn round_trip<T: Serialize + DeserializeOwned>(schema: &Schema, value: &Value) -> T {
        let parsed = schema.parse(value).expect("valid value");
        let typed: T = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
        typed
    }

    #[test]
    fn session_info_keeps_absent_null_and_goal_defaults() {
        let value = json!({
            "sessionId": "s",
            "workspace": {"workspacePath": "/w", "workspaceKey": "k"},
            "sessionKind": "workflow_child",
            "title": "T",
            "mode": "auto",
            "status": "waiting",
            "target": {
                "sessionId": "s", "targetId": "t", "objective": "o", "status": "budget_limited",
                "tokenBudget": null, "tokensUsed": 1, "timeUsedSeconds": 2,
                "activeInputId": null, "createdAt": 1, "updatedAt": 2
            },
            "createdAt": 1,
            "updatedAt": 2
        });
        let parsed = zcode_session_info_schema().parse(&value).expect("valid");
        assert_eq!(parsed["target"]["summaryTitle"], Value::Null);
        let info: ZCodeSessionInfo = round_trip(&zcode_session_info_schema(), &value);
        let ZCodeSessionInfo { target, .. } = info;
        let goal = target.value().expect("goal");
        assert!(goal.active_input_id.is_null());
        assert!(goal.active_run_started_at_ms.is_absent());
        let mut null_target = value.clone();
        null_target["target"] = Value::Null;
        let info: ZCodeSessionInfo = round_trip(&zcode_session_info_schema(), &null_target);
        assert!(info.target.is_null());
    }

    #[test]
    fn messages_with_parts_round_trip() {
        let value = json!({
            "info": {
                "messageId": "m", "sessionId": "s", "role": "assistant",
                "time": {"created": 1, "completed": 2}, "parentMessageId": "u", "agent": "build",
                "path": {"cwd": "/w", "root": "/w"}, "cost": 0.5,
                "tokens": {"input": 1, "output": 2, "reasoning": 0, "cache": {"read": 0, "write": 0}}
            },
            "parts": [
                {"partId": "p1", "sessionId": "s", "messageId": "m", "type": "text", "text": "a"},
                {"partId": "p2", "sessionId": "s", "messageId": "m", "type": "tool",
                 "callId": "c", "tool": "Bash",
                 "state": {"status": "completed", "input": {"command": "ls"}, "output": "x",
                           "title": "ls", "metadata": {}, "startedAt": 1, "completedAt": 2}},
                {"partId": "p3", "sessionId": "s", "messageId": "m", "type": "timeline",
                 "timelineType": "model_change", "display": "worklog",
                 "toModel": {"providerId": "p", "modelId": "m", "label": "M"},
                 "verification": {"passed": true, "reason": "r", "nextAction": null}},
                {"partId": "p4", "sessionId": "s", "messageId": "m", "type": "step-finish",
                 "reason": "stop", "cost": 0,
                 "tokens": {"input": 1, "output": 2, "reasoning": 0, "cache": {"read": 0, "write": 0}}},
                {"partId": "p5", "sessionId": "s", "messageId": "m", "type": "text", "text": "b"}
            ]
        });
        let message: ZCodeMessageWithParts = round_trip(&zcode_message_with_parts_schema(), &value);
        assert_eq!(text_from_zcode_message_parts(&message.parts), "ab");
        let mut bad = value.clone();
        bad["parts"][2]["toModel"] = json!({"providerId": "p", "modelId": "m"});
        assert!(!zcode_message_with_parts_schema().safe_parse(&bad).success);
    }

    #[test]
    fn runtime_state_and_permission_response_round_trip() {
        let state = json!({
            "eventSeq": 3, "stateRevision": 1, "deliveryKind": "web-remote-replayable",
            "activeTurnKind": "compact", "pendingRequestIds": ["r"], "apiRetry": null,
            "contextUsage": {
                "used": 10, "size": 100, "cost": null,
                "cache": {"inputTokens": 1, "cacheReadTokens": 2, "cacheWriteTokens": 3,
                          "hitRate": null, "latestHitRate": 0.5},
                "breakdown": [{"source": "mcp_tool_schemas", "chars": 9}]
            },
            "goalVerificationTimeline": [{
                "version": 1, "kind": "synthetic", "type": "goal_verification",
                "display": "separator", "targetId": "t", "verificationId": "v",
                "status": "failed_closed", "updatedAt": 5
            }]
        });
        let typed: ZCodeSessionRuntimeState =
            round_trip(&zcode_session_runtime_state_schema(), &state);
        assert!(typed.api_retry.is_null());
        let response = json!({
            "decision": "modify", "modifiedInput": {"a": 1},
            "permissionUpdates": [{"type": "addRules", "behavior": "ask",
                                   "rules": [{"toolName": OFFICIAL_CUA_PERMISSION_RULE_TOOL_NAME}]}]
        });
        let _: ZCodePermissionResponse = round_trip(&zcode_permission_response_schema(), &response);
    }

    #[test]
    fn session_kind_helpers() {
        assert!(is_auxiliary_session_kind(Some("selection_side_chat")));
        assert!(is_auxiliary_session_kind(Some("nested_workflow_child")));
        assert!(!is_auxiliary_session_kind(Some("fork")));
        assert!(!is_readonly_agent_session_kind(Some("selection_side_chat")));
        assert!(!is_readonly_agent_session_kind(None));
    }
}
