//! Port of `packages/shared/src/bots.ts`: the shared bot contract (providers, configuration and
//! state files, group sessions, inbound / outbound messages and their schemas).
//!
//! The Feishu, Lark and Weixin bot providers are dropped from this port: their enum values and
//! the data shapes the stored configuration / state files and the wire format carry (group
//! sessions, deliveries, topic batches, delivery targets) are kept as data, with no behaviour
//! beyond the reply granularity normalization that reading a stored configuration needs.
//!
//! Differences from the TypeScript:
//! - The types inferred from the schemas are written out; inline `z.enum`s are named enums,
//!   `z.literal(3)` versions are `u64`, `BotCommand` is a serde enum tagged by `type`, and
//!   `BotTaskSummary.status` is the untagged [`BotTaskSummaryStatus`].
//! - `Record<string, T>` fields are key-order-preserving `serde_json::Map<String, Value>`.
//! - `BotAllowedCommands` and `BotCurrentOptions` carry the legacy `cli` key their schemas accept,
//!   so stored files round-trip.
//! - `FeishuBotProvider` (`Extract<BotProvider, "feishu" | "lark">`) is a two-variant enum.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::maybe::Maybe;
use zc_regex::JsRegex;
use zc_schema::schema::{Schema, array, boolean, enum_, literal, number, object, record, string};
use zc_schema::{IssueSpec, PathSegment};

use crate::channel_mention::{ChannelContentPart, channel_content_parts_schema};
use crate::conversation_selection::{ConversationSelectionText, conversation_quotes_schema};
use crate::model_selection::{ModelSelection, model_selection_schema};
use crate::protocol::Locale;
use crate::zcode_agent_policy::{ZCODE_AGENT_PROVIDER, ZCODE_AGENT_PROVIDER_LABEL};
use crate::zcode_protocol::trace::{ZCodeProtocolTrace, zcode_protocol_trace_schema};
use crate::zcode_protocol_legacy_types::{
    ZCodeInteractionRequestOrigin, ZCodePermissionResponse,
    zcode_interaction_request_origin_schema, zcode_permission_response_schema,
};
use crate::zcode_task_types_core::{
    ZCodeConfigOption, ZCodeElicitationAction, ZCodeElicitationQuestion, ZCodeElicitationRequest,
    ZCodePermissionRequest, ZCodePromptAttachment, ZCodeProvider, ZCodeStreamEvent, ZCodeTaskMeta,
    ZCodeTaskRuntimeStatus, literal_tag,
};

/// A bot provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotProvider {
    /// Telegram.
    Telegram,
    /// A generic webhook.
    Webhook,
    /// Feishu (dropped from the port; value kept).
    Feishu,
    /// Lark (dropped from the port; value kept).
    Lark,
    /// Weixin (dropped from the port; value kept).
    Weixin,
    /// Discord.
    Discord,
    /// WeCom.
    Wecom,
    /// AstrBot.
    Astrbot,
}

impl BotProvider {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            BotProvider::Telegram => "telegram",
            BotProvider::Webhook => "webhook",
            BotProvider::Feishu => "feishu",
            BotProvider::Lark => "lark",
            BotProvider::Weixin => "weixin",
            BotProvider::Discord => "discord",
            BotProvider::Wecom => "wecom",
            BotProvider::Astrbot => "astrbot",
        }
    }
}

/// The bot providers (`botProviders`).
pub const BOT_PROVIDERS: [BotProvider; 8] = [
    BotProvider::Telegram,
    BotProvider::Webhook,
    BotProvider::Feishu,
    BotProvider::Lark,
    BotProvider::Weixin,
    BotProvider::Discord,
    BotProvider::Wecom,
    BotProvider::Astrbot,
];

/// The Feishu-family providers (`FeishuBotProvider`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeishuBotProvider {
    /// Feishu.
    Feishu,
    /// Lark.
    Lark,
}

/// The bot push-back target after a scheduled task completes. Only conversation addresses that
/// stay stable in the future are kept; the current message id / context token belongs to one
/// inbound interaction and must not be persisted and reused. The host injects this field; model
/// tool parameters never expose it directly.
pub fn zcode_automation_bot_delivery_target_schema() -> Schema {
    object([
        ("provider", enum_(&["feishu", "lark", "weixin"])),
        ("botId", string().trim().min(1)),
        ("providerUserId", string().trim().min(1)),
        ("chatType", enum_(&["private", "group"])),
        ("threadId", string().min(1).optional()),
        ("rootMessageId", string().min(1).optional()),
    ])
    .strict()
}

/// The provider of an automation delivery target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeAutomationBotDeliveryProvider {
    /// Feishu.
    Feishu,
    /// Lark.
    Lark,
    /// Weixin.
    Weixin,
}

/// A private or group chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotChatType {
    /// A private chat.
    Private,
    /// A group chat.
    Group,
}

/// The type inferred from [`zcode_automation_bot_delivery_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationBotDeliveryTarget {
    /// The provider.
    pub provider: ZCodeAutomationBotDeliveryProvider,
    /// The bot.
    pub bot_id: String,
    /// The provider user.
    pub provider_user_id: String,
    /// The chat type.
    pub chat_type: BotChatType,
    /// The thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// The root message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_message_id: Option<String>,
}

/// Whether `provider` is Feishu or Lark.
pub fn is_feishu_bot_provider(provider: BotProvider) -> bool {
    matches!(provider, BotProvider::Feishu | BotProvider::Lark)
}

/// The context mode of a bot conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotContextMode {
    /// A draft (no task yet).
    Draft,
    /// Bound to a task.
    Task,
}

/// How much a bot replies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotReplyGranularity {
    /// Assistant messages and changes.
    AssistantChanges,
    /// Assistant messages, tool calls and changes.
    AssistantToolcallsChanges,
    /// A summary and changes.
    SummaryChanges,
    /// A streaming card (Feishu / Lark Card JSON 2.0 only).
    StreamingCard,
}

/// The reply granularities (`BOT_REPLY_GRANULARITIES`).
pub const BOT_REPLY_GRANULARITIES: [BotReplyGranularity; 4] = [
    BotReplyGranularity::AssistantChanges,
    BotReplyGranularity::AssistantToolcallsChanges,
    BotReplyGranularity::SummaryChanges,
    BotReplyGranularity::StreamingCard,
];

/// The wildcard that allows every workspace.
pub const ALL_BOT_WORKSPACES: &str = "*";
/// How long a bind code is valid.
pub const BOT_BIND_CODE_TTL_MS: u64 = 30_000;

/// A workspace a bot may use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotWorkspaceRef {
    /// The id.
    pub id: String,
    /// The label.
    pub label: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The new version selects a virtual project; the old protocol field name stays. Empty
    /// roots get a cwd only at submit time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// The host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    /// The root paths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_paths: Option<Vec<String>>,
}

/// The commands a bot allows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotAllowedCommands {
    /// `/status`.
    pub status: bool,
    /// `/new`.
    pub new: bool,
    /// `/workspace`.
    pub workspace: bool,
    /// `/model`.
    pub model: bool,
    /// `/mode`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<bool>,
    /// `/thoughtLevel`.
    pub thought_level: bool,
    /// `/sandboxMode`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox_mode: Option<bool>,
    /// `/approvalPolicy`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_policy: Option<bool>,
    /// Compatibility with old bot-config.json; the /cli command was removed and new
    /// configurations never write this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli: Option<bool>,
    /// `/reply`.
    pub reply: bool,
}

/// The command policy of a bot.
pub type BotCommandPolicy = BotAllowedCommands;

/// The current options of a bot.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotCurrentOptions {
    /// The model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The sandbox mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox_mode: Option<String>,
    /// The approval policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_policy: Option<String>,
    /// Compatibility with old bot-config.json; the CLI provider is now decided by the ZCode
    /// Protocol side configuration (historical values normalize to glm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli: Option<ZCodeProvider>,
}

/// The reply mode of a bot.
pub type BotReplyMode = BotReplyGranularity;

/// A bot configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotConfig {
    /// The id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The provider.
    pub provider: BotProvider,
    /// Enabled.
    pub enabled: bool,
    /// The credential reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_ref: Option<String>,
    /// The webhook secret reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook_secret_ref: Option<String>,
    /// The webhook URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook_url: Option<String>,
    /// The webhook auth header name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook_auth_header_name: Option<String>,
    /// The Feishu app id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feishu_app_id: Option<String>,
    /// The provider user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_user_id: Option<String>,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// The allowed workspaces.
    pub allowed_workspaces: Vec<String>,
    /// The allowed commands.
    pub allowed_commands: BotAllowedCommands,
    /// The current options.
    pub current_options: BotCurrentOptions,
    /// The reply mode.
    pub reply_mode: BotReplyMode,
}

/// The command of a pending permission option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotPermissionCommand {
    /// Approve.
    Approve,
    /// Deny.
    Deny,
}

/// A pending permission option of a bot conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotPendingPermissionOption {
    /// The request.
    pub request_id: String,
    /// The option.
    pub option_id: String,
    /// The command.
    pub command: BotPermissionCommand,
    /// The label.
    pub label: String,
    /// The response.
    pub response: ZCodePermissionResponse,
    /// When it was handled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handled_at: Option<i64>,
}

literal_tag!(
    /// `kind: "plan_approval"`.
    BotPlanApprovalKind => "plan_approval"
);

/// The render context of a pending elicitation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotElicitationRenderContext {
    /// Always `plan_approval`.
    pub kind: BotPlanApprovalKind,
    /// The plan.
    pub plan: String,
}

/// A pending elicitation of a bot conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotPendingElicitation {
    /// The task.
    pub task_id: String,
    /// The request.
    pub request_id: String,
    /// The run.
    pub run_id: String,
    /// The origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ZCodeInteractionRequestOrigin>,
    /// The actor key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_key: Option<String>,
    /// The current question.
    pub current_question_index: u64,
    /// The questions.
    pub questions: Vec<ZCodeElicitationQuestion>,
    /// The answers (`Record<string, string[]>`).
    pub answers: Map<String, Value>,
    /// The render context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render_context: Option<BotElicitationRenderContext>,
    /// The questions whose custom answer is expanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded_custom_answer_question_indexes: Option<Vec<u64>>,
    /// When it was handled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handled_at: Option<i64>,
}

/// A structured elicitation response from a bot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotStructuredElicitationResponse {
    /// The request.
    pub request_id: String,
    /// The action.
    pub action: ZCodeElicitationAction,
    /// The content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Map<String, Value>>,
}

/// The status of an outbound elicitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotOutboundElicitationStatus {
    /// Pending.
    Pending,
    /// Completed.
    Completed,
    /// Cancelled.
    Cancelled,
}

/// An outbound elicitation request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotOutboundElicitationRequest {
    /// The request.
    pub request_id: String,
    /// The task.
    pub task_id: String,
    /// The run.
    pub run_id: String,
    /// The current question.
    pub current_question_index: u64,
    /// The questions.
    pub questions: Vec<ZCodeElicitationQuestion>,
    /// The answers (`Record<string, string[]>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Map<String, Value>>,
    /// The status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<BotOutboundElicitationStatus>,
    /// The questions whose custom answer is expanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded_custom_answer_question_indexes: Option<Vec<u64>>,
    /// The schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
}

/// The draft options of a bot conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotDraftOptions {
    /// The provider.
    pub provider: ZCodeProvider,
    /// The model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

/// The bot configuration file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BotsConfigFile {
    /// Always 3.
    pub version: u64,
    /// The bots.
    pub bots: Vec<BotConfig>,
}

/// The state of one bot conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotState {
    /// The bot.
    pub bot_id: String,
    /// The group session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<BotGroupSession>,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// An absent hostId means old state waiting for handover; an explicit NULL project is not
    /// assigned by directory again.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub project_id: Maybe<String>,
    /// The host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    /// Additional directories.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_directories: Option<Vec<String>>,
    /// The mode.
    pub mode: BotContextMode,
    /// The active task.
    pub active_task_id: Option<String>,
    /// The draft options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_options: Option<BotDraftOptions>,
    /// The pending permission options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_permission_options: Option<Vec<BotPendingPermissionOption>>,
    /// The pending elicitation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_elicitation: Option<BotPendingElicitation>,
    /// The Telegram update offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telegram_offset: Option<i64>,
    /// The Weixin getUpdates buffer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weixin_get_updates_buf: Option<String>,
    /// When Weixin was activated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weixin_activated_at: Option<i64>,
    /// The private binding generation, keeping late events after a rebind from restoring the
    /// old link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_binding_id: Option<String>,
    /// The bot identity returned by the iLink login; the private recipient comes from
    /// authorized inbound messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_recipient_id: Option<String>,
    /// Updated at.
    pub updated_at: i64,
}

/// The state of a bot conversation (alias).
pub type BotContextState = BotState;

/// A group delivery (`botGroupDeliverySchema`).
pub fn bot_group_delivery_schema() -> Schema {
    object([
        // The request fingerprint before name resolution; repeated calls only read the original
        // receipt and never send to someone else after a directory change.
        (
            "channelReplyRequestHash",
            string()
                .regex(
                    JsRegex::new("^[a-f0-9]{64}$", "u")
                        .expect("the constant hash pattern compiles"),
                )
                .optional(),
        ),
        ("appId", string().optional()),
        ("trace", zcode_protocol_trace_schema().optional()),
        ("authorizationId", string().optional()),
        ("id", string().min(1)),
        ("taskId", string().min(1)),
        ("sourceCommandId", string().min(1).optional()),
        ("text", string()),
        ("replyToMessageId", string().optional()),
        (
            "mentionedUserIds",
            array(string().min(1)).max(200).optional(),
        ),
        ("contentParts", channel_content_parts_schema().optional()),
        ("providerMessageId", string().optional()),
        ("threadId", string().min(1).optional()),
        ("rootMessageId", string().optional()),
        (
            "status",
            enum_(&["pending", "sent", "failed", "unknown", "invalidated"]),
        ),
        ("lastError", string().optional()),
        ("updatedAt", number()),
    ])
    .strict()
}

/// The status of a group delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotGroupDeliveryStatus {
    /// Pending.
    Pending,
    /// Sent.
    Sent,
    /// Failed.
    Failed,
    /// Unknown.
    Unknown,
    /// Invalidated.
    Invalidated,
}

/// The type inferred from [`bot_group_delivery_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotGroupDelivery {
    /// The request fingerprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_reply_request_hash: Option<String>,
    /// The app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// The protocol trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<ZCodeProtocolTrace>,
    /// The authorization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_id: Option<String>,
    /// The id.
    pub id: String,
    /// The task.
    pub task_id: String,
    /// The source command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_command_id: Option<String>,
    /// The text.
    pub text: String,
    /// The message replied to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to_message_id: Option<String>,
    /// The mentioned users.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentioned_user_ids: Option<Vec<String>>,
    /// The content parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_parts: Option<Vec<ChannelContentPart>>,
    /// The provider message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_message_id: Option<String>,
    /// The thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// The root message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_message_id: Option<String>,
    /// The status.
    pub status: BotGroupDeliveryStatus,
    /// The last error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// Updated at.
    pub updated_at: i64,
}

/// A group card (`botGroupCardSchema`).
pub fn bot_group_card_schema() -> Schema {
    object([
        ("chatId", string().min(1)),
        ("threadId", string().min(1).optional()),
        (
            "conversationThreadId",
            string().min(1).nullable().optional(),
        ),
        ("taskId", string().nullable()),
        ("authorizationId", string().min(1)),
    ])
    .strict()
}

/// The type inferred from [`bot_group_card_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotGroupCard {
    /// The chat.
    pub chat_id: String,
    /// The thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// The conversation thread (null = the group default task).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub conversation_thread_id: Maybe<String>,
    /// The task.
    pub task_id: Option<String>,
    /// The authorization.
    pub authorization_id: String,
}

/// A topic message (`botTopicMessageSchema`).
pub fn bot_topic_message_schema() -> Schema {
    object([
        ("id", string().min(1)),
        ("chatId", string().min(1)),
        ("threadId", string().min(1)),
        ("senderId", string()),
        ("senderName", string().optional()),
        ("parentId", string().optional()),
        (
            "attachments",
            array(object([("name", string()), ("kind", string())]).strict()).optional(),
        ),
        ("senderType", enum_(&["user", "app"])),
        ("text", string()),
        ("createdAt", number()),
        ("kind", string()),
        ("controlCard", boolean().optional()),
        ("deleted", boolean().optional()),
    ])
    .strict()
}

/// Who sent a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotSenderType {
    /// A user.
    User,
    /// An app.
    App,
}

/// An attachment of a topic message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotTopicMessageAttachment {
    /// The name.
    pub name: String,
    /// The kind.
    pub kind: String,
}

/// The type inferred from [`bot_topic_message_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTopicMessage {
    /// The message.
    pub id: String,
    /// The chat.
    pub chat_id: String,
    /// The thread.
    pub thread_id: String,
    /// The sender.
    pub sender_id: String,
    /// The sender name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_name: Option<String>,
    /// The parent message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// The attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<BotTopicMessageAttachment>>,
    /// The sender type.
    pub sender_type: BotSenderType,
    /// The text.
    pub text: String,
    /// Created at.
    pub created_at: i64,
    /// The message kind.
    pub kind: String,
    /// Whether it is a control card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_card: Option<bool>,
    /// Whether it was deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted: Option<bool>,
}

/// A request for topic history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTopicHistoryRequest {
    /// The chat.
    pub chat_id: String,
    /// The thread.
    pub thread_id: String,
    /// The root message.
    pub root_message_id: String,
    /// The message.
    pub message_id: String,
    /// The checkpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<String>,
}

/// A batch of topic history (`botTopicContextSchema`).
pub fn bot_topic_context_schema() -> Schema {
    object([
        ("messages", array(bot_topic_message_schema()).max(201)),
        ("checkpoint", string().min(1)),
        ("hasGap", boolean()),
    ])
    .strict()
}

/// The type inferred from [`bot_topic_context_schema`] (`BotTopicHistoryBatch`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTopicHistoryBatch {
    /// The messages.
    pub messages: Vec<BotTopicMessage>,
    /// The checkpoint.
    pub checkpoint: String,
    /// Whether history has a gap.
    pub has_gap: bool,
}

/// The identity of a bot (`botIdentitySchema`).
pub fn bot_identity_schema() -> Schema {
    object([
        ("name", string().min(1)),
        ("openId", string().min(1).optional()),
    ])
    .strict()
}

/// The type inferred from [`bot_identity_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotIdentity {
    /// The name.
    pub name: String,
    /// The open id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_id: Option<String>,
}

/// The background history marker (`botBackgroundHistorySchema`).
pub fn bot_background_history_schema() -> Schema {
    object([
        ("revision", string().min(1)),
        ("checkpoint", string().min(1).optional()),
    ])
    .strict()
}

/// The type inferred from [`bot_background_history_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotBackgroundHistory {
    /// The revision.
    pub revision: String,
    /// The checkpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<String>,
}

/// The auto reply guard (`botAutoReplyGuardSchema`).
pub fn bot_auto_reply_guard_schema() -> Schema {
    object([
        ("consecutive", number().int().min(0).max(5)),
        ("messageIds", array(string().min(1))),
    ])
    .strict()
}

/// The type inferred from [`bot_auto_reply_guard_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotAutoReplyGuard {
    /// Consecutive auto replies (0..=5).
    pub consecutive: u64,
    /// The messages.
    pub message_ids: Vec<String>,
}

/// The chat mode of a group session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotChatMode {
    /// A group.
    Group,
    /// A topic.
    Topic,
}

/// The admission of a group input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotGroupInputAdmission {
    /// Pending.
    Pending,
    /// Accepted.
    Accepted,
    /// Rejected.
    Rejected,
}

/// A group session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotGroupSession {
    /// The topic preparations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preparation: Option<Vec<BotTopicPreparation>>,
    /// The chat.
    pub chat_id: String,
    /// The chat mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_mode: Option<BotChatMode>,
    /// The thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// The root message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_message_id: Option<String>,
    /// The topic title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_title: Option<String>,
    /// The topic URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_url: Option<String>,
    /// Only the group default record has this setting; topics read it through the group
    /// authorization check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_enabled: Option<bool>,
    /// Connected only after the first input was received successfully; after leave the task is
    /// kept but ordinary messages stop triggering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_active: Option<bool>,
    /// Topic aliases (`Record<string, { taskId, rootMessageId }>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_aliases: Option<Map<String, Value>>,
    /// The name.
    pub name: String,
    /// The owner.
    pub owner_id: String,
    /// Enabled.
    pub enabled: bool,
    /// The tasks.
    pub task_ids: Vec<String>,
    /// The task workspaces (`Record<string, { workspacePath, workspaceIdentity? }>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_workspaces: Option<Map<String, Value>>,
    /// The current options.
    pub current_options: BotCurrentOptions,
    /// The initiator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initiator_id: Option<String>,
    /// The authorization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_id: Option<String>,
    /// The deliveries (`Record<string, BotGroupDelivery>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deliveries: Option<Map<String, Value>>,
    /// The auto reply guard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_reply_guard: Option<BotAutoReplyGuard>,
    /// The background history marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_history: Option<BotBackgroundHistory>,
    /// The inputs (`Record<string, { taskId, source, admission?, progress? }>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Map<String, Value>>,
}

/// The status of a group input (`botGroupInputStatusSchema`).
pub fn bot_group_input_status_schema() -> Schema {
    enum_(&[
        "waiting",
        "working",
        "done",
        "failed",
        "stopped",
        "cancelled",
        "discarded",
    ])
}

/// The type inferred from [`bot_group_input_status_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotGroupInputStatus {
    /// Waiting.
    Waiting,
    /// Working.
    Working,
    /// Done.
    Done,
    /// Failed.
    Failed,
    /// Stopped.
    Stopped,
    /// Cancelled.
    Cancelled,
    /// Discarded.
    Discarded,
}

/// A topic preparation (`botTopicPreparationSchema`).
pub fn bot_topic_preparation_schema() -> Schema {
    object([
        ("contentParts", channel_content_parts_schema().optional()),
        ("messageId", string().min(1)),
        ("senderName", string()),
        ("text", string()),
        ("status", enum_(&["preparing", "waitingStop", "failed"])),
        ("error", string().optional()),
    ])
    .strict()
}

/// The status of a topic preparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BotTopicPreparationStatus {
    /// Preparing.
    Preparing,
    /// Waiting for a stop.
    WaitingStop,
    /// Failed.
    Failed,
}

/// The type inferred from [`bot_topic_preparation_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTopicPreparation {
    /// The content parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_parts: Option<Vec<ChannelContentPart>>,
    /// The message.
    pub message_id: String,
    /// The sender name.
    pub sender_name: String,
    /// The text.
    pub text: String,
    /// The status.
    pub status: BotTopicPreparationStatus,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The progress of a group input (`botGroupInputProgressSchema`).
pub fn bot_group_input_progress_schema() -> Schema {
    object([
        ("status", bot_group_input_status_schema()),
        ("interruptionReason", literal("newMessage").optional()),
        ("cardMessageId", string().min(1).optional()),
        ("cardStatus", bot_group_input_status_schema().optional()),
    ])
    .strict()
}

literal_tag!(
    /// `interruptionReason: "newMessage"`.
    BotInterruptionReason => "newMessage"
);

/// The type inferred from [`bot_group_input_progress_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotGroupInputProgress {
    /// The status.
    pub status: BotGroupInputStatus,
    /// Why it was interrupted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interruption_reason: Option<BotInterruptionReason>,
    /// The card message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_message_id: Option<String>,
    /// The status shown on the card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_status: Option<BotGroupInputStatus>,
}

/// The light material index the CLI receives (`botTopicHistorySourceSchema`); the original text
/// stays in the host archive and text attachments.
pub fn bot_topic_history_source_schema() -> Schema {
    object([
        ("checkpoint", string().min(1).max(256)),
        ("hasGap", boolean()),
        ("messageCount", number().int().min(0).max(201)),
        (
            "resourceMessages",
            array(
                object([
                    ("messageId", string().min(1).max(256)),
                    ("count", number().int().min(1).max(1000)),
                ])
                .strict(),
            )
            .max(201),
        ),
    ])
    .strict()
}

/// A message with resources in a topic history source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTopicResourceMessage {
    /// The message.
    pub message_id: String,
    /// The number of resources (1..=1000).
    pub count: u64,
}

/// The type inferred from [`bot_topic_history_source_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTopicHistorySource {
    /// The checkpoint.
    pub checkpoint: String,
    /// Whether history has a gap.
    pub has_gap: bool,
    /// The number of messages (0..=201).
    pub message_count: u64,
    /// The messages with resources.
    pub resource_messages: Vec<BotTopicResourceMessage>,
}

/// One message of a topic input batch (`botTopicInputMessageSchema`).
pub fn bot_topic_input_message_schema() -> Schema {
    object([
        ("contentParts", channel_content_parts_schema().optional()),
        ("messageId", string().min(1)),
        ("senderId", string().min(1)),
        ("senderName", string()),
        ("mentionedBot", boolean().optional()),
        ("text", string()),
        (
            "conversationQuotes",
            conversation_quotes_schema().optional(),
        ),
        ("attachmentIndexes", array(number().int().nonnegative())),
    ])
    .strict()
}

/// The type inferred from [`bot_topic_input_message_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTopicInputMessage {
    /// The content parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_parts: Option<Vec<ChannelContentPart>>,
    /// The message.
    pub message_id: String,
    /// The sender.
    pub sender_id: String,
    /// The sender name.
    pub sender_name: String,
    /// Whether the bot was mentioned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentioned_bot: Option<bool>,
    /// The text.
    pub text: String,
    /// The quoted conversation selections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_quotes: Option<Vec<ConversationSelectionText>>,
    /// The attachment indices.
    pub attachment_indexes: Vec<u64>,
}

/// The input source a trusted host injects (`botGroupInputSourceSchema`); the displayed
/// identity can never grant execution rights in reverse.
pub fn bot_group_input_source_schema() -> Schema {
    object([
        ("botIdentity", bot_identity_schema().optional()),
        ("appId", string().min(1).optional()),
        ("contentParts", channel_content_parts_schema().optional()),
        ("authorizationId", string().min(1).optional()),
        ("botId", string().min(1)),
        ("provider", enum_(&["feishu", "lark"])),
        ("chatId", string().min(1)),
        ("threadId", string().min(1).optional()),
        ("rootMessageId", string().optional()),
        ("senderId", string().min(1)),
        ("senderName", string()),
        ("mentionedBot", boolean().optional()),
        ("messageId", string().min(1)),
        (
            "messages",
            array(bot_topic_input_message_schema())
                .min(1)
                .max(200)
                .optional(),
        ),
        ("topicContext", bot_topic_context_schema().optional()),
        ("topicHistory", bot_topic_history_source_schema().optional()),
    ])
    .strict()
    .super_refine(|source, ctx| {
        let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_string);
        let thread_id = text(source.get("threadId")).filter(|id| !id.is_empty());
        let message_id = text(source.get("messageId"));
        let chat_id = text(source.get("chatId"));
        if let Some(messages) = source.get("messages").and_then(Value::as_array) {
            let ids: Vec<Option<&str>> = messages
                .iter()
                .map(|message| message.get("messageId").and_then(Value::as_str))
                .collect();
            let mut unique = ids.clone();
            unique.sort_unstable();
            unique.dedup();
            let last_matches = ids.last().copied().flatten() == message_id.as_deref();
            if thread_id.is_none() || !last_matches || unique.len() != ids.len() {
                ctx.add_issue(
                    IssueSpec::custom("Topic batch boundary mismatch")
                        .path(vec![PathSegment::Key("messages".to_string())]),
                );
            }
        }
        if let Some(history) = source.get("topicHistory").filter(|v| !v.is_null())
            && (thread_id.is_none() || text(history.get("checkpoint")) != message_id)
        {
            ctx.add_issue(
                IssueSpec::custom("Topic history scope mismatch")
                    .path(vec![PathSegment::Key("topicHistory".to_string())]),
            );
        }
        if let Some(context) = source.get("topicContext").filter(|v| !v.is_null()) {
            let foreign = context
                .get("messages")
                .and_then(Value::as_array)
                .is_some_and(|messages| {
                    messages.iter().any(|m| {
                        text(m.get("chatId")) != chat_id || text(m.get("threadId")) != thread_id
                    })
                });
            if thread_id.is_none() || text(context.get("checkpoint")) != message_id || foreign {
                ctx.add_issue(
                    IssueSpec::custom("Topic context scope mismatch")
                        .path(vec![PathSegment::Key("topicContext".to_string())]),
                );
            }
        }
    })
}

/// The type inferred from [`bot_group_input_source_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotGroupInputSource {
    /// The bot identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_identity: Option<BotIdentity>,
    /// The app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// The content parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_parts: Option<Vec<ChannelContentPart>>,
    /// The authorization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_id: Option<String>,
    /// The bot.
    pub bot_id: String,
    /// The provider.
    pub provider: FeishuBotProvider,
    /// The chat.
    pub chat_id: String,
    /// The thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// The root message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_message_id: Option<String>,
    /// The sender.
    pub sender_id: String,
    /// The sender name.
    pub sender_name: String,
    /// Whether the bot was mentioned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentioned_bot: Option<bool>,
    /// The message.
    pub message_id: String,
    /// The topic batch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<BotTopicInputMessage>>,
    /// The topic context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_context: Option<BotTopicHistoryBatch>,
    /// The topic history source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_history: Option<BotTopicHistorySource>,
}

/// The bot state file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BotsStateFile {
    /// Always 3.
    pub version: u64,
    /// The states by key (`Record<string, BotState>`).
    pub bots: Map<String, Value>,
}

/// The runtime status of a bot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotRuntimeStatus {
    /// Disabled.
    Disabled,
    /// Idle.
    Idle,
    /// Polling.
    Polling,
    /// Connected.
    Connected,
    /// Error.
    Error,
}

/// The runtime information of a bot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotRuntimeInfo {
    /// The last message delivery error; independent of the long connection state, cleared
    /// after a successful delivery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_error: Option<String>,
    /// A failed private reply kept by the current process; an explicit retry may repeat
    /// content already received.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_retry_id: Option<String>,
    /// The bot.
    pub bot_id: String,
    /// The provider.
    pub provider: BotProvider,
    /// The status.
    pub status: BotRuntimeStatus,
    /// The message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// The message text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The last update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_update_at: Option<i64>,
    /// The update offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<i64>,
}

impl std::fmt::Debug for BotActor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let token = crate::remote_target::presence(&self.provider_context_token);
        f.debug_struct("BotActor")
            .field("mentioned_bot", &self.mentioned_bot)
            .field("provider", &self.provider)
            .field("bot_id", &self.bot_id)
            .field("provider_user_id", &self.provider_user_id)
            .field("display_name", &self.display_name)
            .field("chat_type", &self.chat_type)
            .field("chat_id", &self.chat_id)
            .field("thread_id", &self.thread_id)
            .field("conversation_thread_id", &self.conversation_thread_id)
            .field("root_message_id", &self.root_message_id)
            .field("topic_title", &self.topic_title)
            .field("topic_url", &self.topic_url)
            .field("provider_message_id", &self.provider_message_id)
            .field("provider_context_token", &token)
            .finish()
    }
}

/// The actor of an inbound bot message. Its debug text says of the provider context token only
/// whether it is there; every other member prints as derived.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotActor {
    /// Whether this trusted input explicitly mentioned the bot; for topic reply reminders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentioned_bot: Option<bool>,
    /// The provider.
    pub provider: BotProvider,
    /// The bot.
    pub bot_id: String,
    /// The provider user.
    pub provider_user_id: String,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// The chat type.
    pub chat_type: BotChatType,
    /// The chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    /// The thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// Only set by the service from saved result links; null means the original group default
    /// task.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub conversation_thread_id: Maybe<String>,
    /// The root message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_message_id: Option<String>,
    /// The topic title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_title: Option<String>,
    /// The topic URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_url: Option<String>,
    /// The provider message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_message_id: Option<String>,
    /// The provider context token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_context_token: Option<String>,
}

/// The kind of an inbound attachment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotInboundAttachmentKind {
    /// An image.
    Image,
    /// Audio.
    Audio,
    /// A video.
    Video,
    /// A file.
    File,
}

/// An inbound attachment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotInboundAttachment {
    /// The id.
    pub id: String,
    /// The kind.
    pub kind: BotInboundAttachmentKind,
    /// The file name.
    pub filename: String,
    /// The MIME type.
    pub mime_type: String,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// The provider file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_file_id: Option<String>,
    /// The download URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    /// The base64 data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_base64: Option<String>,
    /// The local path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
    /// Provider metadata (`Record<string, string>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_metadata: Option<Map<String, Value>>,
}

/// The code that binds a chat to this program, a plain string in the original. Its wire form is
/// that string; its debug text says only that it is there.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BotBindCode(pub String);

impl std::fmt::Debug for BotBindCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("present")
    }
}

/// A parsed bot command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum BotCommand {
    /// `group.history`.
    #[serde(rename = "group.history")]
    GroupHistory {
        /// Turn history on or off.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
    },
    /// `queue.cancel`.
    #[serde(rename = "queue.cancel")]
    QueueCancel {
        /// The command to cancel.
        command_id: String,
    },
    /// `group.enable`.
    #[serde(rename = "group.enable")]
    GroupEnable,
    /// `group.disable`.
    #[serde(rename = "group.disable")]
    GroupDisable,
    /// `bind`.
    #[serde(rename = "bind")]
    Bind {
        /// The bind code.
        code: BotBindCode,
    },
    /// `help`.
    #[serde(rename = "help")]
    Help,
    /// `status`.
    #[serde(rename = "status")]
    Status,
    /// `new`.
    #[serde(rename = "new")]
    New,
    /// `reconnect`.
    #[serde(rename = "reconnect")]
    Reconnect,
    /// `workspace.list`.
    #[serde(rename = "workspace.list")]
    WorkspaceList,
    /// `workspace.set`.
    #[serde(rename = "workspace.set")]
    WorkspaceSet {
        /// The value.
        value: String,
    },
    /// `model.list`.
    #[serde(rename = "model.list")]
    ModelList,
    /// `model.provider.set`.
    #[serde(rename = "model.provider.set")]
    ModelProviderSet {
        /// The value.
        value: String,
    },
    /// `model.set`.
    #[serde(rename = "model.set")]
    ModelSet {
        /// The value.
        value: String,
    },
    /// `mode.list`.
    #[serde(rename = "mode.list")]
    ModeList,
    /// `mode.set`.
    #[serde(rename = "mode.set")]
    ModeSet {
        /// The value.
        value: String,
    },
    /// `thoughtLevel.list`.
    #[serde(rename = "thoughtLevel.list")]
    ThoughtLevelList,
    /// `thoughtLevel.set`.
    #[serde(rename = "thoughtLevel.set")]
    ThoughtLevelSet {
        /// The value.
        value: String,
    },
    /// `task.list`.
    #[serde(rename = "task.list")]
    TaskList,
    /// `task.set`.
    #[serde(rename = "task.set")]
    TaskSet {
        /// The value.
        value: String,
    },
    /// `reply.list`.
    #[serde(rename = "reply.list")]
    ReplyList,
    /// `reply.set`.
    #[serde(rename = "reply.set")]
    ReplySet {
        /// The value.
        value: String,
    },
    /// `stop`.
    #[serde(rename = "stop")]
    Stop,
    /// `topic.leave`.
    #[serde(rename = "topic.leave")]
    TopicLeave,
    /// `permission.respond`.
    #[serde(rename = "permission.respond")]
    PermissionRespond {
        /// The value.
        value: String,
    },
    /// `elicitation.respond`.
    #[serde(rename = "elicitation.respond")]
    ElicitationRespond {
        /// The value.
        value: String,
    },
    /// `elicitation.submit`.
    #[serde(rename = "elicitation.submit")]
    ElicitationSubmit,
    /// `approve`.
    #[serde(rename = "approve")]
    Approve {
        /// The request.
        request_id: String,
        /// The option.
        option_id: String,
    },
    /// `deny`.
    #[serde(rename = "deny")]
    Deny {
        /// The request.
        request_id: String,
    },
    /// `unknown`.
    #[serde(rename = "unknown")]
    Unknown {
        /// The command name.
        name: String,
        /// The raw text.
        raw: String,
    },
    /// `selection.cancel`.
    #[serde(rename = "selection.cancel")]
    SelectionCancel,
    /// `message`.
    #[serde(rename = "message")]
    Message {
        /// The text.
        text: String,
    },
}

/// The action of a selection prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SelectionPromptAction {
    /// `queue.cancel`.
    #[serde(rename = "queue.cancel")]
    QueueCancel,
    /// `workspace.set`.
    #[serde(rename = "workspace.set")]
    WorkspaceSet,
    /// `model.provider.set`.
    #[serde(rename = "model.provider.set")]
    ModelProviderSet,
    /// `model.set`.
    #[serde(rename = "model.set")]
    ModelSet,
    /// `mode.set`.
    #[serde(rename = "mode.set")]
    ModeSet,
    /// `thoughtLevel.set`.
    #[serde(rename = "thoughtLevel.set")]
    ThoughtLevelSet,
    /// `task.set`.
    #[serde(rename = "task.set")]
    TaskSet,
    /// `reply.set`.
    #[serde(rename = "reply.set")]
    ReplySet,
    /// `permission.respond`.
    #[serde(rename = "permission.respond")]
    PermissionRespond,
    /// `elicitation.respond`.
    #[serde(rename = "elicitation.respond")]
    ElicitationRespond,
}

/// One option of a selection prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionPromptOption {
    /// The id.
    pub id: String,
    /// The label.
    pub label: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A selection prompt sent to a bot user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionPrompt {
    /// The id.
    pub id: String,
    /// The callback token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The title.
    pub title: String,
    /// The current option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_id: Option<String>,
    /// The cancel label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_label: Option<String>,
    /// Whether to show cancel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_cancel: Option<bool>,
    /// The action.
    pub action: SelectionPromptAction,
    /// The options.
    pub options: Vec<SelectionPromptOption>,
}

/// A referenced message: a conversation selection with its message id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotReferencedMessage {
    /// The selection.
    #[serde(flatten)]
    pub selection: ConversationSelectionText,
    /// The message.
    pub message_id: String,
}

/// An inbound bot message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotInboundMessage {
    /// Only for command / plain wake-up recognition; the original text and contentParts stay
    /// complete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_text: Option<String>,
    /// The current bot identity verified by the provider, not inferred from the body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_open_id: Option<String>,
    /// The sender type verified by the provider; a bot body has no control command rights.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_type: Option<BotSenderType>,
    /// The content parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_parts: Option<Vec<ChannelContentPart>>,
    /// Set by the provider from the real mention identity; not a body parse result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentioned_bot: Option<bool>,
    /// The native root message was verified by the provider as sent by the current bot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_root_is_current_bot: Option<bool>,
    /// An explicit reference verified by a trusted provider; not part of control command
    /// parsing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referenced_message: Option<BotReferencedMessage>,
    /// The group card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_card: Option<BotGroupCard>,
    /// Whether this is a group card action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_card_action: Option<bool>,
    /// The bot.
    pub bot_id: String,
    /// The actor.
    pub actor: BotActor,
    /// The text.
    pub text: String,
    /// The attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<BotInboundAttachment>>,
    /// A structured elicitation response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elicitation_response: Option<BotStructuredElicitationResponse>,
    /// When it was received.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub received_at: Option<i64>,
}

impl std::fmt::Debug for BotOutboundMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let token = crate::remote_target::presence(&self.provider_context_token);
        f.debug_struct("BotOutboundMessage")
            .field("trace", &self.trace)
            .field("content_parts", &self.content_parts)
            .field("group_card", &self.group_card)
            .field("thread_id", &self.thread_id)
            .field("conversation_thread_id", &self.conversation_thread_id)
            .field("root_message_id", &self.root_message_id)
            .field("bot_id", &self.bot_id)
            .field("provider", &self.provider)
            .field("provider_user_id", &self.provider_user_id)
            .field("text", &self.text)
            .field("locale", &self.locale)
            .field("selection", &self.selection)
            .field("elicitation", &self.elicitation)
            .field("provider_context_token", &token)
            .field("callback_toast_only", &self.callback_toast_only)
            .field("administrator_attention", &self.administrator_attention)
            .field("reply_to_message_id", &self.reply_to_message_id)
            .field("mentioned_user_ids", &self.mentioned_user_ids)
            .field("delivery_id", &self.delivery_id)
            .field("group_task_id", &self.group_task_id)
            .field("group_source_command_id", &self.group_source_command_id)
            .finish()
    }
}

/// An outbound bot message. Its debug text says of the provider context token only whether it is
/// there; every other member prints as derived.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotOutboundMessage {
    /// The protocol trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<ZCodeProtocolTrace>,
    /// The content parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_parts: Option<Vec<ChannelContentPart>>,
    /// The group card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_card: Option<BotGroupCard>,
    /// The thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// The conversation thread.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub conversation_thread_id: Maybe<String>,
    /// The root message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_message_id: Option<String>,
    /// The bot.
    pub bot_id: String,
    /// The provider.
    pub provider: BotProvider,
    /// The provider user.
    pub provider_user_id: String,
    /// The text.
    pub text: String,
    /// The locale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<Locale>,
    /// A selection prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<SelectionPrompt>,
    /// An elicitation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elicitation: Option<BotOutboundElicitationRequest>,
    /// The provider context token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_context_token: Option<String>,
    /// An unauthorized / expired callback may only toast the operator, never overwrite the
    /// shared group card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callback_toast_only: Option<bool>,
    /// A separate administrator to-do notice; a rejection hint may not overwrite the shared
    /// card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub administrator_attention: Option<bool>,
    /// The message replied to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to_message_id: Option<String>,
    /// The users to remind, decided by trusted input; display only, no group operation rights.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentioned_user_ids: Option<Vec<String>>,
    /// The delivery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_id: Option<String>,
    /// A task push-back must re-verify the group's current link before the actual send.
    /// Control command replies do not carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_task_id: Option<String>,
    /// The input command of the trusted task event, to locate the delivery status on the
    /// matching reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_source_command_id: Option<String>,
}

/// A persisted terminal task status a bot task summary may report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BotPersistedTaskStatus {
    /// `persisted-completed`.
    PersistedCompleted,
    /// `persisted-error`.
    PersistedError,
    /// `unknown`.
    Unknown,
}

/// The status of a bot task summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BotTaskSummaryStatus {
    /// A runtime status.
    Runtime(ZCodeTaskRuntimeStatus),
    /// A persisted or unknown status.
    Persisted(BotPersistedTaskStatus),
}

/// A task summary shown by a bot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTaskSummary {
    /// The task.
    pub task_id: String,
    /// The title.
    pub title: String,
    /// The status.
    pub status: BotTaskSummaryStatus,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ZCodeProvider>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// The broadcast channel of bot task events.
pub const BOT_TASK_BROADCAST_CHANNEL: &str = "bots:task";
/// The broadcast channel of bot task stream events.
pub const BOT_TASK_STREAM_BROADCAST_CHANNEL: &str = "bots:task-stream";

/// A bot task broadcast event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotTaskBroadcastEvent {
    /// Created.
    Created,
    /// A prompt was sent.
    PromptSent,
    /// Resumed.
    Resumed,
    /// Streaming.
    Streaming,
    /// A permission request.
    PermissionRequest,
    /// A permission was resolved.
    PermissionResolved,
    /// An elicitation request.
    ElicitationRequest,
    /// An elicitation was resolved.
    ElicitationResolved,
    /// Updated.
    Updated,
    /// Completed.
    Completed,
    /// Error.
    Error,
}

/// The prompt of a bot task broadcast.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTaskBroadcastPrompt {
    /// The content.
    pub content: String,
    /// The attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<ZCodePromptAttachment>>,
    /// The message.
    pub message_id: String,
    /// When it was sent.
    pub sent_at: i64,
}

/// The payload of a bot task broadcast.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTaskBroadcastPayload {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The task.
    pub task_id: String,
    /// The event.
    pub event: BotTaskBroadcastEvent,
    /// Updated at.
    pub updated_at: i64,
    /// The task meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<ZCodeTaskMeta>,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ZCodeProvider>,
    /// The config options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_options: Option<Vec<ZCodeConfigOption>>,
    /// The prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<BotTaskBroadcastPrompt>,
    /// The permission request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_request: Option<ZCodePermissionRequest>,
    /// The elicitation request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elicitation_request: Option<ZCodeElicitationRequest>,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The payload of a bot task stream broadcast.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotTaskStreamBroadcastPayload {
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The task.
    pub task_id: String,
    /// The stream event.
    pub event: ZCodeStreamEvent,
    /// Updated at.
    pub updated_at: i64,
}

/// The status of the bot service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotServiceStatus {
    /// The number of bots.
    pub bots_count: u64,
    /// The number of enabled bots.
    pub enabled_bots_count: u64,
    /// The number of contexts.
    pub contexts_count: u64,
    /// The runtime of each bot.
    pub bot_runtime: Vec<BotRuntimeInfo>,
}

/// The result of a provider callback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotProviderCallbackResult {
    /// Whether it succeeded.
    pub ok: bool,
    /// The replies.
    pub replies: Vec<BotOutboundMessage>,
    /// The response body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_body: Option<Value>,
    /// The HTTP status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u64>,
}

/// The allowed commands schema (`botAllowedCommandsSchema`).
pub fn bot_allowed_commands_schema() -> Schema {
    object([
        ("status", boolean()),
        ("new", boolean()),
        ("workspace", boolean()),
        ("model", boolean()),
        ("mode", boolean().optional()),
        ("thoughtLevel", boolean()),
        ("sandboxMode", boolean().optional()),
        ("approvalPolicy", boolean().optional()),
        // Compatibility with old bot-config.json; the /cli command was removed and new
        // configurations never write this field.
        ("cli", boolean().optional()),
        ("reply", boolean()),
    ])
    .strict()
}

/// The command policy schema (`botCommandPolicySchema`, the same schema).
pub fn bot_command_policy_schema() -> Schema {
    bot_allowed_commands_schema()
}

/// Repair: third-party CLI providers were removed and ZCodeProvider only has glm, but old bot
/// configuration and state files may still hold historical values of removed providers. A
/// strict literal would make the whole file fail to parse and every bot unusable, so parsing
/// keeps accepting those historical values and folds them into the only agent provider.
fn legacy_bot_agent_provider_schema() -> Schema {
    enum_(&["codex", "claude", "opencode", "gemini", "glm"])
        .transform(|_| Value::String(ZCODE_AGENT_PROVIDER.as_str().to_string()))
}

/// The current options schema (`botCurrentOptionsSchema`).
pub fn bot_current_options_schema() -> Schema {
    object([
        ("modelSelection", model_selection_schema().optional()),
        ("mode", string().min(1).optional()),
        ("sandboxMode", string().min(1).optional()),
        ("approvalPolicy", string().min(1).optional()),
        // Compatibility with old bot-config.json; the CLI provider is now decided by the ZCode
        // Protocol side configuration.
        ("cli", legacy_bot_agent_provider_schema().optional()),
    ])
    .strict()
}

/// The draft options schema (`botDraftOptionsSchema`).
pub fn bot_draft_options_schema() -> Schema {
    object([
        ("provider", legacy_bot_agent_provider_schema()),
        ("modelSelection", model_selection_schema().optional()),
        ("mode", string().min(1).optional()),
    ])
    .strict()
}

fn bot_elicitation_option_schema() -> Schema {
    object([
        ("value", string()),
        ("label", string()),
        ("description", string().optional()),
    ])
    .strict()
}

fn bot_elicitation_question_schema() -> Schema {
    object([
        ("question", string()),
        ("header", string()),
        ("options", array(bot_elicitation_option_schema())),
        ("multiSelect", boolean().optional()),
    ])
    .strict()
}

fn bot_pending_elicitation_schema() -> Schema {
    object([
        ("taskId", string().min(1)),
        ("requestId", string().min(1)),
        ("runId", string().min(1)),
        (
            "origin",
            zcode_interaction_request_origin_schema().optional(),
        ),
        ("actorKey", string().min(1).optional()),
        ("currentQuestionIndex", number().int().min(0)),
        ("questions", array(bot_elicitation_question_schema())),
        ("answers", record(string(), array(string()))),
        (
            "renderContext",
            object([
                ("kind", literal("plan_approval")),
                ("plan", string().min(1)),
            ])
            .strict()
            .optional(),
        ),
        (
            "expandedCustomAnswerQuestionIndexes",
            array(number().int().min(0)).optional(),
        ),
        ("handledAt", number().optional()),
    ])
    .strict()
}

/// The bot configuration schema (`botConfigSchema`).
pub fn bot_config_schema() -> Schema {
    object([
        ("id", string().min(1)),
        ("name", string()),
        (
            "provider",
            enum_(&[
                "telegram", "webhook", "feishu", "lark", "weixin", "discord", "wecom", "astrbot",
            ]),
        ),
        ("enabled", boolean()),
        ("credentialRef", string().min(1).optional()),
        ("webhookSecretRef", string().min(1).optional()),
        ("webhookUrl", string().url().optional()),
        ("webhookAuthHeaderName", string().min(1).optional()),
        ("feishuAppId", string().min(1).optional()),
        ("providerUserId", string().min(1).optional()),
        ("displayName", string().optional()),
        ("allowedWorkspaces", array(string().min(1))),
        ("allowedCommands", bot_allowed_commands_schema()),
        ("currentOptions", bot_current_options_schema()),
        (
            "replyMode",
            enum_(&[
                "assistant_changes",
                "assistant_toolcalls_changes",
                "summary_changes",
                "streaming_card",
            ]),
        ),
    ])
    .strict()
}

/// The bot configuration file schema (`botsConfigFileSchema`).
pub fn bots_config_file_schema() -> Schema {
    object([
        ("version", literal(3)),
        ("bots", array(bot_config_schema())),
    ])
    .strict()
}

fn bot_state_group_schema() -> Schema {
    object([
        ("chatId", string().trim().min(1)),
        ("chatMode", enum_(&["group", "topic"]).optional()),
        ("threadId", string().trim().min(1).optional()),
        ("rootMessageId", string().min(1).optional()),
        ("topicTitle", string().optional()),
        ("topicUrl", string().url().optional()),
        ("historyEnabled", boolean().optional()),
        ("topicActive", boolean().optional()),
        (
            "preparation",
            array(bot_topic_preparation_schema()).optional(),
        ),
        (
            "topicAliases",
            record(
                string(),
                object([
                    ("taskId", string().min(1)),
                    ("rootMessageId", string().min(1)),
                ])
                .strict(),
            )
            .optional(),
        ),
        ("name", string()),
        ("ownerId", string().min(1)),
        ("enabled", boolean()),
        ("taskIds", array(string().min(1))),
        (
            "taskWorkspaces",
            record(
                string(),
                object([
                    ("workspacePath", string().min(1)),
                    ("workspaceIdentity", string().optional()),
                ])
                .strict(),
            )
            .optional(),
        ),
        ("currentOptions", bot_current_options_schema()),
        ("initiatorId", string().optional()),
        ("authorizationId", string().optional()),
        (
            "deliveries",
            record(string(), bot_group_delivery_schema()).optional(),
        ),
        ("autoReplyGuard", bot_auto_reply_guard_schema().optional()),
        (
            "backgroundHistory",
            bot_background_history_schema().optional(),
        ),
        (
            "inputs",
            record(
                string(),
                object([
                    ("taskId", string().min(1)),
                    ("source", bot_group_input_source_schema()),
                    (
                        "admission",
                        enum_(&["pending", "accepted", "rejected"]).optional(),
                    ),
                    ("progress", bot_group_input_progress_schema().optional()),
                ])
                .strict(),
            )
            .optional(),
        ),
    ])
    .strict()
}

/// The bot state file schema (`botsStateFileSchema`).
pub fn bots_state_file_schema() -> Schema {
    object([
        ("version", literal(3)),
        (
            "bots",
            record(
                string(),
                object([
                    ("botId", string().min(1)),
                    ("group", bot_state_group_schema().optional()),
                    ("workspacePath", string().min(1)),
                    ("workspaceIdentity", string().min(1).optional()),
                    ("workspaceId", string().min(1).optional()),
                    ("projectId", string().min(1).nullable().optional()),
                    ("hostId", string().min(1).optional()),
                    (
                        "additionalDirectories",
                        array(string().min(1)).max(256).optional(),
                    ),
                    ("mode", enum_(&["draft", "task"])),
                    ("activeTaskId", string().min(1).nullable()),
                    ("draftOptions", bot_draft_options_schema().optional()),
                    (
                        "pendingPermissionOptions",
                        array(object([
                            ("requestId", string().min(1)),
                            ("optionId", string().min(1)),
                            ("command", enum_(&["approve", "deny"])),
                            ("label", string().min(1)),
                            ("response", zcode_permission_response_schema()),
                            ("handledAt", number().optional()),
                        ]))
                        .optional(),
                    ),
                    (
                        "pendingElicitation",
                        bot_pending_elicitation_schema().optional(),
                    ),
                    ("telegramOffset", number().optional()),
                    ("weixinGetUpdatesBuf", string().optional()),
                    ("weixinActivatedAt", number().optional()),
                    ("privateBindingId", string().min(1).optional()),
                    ("privateRecipientId", string().min(1).optional()),
                    ("updatedAt", number()),
                ]),
            ),
        ),
    ])
    .strict()
}

/// The default allowed commands.
pub const DEFAULT_BOT_COMMANDS: BotAllowedCommands = BotAllowedCommands {
    status: true,
    new: true,
    workspace: true,
    model: true,
    mode: Some(true),
    thought_level: true,
    sandbox_mode: None,
    approval_policy: None,
    cli: None,
    reply: true,
};

/// The default reply granularity.
pub const DEFAULT_BOT_REPLY_GRANULARITY: BotReplyGranularity =
    BotReplyGranularity::AssistantChanges;

/// The reply granularities a provider supports. Bugfix: the streaming card relies on Feishu /
/// Lark Card JSON 2.0, and other channels can neither render nor update that message form.
pub fn get_supported_bot_reply_granularities(provider: BotProvider) -> Vec<BotReplyGranularity> {
    if is_feishu_bot_provider(provider) {
        vec![BotReplyGranularity::StreamingCard]
    } else {
        BOT_REPLY_GRANULARITIES
            .into_iter()
            .filter(|granularity| *granularity != BotReplyGranularity::StreamingCard)
            .collect()
    }
}

/// Normalizes a reply mode to one the provider supports (the default when absent, the first
/// supported one when unsupported).
pub fn normalize_bot_reply_granularity(
    provider: BotProvider,
    reply_mode: Option<BotReplyGranularity>,
) -> BotReplyGranularity {
    let supported = get_supported_bot_reply_granularities(provider);
    let candidate = reply_mode.unwrap_or(DEFAULT_BOT_REPLY_GRANULARITY);
    if supported.contains(&candidate) {
        candidate
    } else {
        supported[0]
    }
}

/// One provider option of the bot settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BotZCodeProviderOption {
    /// The provider.
    pub id: ZCodeProvider,
    /// The label.
    pub label: &'static str,
}

/// The provider options of the bot settings (`BOT_ZCODE_PROVIDER_OPTIONS`).
pub const BOT_ZCODE_PROVIDER_OPTIONS: [BotZCodeProviderOption; 1] = [BotZCodeProviderOption {
    id: ZCODE_AGENT_PROVIDER,
    label: ZCODE_AGENT_PROVIDER_LABEL,
}];

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn legacy_agent_providers_fold_into_glm() {
        for provider in ["codex", "claude", "opencode", "gemini", "glm"] {
            let draft = bot_draft_options_schema()
                .parse(&json!({"provider": provider}))
                .expect("a historical provider parses");
            assert_eq!(draft["provider"], json!("glm"));
            let current = bot_current_options_schema()
                .parse(&json!({"cli": provider}))
                .expect("a historical cli parses");
            assert_eq!(current["cli"], json!("glm"));
            let typed: BotDraftOptions = zc_schema::typed::from_value(draft).expect("typed");
            assert_eq!(typed.provider, ZCodeProvider::Glm);
        }
    }

    #[test]
    fn unknown_providers_are_still_rejected() {
        assert!(
            bot_draft_options_schema()
                .parse(&json!({"provider": "unknown"}))
                .is_err()
        );
        assert!(
            bot_current_options_schema()
                .parse(&json!({"cli": "unknown"}))
                .is_err()
        );
    }

    #[test]
    fn reply_granularity_follows_the_provider() {
        assert_eq!(
            get_supported_bot_reply_granularities(BotProvider::Lark),
            vec![BotReplyGranularity::StreamingCard]
        );
        assert_eq!(
            normalize_bot_reply_granularity(
                BotProvider::Telegram,
                Some(BotReplyGranularity::StreamingCard)
            ),
            BotReplyGranularity::AssistantChanges
        );
        assert_eq!(
            normalize_bot_reply_granularity(BotProvider::Feishu, None),
            BotReplyGranularity::StreamingCard
        );
        assert_eq!(
            normalize_bot_reply_granularity(
                BotProvider::Discord,
                Some(BotReplyGranularity::SummaryChanges)
            ),
            BotReplyGranularity::SummaryChanges
        );
    }

    #[test]
    fn bot_configs_round_trip() {
        let config = json!({
            "id": "b", "name": "n", "provider": "telegram", "enabled": true,
            "webhookUrl": "https://example.invalid/hook",
            "allowedWorkspaces": ["*"],
            "allowedCommands": {"status": true, "new": true, "workspace": false, "model": true, "thoughtLevel": true, "reply": true},
            "currentOptions": {"mode": "build"},
            "replyMode": "summary_changes"
        });
        let file = json!({"version": 3, "bots": [config]});
        let parsed = bots_config_file_schema().parse(&file).expect("valid");
        assert_eq!(parsed, file);
        let typed: BotsConfigFile = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(serde_json::to_value(&typed).ok(), Some(file));
    }

    #[test]
    fn group_input_sources_check_their_scope() {
        let source = json!({
            "botId": "b", "provider": "feishu", "chatId": "c", "threadId": "t",
            "senderId": "s", "senderName": "S", "messageId": "m2",
            "messages": [
                {"messageId": "m1", "senderId": "s", "senderName": "S", "text": "a", "attachmentIndexes": []},
                {"messageId": "m2", "senderId": "s", "senderName": "S", "text": "b", "attachmentIndexes": [0]}
            ]
        });
        let parsed = bot_group_input_source_schema()
            .parse(&source)
            .expect("valid");
        let typed: BotGroupInputSource = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.provider, FeishuBotProvider::Feishu);
        let mut wrong_tail = source.clone();
        wrong_tail["messageId"] = json!("m1");
        let error = bot_group_input_source_schema()
            .parse(&wrong_tail)
            .expect_err("the batch must end at messageId");
        assert!(error.to_string().contains("Topic batch boundary mismatch"));
        let mut no_thread = source;
        no_thread["threadId"] = Value::Null;
        assert!(bot_group_input_source_schema().parse(&no_thread).is_err());
    }

    #[test]
    fn bot_commands_use_dotted_types() {
        let command: BotCommand =
            serde_json::from_value(json!({"type": "queue.cancel", "commandId": "c"}))
                .expect("a command");
        assert_eq!(
            command,
            BotCommand::QueueCancel {
                command_id: "c".to_string()
            }
        );
        assert_eq!(
            serde_json::to_value(BotCommand::GroupEnable).ok(),
            Some(json!({"type": "group.enable"}))
        );
        assert_eq!(BOT_ZCODE_PROVIDER_OPTIONS[0].label, "ZCode Agent");
        assert_eq!(DEFAULT_BOT_COMMANDS.mode, Some(true));
    }

    const BIND_JSON: &str = r#"{"type":"bind","code":"invented-code"}"#;

    /// The wire form of a bind command of both enums, read and written.
    #[test]
    fn a_bind_command_keeps_its_wire_form() {
        let command: BotCommand = serde_json::from_str(BIND_JSON).expect("a bot command");
        let bridge: crate::bots::bridge::BotsBridgeCommand =
            serde_json::from_str(BIND_JSON).expect("a bridge command");
        assert_eq!(serde_json::to_string(&command).expect("JSON"), BIND_JSON);
        assert_eq!(serde_json::to_string(&bridge).expect("JSON"), BIND_JSON);
    }

    /// No original has these texts: a failure names the case, never the invented code.
    #[test]
    fn the_debug_texts_of_bind_commands_hold_no_code() {
        let command: BotCommand = serde_json::from_str(BIND_JSON).expect("a bot command");
        let bridge: crate::bots::bridge::BotsBridgeCommand =
            serde_json::from_str(BIND_JSON).expect("a bridge command");
        let (command, bridge) = (format!("{command:?}"), format!("{bridge:?}"));
        let cases = [
            ("a bot command", !command.contains("invented-code")),
            ("a bridge command", !bridge.contains("invented-code")),
            (
                "the bot command's text",
                command == "Bind { code: present }",
            ),
            (
                "the bridge command's text",
                bridge == "Bind { code: present }",
            ),
        ];
        let failed: Vec<&str> = cases.iter().filter(|c| !c.1).map(|c| c.0).collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }

    /// No original has these texts: a failure names the case, never the invented secret. The two
    /// "whole text" cases pin that every member but the token prints as a derived text prints it.
    #[test]
    fn the_debug_texts_of_bot_messages_hold_no_context_token() {
        let inbound: BotInboundMessage = serde_json::from_value(json!({
            "botId": "b", "text": "hello",
            "actor": {
                "mentionedBot": true, "provider": "telegram", "botId": "b",
                "providerUserId": "u", "displayName": "D", "chatType": "group", "chatId": "c",
                "threadId": "t", "conversationThreadId": null, "rootMessageId": "r",
                "topicTitle": "T", "topicUrl": "url", "providerMessageId": "m",
                "providerContextToken": "invented-token"
            }
        }))
        .expect("an inbound message");
        let result: BotProviderCallbackResult = serde_json::from_value(json!({
            "ok": true,
            "replies": [{
                "threadId": "t", "conversationThreadId": "ct", "rootMessageId": "r",
                "botId": "b", "provider": "discord", "providerUserId": "u", "text": "hello",
                "providerContextToken": "invented-token", "callbackToastOnly": true,
                "administratorAttention": false, "replyToMessageId": "m",
                "mentionedUserIds": ["x", "y"], "deliveryId": "d", "groupTaskId": "g",
                "groupSourceCommandId": "s"
            }]
        }))
        .expect("a callback result");
        let actor = format!("{:?}", inbound.actor);
        let outbound = format!("{:?}", result.replies[0]);
        let expected_actor = "BotActor { mentioned_bot: Some(true), provider: Telegram, \
            bot_id: \"b\", provider_user_id: \"u\", display_name: Some(\"D\"), chat_type: Group, \
            chat_id: Some(\"c\"), thread_id: Some(\"t\"), conversation_thread_id: Null, \
            root_message_id: Some(\"r\"), topic_title: Some(\"T\"), topic_url: Some(\"url\"), \
            provider_message_id: Some(\"m\"), provider_context_token: \"present\" }";
        let expected_outbound = "BotOutboundMessage { trace: None, content_parts: None, \
            group_card: None, thread_id: Some(\"t\"), conversation_thread_id: Value(\"ct\"), \
            root_message_id: Some(\"r\"), bot_id: \"b\", provider: Discord, \
            provider_user_id: \"u\", text: \"hello\", locale: None, selection: None, \
            elicitation: None, provider_context_token: \"present\", \
            callback_toast_only: Some(true), administrator_attention: Some(false), \
            reply_to_message_id: Some(\"m\"), mentioned_user_ids: Some([\"x\", \"y\"]), \
            delivery_id: Some(\"d\"), group_task_id: Some(\"g\"), \
            group_source_command_id: Some(\"s\") }";
        let covered = |text: &str| text.replace("Some(\"invented-token\")", "\"present\"");
        let cases = [
            ("an actor", !actor.contains("invented-token")),
            (
                "an actor in its holder",
                !format!("{inbound:?}").contains("invented-token"),
            ),
            ("a reply", !outbound.contains("invented-token")),
            (
                "a reply in its holder",
                !format!("{result:?}").contains("invented-token"),
            ),
            (
                "the whole text of an actor",
                covered(&actor) == expected_actor,
            ),
            (
                "the whole text of a reply",
                covered(&outbound) == expected_outbound,
            ),
        ];
        let failed: Vec<&str> = cases.iter().filter(|c| !c.1).map(|c| c.0).collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }
}
