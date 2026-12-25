//! Port of `packages/shared/src/bots/bridge.ts`: the Bots and AstrBot bridge protocol v2 (see
//! .agents/specs/bots-astrbot-bridge.md).
//!
//! Aligned with the official ZCode bot implementation:
//! - ZCodium parses user input centrally (platform adapters only provide text, or translate a
//!   button into the same text command).
//! - Interaction uses the official `selection` abstraction: canonical text plus structured
//!   options / action / token.
//! - Plain-text platforms print the canonical text; structured commands are kept for
//!   programmatic clients.
//!
//! This file only describes the wire contract and does no I/O. The unnamed payload objects get
//! names (`BotsBridgeTextPayload`, `BotsBridgeToolPayload`, `BotsBridgeChangesPayload`,
//! `BotsBridgeNoticePayload`); commands are a tagged enum with inline fields.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::schema::{
    array, boolean, discriminated_union, enum_, literal, number, object, record, string, unknown,
};
use zc_schema::{SafeParse, Schema};

use crate::zcode_task_types_core::{literal_tag, tagged_union};

/// The protocol version.
pub const BOTS_BRIDGE_PROTOCOL_VERSION: u64 = 2;
/// The bridge path.
pub const BOTS_BRIDGE_PATH: &str = "/bots/bridge/v2";

fn non_empty() -> Schema {
    string().trim().min(1)
}

fn timestamp_ms() -> Schema {
    number().int().nonnegative()
}

/// Always `astrbot` on the ZCodium side; the plugin isolates real platforms by id prefix, it is
/// only passed through.
pub fn bots_bridge_channel_schema() -> Schema {
    string().trim().min(1)
}

/// The channel of a bridge message.
pub type BotsBridgeChannel = String;

/// Where a platform message comes from; `externalUserId` must be stable.
pub fn bots_bridge_actor_schema() -> Schema {
    object([
        ("channel", bots_bridge_channel_schema()),
        ("externalUserId", non_empty()),
        ("chatType", enum_(&["private", "group"])),
        ("chatId", non_empty().optional()),
        ("displayName", string().optional()),
    ])
    .strict()
}

/// A private or group chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotsBridgeChatType {
    /// `"private"`
    Private,
    /// `"group"`
    Group,
}

/// The type of [`bots_bridge_actor_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeActor {
    /// The channel.
    pub channel: BotsBridgeChannel,
    /// The stable platform user id.
    pub external_user_id: String,
    /// Private or group chat.
    pub chat_type: BotsBridgeChatType,
    /// The chat id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

// ---- delivery payload ----

/// One changed file.
pub fn bots_bridge_change_file_schema() -> Schema {
    object([
        ("path", string()),
        ("additions", number().int().nonnegative()),
        ("deletions", number().int().nonnegative()),
    ])
    .strict()
}

/// An option of a selection.
pub fn bots_bridge_selection_option_schema() -> Schema {
    object([
        ("id", non_empty()),
        ("label", non_empty()),
        ("description", string().optional()),
    ])
    .strict()
}

/// What a selection is for.
pub fn bots_bridge_selection_kind_schema() -> Schema {
    enum_(&["permission", "elicitation", "menu"])
}

/// The metadata of a selection.
pub fn bots_bridge_selection_meta_schema() -> Schema {
    object([
        ("kind", bots_bridge_selection_kind_schema()),
        (
            "currentQuestionIndex",
            number().int().nonnegative().optional(),
        ),
        ("total", number().int().nonnegative().optional()),
        ("multiSelect", boolean().optional()),
        (
            "status",
            enum_(&["pending", "completed", "cancelled"]).optional(),
        ),
        ("planApproval", string().optional()),
    ])
    .strict()
}

/// The interaction payload: the official `selection` abstraction. `text` is the canonical
/// rendering (the options plus the command each option sends), printed as is by plain-text
/// platforms. `options[].id` is the selected value **as the runtime sees it** (the optionId of a
/// permission, the option.value of an elicitation); the canonical text shows 1-based numbers,
/// and parsing accepts both.
pub fn bots_bridge_selection_payload_schema() -> Schema {
    object([
        ("type", literal("selection")),
        ("selectionId", non_empty()),
        ("title", string()),
        ("text", string()),
        ("options", array(bots_bridge_selection_option_schema())),
        ("action", non_empty()),
        ("requestId", non_empty().optional()),
        ("token", non_empty().optional()),
        ("cancelLabel", string().optional()),
        ("showCancel", boolean().optional()),
        ("meta", bots_bridge_selection_meta_schema().optional()),
    ])
    .strict()
}

/// A delivery payload.
pub fn bots_bridge_delivery_payload_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            object([
                ("type", literal("text")),
                ("text", string()),
                // true when a streaming card updates the same message.
                ("replace", boolean().optional()),
            ])
            .strict(),
            object([
                ("type", literal("tool")),
                ("toolId", non_empty()),
                ("title", string()),
                (
                    "status",
                    enum_(&["pending", "in_progress", "completed", "failed", "denied"]),
                ),
                ("summary", string().optional()),
            ])
            .strict(),
            object([
                ("type", literal("changes")),
                ("fileCount", number().int().nonnegative()),
                ("files", array(bots_bridge_change_file_schema())),
            ])
            .strict(),
            object([
                ("type", literal("notice")),
                ("level", enum_(&["info", "warn", "error"])),
                ("message", string()),
            ])
            .strict(),
            bots_bridge_selection_payload_schema(),
        ],
    )
}

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotsBridgeChangeFile {
    /// The path.
    pub path: String,
    /// Added lines.
    pub additions: u64,
    /// Removed lines.
    pub deletions: u64,
}

/// The type of [`bots_bridge_selection_option_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotsBridgeSelectionOption {
    /// The runtime value of the option.
    pub id: String,
    /// The label.
    pub label: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// What a selection is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotsBridgeSelectionKind {
    /// `"permission"`
    Permission,
    /// `"elicitation"`
    Elicitation,
    /// `"menu"`
    Menu,
}

/// The state of a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotsBridgeSelectionStatus {
    /// `"pending"`
    Pending,
    /// `"completed"`
    Completed,
    /// `"cancelled"`
    Cancelled,
}

/// The type of [`bots_bridge_selection_meta_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeSelectionMeta {
    /// What the selection is for.
    pub kind: BotsBridgeSelectionKind,
    /// The current question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_question_index: Option<u64>,
    /// The number of questions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// Whether several options may be chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi_select: Option<bool>,
    /// The state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<BotsBridgeSelectionStatus>,
    /// The plan approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_approval: Option<String>,
}

literal_tag!(
    /// The tag of [`BotsBridgeSelectionPayload`].
    BotsBridgeSelectionPayloadType => "selection"
);
literal_tag!(
    /// The tag of [`BotsBridgeTextPayload`].
    BotsBridgeTextPayloadType => "text"
);
literal_tag!(
    /// The tag of [`BotsBridgeToolPayload`].
    BotsBridgeToolPayloadType => "tool"
);
literal_tag!(
    /// The tag of [`BotsBridgeChangesPayload`].
    BotsBridgeChangesPayloadType => "changes"
);
literal_tag!(
    /// The tag of [`BotsBridgeNoticePayload`].
    BotsBridgeNoticePayloadType => "notice"
);

/// The type of [`bots_bridge_selection_payload_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeSelectionPayload {
    /// Always `"selection"`.
    #[serde(rename = "type")]
    pub type_: BotsBridgeSelectionPayloadType,
    /// The selection id.
    pub selection_id: String,
    /// The title.
    pub title: String,
    /// The canonical text.
    pub text: String,
    /// The options.
    pub options: Vec<BotsBridgeSelectionOption>,
    /// The action.
    pub action: String,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The cancel label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_label: Option<String>,
    /// Whether a cancel choice is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_cancel: Option<bool>,
    /// The metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<BotsBridgeSelectionMeta>,
}

/// A text delivery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotsBridgeTextPayload {
    /// Always `"text"`.
    #[serde(rename = "type")]
    pub type_: BotsBridgeTextPayloadType,
    /// The text.
    pub text: String,
    /// Whether it replaces the previous message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace: Option<bool>,
}

/// The state of a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotsBridgeToolStatus {
    /// `"pending"`
    Pending,
    /// `"in_progress"`
    InProgress,
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"denied"`
    Denied,
}

/// A tool delivery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeToolPayload {
    /// Always `"tool"`.
    #[serde(rename = "type")]
    pub type_: BotsBridgeToolPayloadType,
    /// The tool id.
    pub tool_id: String,
    /// The title.
    pub title: String,
    /// The state.
    pub status: BotsBridgeToolStatus,
    /// The summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// A changes delivery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeChangesPayload {
    /// Always `"changes"`.
    #[serde(rename = "type")]
    pub type_: BotsBridgeChangesPayloadType,
    /// The number of files.
    pub file_count: u64,
    /// The files.
    pub files: Vec<BotsBridgeChangeFile>,
}

/// The level of a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotsBridgeNoticeLevel {
    /// `"info"`
    Info,
    /// `"warn"`
    Warn,
    /// `"error"`
    Error,
}

/// A notice delivery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotsBridgeNoticePayload {
    /// Always `"notice"`.
    #[serde(rename = "type")]
    pub type_: BotsBridgeNoticePayloadType,
    /// The level.
    pub level: BotsBridgeNoticeLevel,
    /// The message.
    pub message: String,
}

tagged_union!(
    /// The type of [`bots_bridge_delivery_payload_schema`].
    pub enum BotsBridgeDeliveryPayload("type") {
        /// Text.
        Text(BotsBridgeTextPayload) = "text",
        /// A tool.
        Tool(BotsBridgeToolPayload) = "tool",
        /// File changes.
        Changes(BotsBridgeChangesPayload) = "changes",
        /// A notice.
        Notice(BotsBridgeNoticePayload) = "notice",
        /// A selection.
        Selection(BotsBridgeSelectionPayload) = "selection",
    }
);

// ---- command ----

/// A command from the client.
pub fn bots_bridge_command_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            // User text passed through as is; ZCodium parses it centrally (/new, /permission,
            // free input, ...).
            object([("type", literal("prompt")), ("text", string())]).strict(),
            object([("type", literal("bind")), ("code", non_empty())]).strict(),
            object([("type", literal("unbind"))]).strict(),
            object([("type", literal("new"))]).strict(),
            object([("type", literal("stop"))]).strict(),
            object([("type", literal("cancel"))]).strict(),
            object([("type", literal("status"))]).strict(),
            object([("type", literal("help"))]).strict(),
            object([("type", literal("workspace.set")), ("value", non_empty())]).strict(),
            // Structured interaction answers (the same as the official webhook side path); the
            // plugin uses text commands by default.
            object([
                ("type", literal("permission.respond")),
                ("requestId", non_empty()),
                ("optionId", non_empty()),
            ])
            .strict(),
            object([
                ("type", literal("elicitation.respond")),
                ("requestId", non_empty()),
                ("token", non_empty().optional()),
                ("action", enum_(&["accept", "decline", "cancel"])),
                ("content", record(string(), unknown()).optional()),
            ])
            .strict(),
        ],
    )
}

/// The answer to an elicitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotsBridgeElicitationAction {
    /// `"accept"`
    Accept,
    /// `"decline"`
    Decline,
    /// `"cancel"`
    Cancel,
}

/// The type of [`bots_bridge_command_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum BotsBridgeCommand {
    /// `prompt`
    #[serde(rename = "prompt")]
    Prompt {
        /// The user text.
        text: String,
    },
    /// `bind`
    #[serde(rename = "bind")]
    Bind {
        /// The binding code.
        code: super::BotBindCode,
    },
    /// `unbind`
    #[serde(rename = "unbind")]
    Unbind,
    /// `new`
    #[serde(rename = "new")]
    New,
    /// `stop`
    #[serde(rename = "stop")]
    Stop,
    /// `cancel`
    #[serde(rename = "cancel")]
    Cancel,
    /// `status`
    #[serde(rename = "status")]
    Status,
    /// `help`
    #[serde(rename = "help")]
    Help,
    /// `workspace.set`
    #[serde(rename = "workspace.set")]
    WorkspaceSet {
        /// The workspace.
        value: String,
    },
    /// `permission.respond`
    #[serde(rename = "permission.respond")]
    PermissionRespond {
        /// The request.
        request_id: String,
        /// The chosen option.
        option_id: String,
    },
    /// `elicitation.respond`
    #[serde(rename = "elicitation.respond")]
    ElicitationRespond {
        /// The request.
        request_id: String,
        /// The token.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
        /// The answer.
        action: BotsBridgeElicitationAction,
        /// The content.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<Map<String, Value>>,
    },
}

// ---- frames ----

fn frame(kind: &'static str, fields: Vec<(&'static str, Schema)>) -> Schema {
    let mut shape: Vec<(&'static str, Schema)> = vec![
        ("v", literal(BOTS_BRIDGE_PROTOCOL_VERSION)),
        ("id", non_empty()),
        ("kind", literal(kind)),
    ];
    shape.extend(fields);
    object(shape).strict()
}

/// Where a binding resumes.
pub fn bots_bridge_resume_cursor_schema() -> Schema {
    object([
        ("bindingId", non_empty()),
        ("seq", number().int().nonnegative()),
    ])
    .strict()
}

/// The type of [`bots_bridge_resume_cursor_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeResumeCursor {
    /// The binding.
    pub binding_id: String,
    /// The last sequence seen.
    pub seq: u64,
}

/// The hello frame.
pub fn bots_bridge_hello_frame_schema() -> Schema {
    frame(
        "hello",
        vec![
            ("clientId", non_empty()),
            ("clientVersion", string().optional()),
            ("channels", array(bots_bridge_channel_schema())),
            (
                "resume",
                array(bots_bridge_resume_cursor_schema()).optional(),
            ),
        ],
    )
}

/// The welcome frame.
pub fn bots_bridge_welcome_frame_schema() -> Schema {
    frame(
        "welcome",
        vec![
            ("inReplyTo", non_empty()),
            ("serverVersion", string().optional()),
            ("enabled", boolean()),
            ("workspaceCount", number().int().nonnegative()),
        ],
    )
}

/// The command frame.
pub fn bots_bridge_command_frame_schema() -> Schema {
    frame(
        "command",
        vec![
            ("commandId", non_empty()),
            ("actor", bots_bridge_actor_schema()),
            ("command", bots_bridge_command_schema()),
        ],
    )
}

/// The accepted frame.
pub fn bots_bridge_accepted_frame_schema() -> Schema {
    frame(
        "accepted",
        vec![
            ("inReplyTo", non_empty()),
            ("streamId", non_empty()),
            ("bindingId", non_empty().optional()),
        ],
    )
}

/// The delivery frame.
pub fn bots_bridge_delivery_frame_schema() -> Schema {
    frame(
        "delivery",
        vec![
            ("bindingId", non_empty()),
            ("streamId", non_empty()),
            ("seq", number().int().positive()),
            ("createdAt", timestamp_ms()),
            ("payload", bots_bridge_delivery_payload_schema()),
        ],
    )
}

/// The final state of a stream.
pub fn bots_bridge_stream_state_schema() -> Schema {
    enum_(&["completed", "failed", "stopped", "awaiting_input"])
}

/// One value of [`bots_bridge_stream_state_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotsBridgeStreamState {
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"stopped"`
    Stopped,
    /// `"awaiting_input"`
    AwaitingInput,
}

/// The status frame.
pub fn bots_bridge_status_frame_schema() -> Schema {
    frame(
        "status",
        vec![
            ("bindingId", non_empty()),
            ("streamId", non_empty()),
            ("state", bots_bridge_stream_state_schema()),
            ("message", string().optional()),
        ],
    )
}

/// The client acknowledges a delivery.
pub fn bots_bridge_ack_frame_schema() -> Schema {
    frame(
        "ack",
        vec![
            ("inReplyTo", non_empty()),
            ("ok", boolean()),
            ("error", string().optional()),
        ],
    )
}

/// The error frame.
pub fn bots_bridge_error_frame_schema() -> Schema {
    frame(
        "error",
        vec![
            ("inReplyTo", non_empty().optional()),
            ("code", non_empty()),
            ("message", string()),
        ],
    )
}

/// The frames a client sends.
pub fn bots_bridge_client_frame_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            bots_bridge_hello_frame_schema(),
            bots_bridge_command_frame_schema(),
            bots_bridge_ack_frame_schema(),
            bots_bridge_error_frame_schema(),
        ],
    )
}

/// The frames the server sends.
pub fn bots_bridge_server_frame_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            bots_bridge_welcome_frame_schema(),
            bots_bridge_accepted_frame_schema(),
            bots_bridge_delivery_frame_schema(),
            bots_bridge_status_frame_schema(),
            bots_bridge_error_frame_schema(),
        ],
    )
}

macro_rules! frame_kind {
    ($name:ident => $value:literal) => {
        literal_tag!(
            #[doc = concat!("The kind of a `", $value, "` frame.")]
            $name => $value
        );
    };
}

frame_kind!(BotsBridgeHelloKind => "hello");
frame_kind!(BotsBridgeWelcomeKind => "welcome");
frame_kind!(BotsBridgeCommandKind => "command");
frame_kind!(BotsBridgeAcceptedKind => "accepted");
frame_kind!(BotsBridgeDeliveryKind => "delivery");
frame_kind!(BotsBridgeStatusKind => "status");
frame_kind!(BotsBridgeAckKind => "ack");
frame_kind!(BotsBridgeErrorKind => "error");

/// The type of [`bots_bridge_hello_frame_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeHelloFrame {
    /// The protocol version, always 2.
    pub v: u64,
    /// The frame id.
    pub id: String,
    /// Always `"hello"`.
    pub kind: BotsBridgeHelloKind,
    /// The client.
    pub client_id: String,
    /// The client version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_version: Option<String>,
    /// The channels the client serves.
    pub channels: Vec<BotsBridgeChannel>,
    /// Where bindings resume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<Vec<BotsBridgeResumeCursor>>,
}

/// The type of [`bots_bridge_welcome_frame_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeWelcomeFrame {
    /// The protocol version, always 2.
    pub v: u64,
    /// The frame id.
    pub id: String,
    /// Always `"welcome"`.
    pub kind: BotsBridgeWelcomeKind,
    /// The hello frame answered.
    pub in_reply_to: String,
    /// The server version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_version: Option<String>,
    /// Whether bots are enabled.
    pub enabled: bool,
    /// The number of workspaces.
    pub workspace_count: u64,
}

/// The type of [`bots_bridge_command_frame_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeCommandFrame {
    /// The protocol version, always 2.
    pub v: u64,
    /// The frame id.
    pub id: String,
    /// Always `"command"`.
    pub kind: BotsBridgeCommandKind,
    /// The command id.
    pub command_id: String,
    /// Who sent it.
    pub actor: BotsBridgeActor,
    /// The command.
    pub command: BotsBridgeCommand,
}

/// The type of [`bots_bridge_accepted_frame_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeAcceptedFrame {
    /// The protocol version, always 2.
    pub v: u64,
    /// The frame id.
    pub id: String,
    /// Always `"accepted"`.
    pub kind: BotsBridgeAcceptedKind,
    /// The command frame answered.
    pub in_reply_to: String,
    /// The stream of the command.
    pub stream_id: String,
    /// The binding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding_id: Option<String>,
}

/// The type of [`bots_bridge_delivery_frame_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeDeliveryFrame {
    /// The protocol version, always 2.
    pub v: u64,
    /// The frame id.
    pub id: String,
    /// Always `"delivery"`.
    pub kind: BotsBridgeDeliveryKind,
    /// The binding.
    pub binding_id: String,
    /// The stream.
    pub stream_id: String,
    /// The sequence, positive.
    pub seq: u64,
    /// When it was created (epoch milliseconds).
    pub created_at: i64,
    /// The payload.
    pub payload: BotsBridgeDeliveryPayload,
}

/// The type of [`bots_bridge_status_frame_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeStatusFrame {
    /// The protocol version, always 2.
    pub v: u64,
    /// The frame id.
    pub id: String,
    /// Always `"status"`.
    pub kind: BotsBridgeStatusKind,
    /// The binding.
    pub binding_id: String,
    /// The stream.
    pub stream_id: String,
    /// The final state.
    pub state: BotsBridgeStreamState,
    /// The message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The type of [`bots_bridge_ack_frame_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeAckFrame {
    /// The protocol version, always 2.
    pub v: u64,
    /// The frame id.
    pub id: String,
    /// Always `"ack"`.
    pub kind: BotsBridgeAckKind,
    /// The delivery acknowledged.
    pub in_reply_to: String,
    /// Whether it was handled.
    pub ok: bool,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The type of [`bots_bridge_error_frame_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BotsBridgeErrorFrame {
    /// The protocol version, always 2.
    pub v: u64,
    /// The frame id.
    pub id: String,
    /// Always `"error"`.
    pub kind: BotsBridgeErrorKind,
    /// The frame it answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_reply_to: Option<String>,
    /// The error code.
    pub code: String,
    /// The message.
    pub message: String,
}

tagged_union!(
    /// The type of [`bots_bridge_client_frame_schema`].
    pub enum BotsBridgeClientFrame("kind") {
        /// Hello.
        Hello(BotsBridgeHelloFrame) = "hello",
        /// A command.
        Command(BotsBridgeCommandFrame) = "command",
        /// An acknowledgement.
        Ack(BotsBridgeAckFrame) = "ack",
        /// An error.
        Error(BotsBridgeErrorFrame) = "error",
    }
);

tagged_union!(
    /// The type of [`bots_bridge_server_frame_schema`].
    pub enum BotsBridgeServerFrame("kind") {
        /// Welcome.
        Welcome(BotsBridgeWelcomeFrame) = "welcome",
        /// Accepted.
        Accepted(BotsBridgeAcceptedFrame) = "accepted",
        /// A delivery.
        Delivery(Box<BotsBridgeDeliveryFrame>) = "delivery",
        /// A status.
        Status(BotsBridgeStatusFrame) = "status",
        /// An error.
        Error(BotsBridgeErrorFrame) = "error",
    }
);

/// `botsBridgeClientFrameSchema.safeParse(input)`.
pub fn safe_parse_bots_bridge_client_frame(input: &Value) -> SafeParse {
    bots_bridge_client_frame_schema().safe_parse(input)
}

/// `botsBridgeServerFrameSchema.safeParse(input)`.
pub fn safe_parse_bots_bridge_server_frame(input: &Value) -> SafeParse {
    bots_bridge_server_frame_schema().safe_parse(input)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn client_frames_round_trip() {
        let command = json!({"v": 2, "id": "f1", "kind": "command", "commandId": "c1",
            "actor": {"channel": "astrbot", "externalUserId": "u", "chatType": "group",
                "chatId": "g"},
            "command": {"type": "elicitation.respond", "requestId": "r", "action": "accept",
                "content": {"a": 1}}});
        let parsed = safe_parse_bots_bridge_client_frame(&command);
        assert!(parsed.success);
        let typed: BotsBridgeClientFrame =
            zc_schema::typed::from_value(parsed.data.expect("data")).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), command);
        assert!(
            !safe_parse_bots_bridge_client_frame(&json!({"v": 1, "id": "f",
            "kind": "ack", "inReplyTo": "x", "ok": true}))
            .success
        );
        let workspace: BotsBridgeCommand =
            serde_json::from_value(json!({"type": "workspace.set", "value": "/w"})).expect("typed");
        assert_eq!(
            workspace,
            BotsBridgeCommand::WorkspaceSet {
                value: "/w".to_owned()
            }
        );
    }

    #[test]
    fn server_frames_round_trip() {
        let delivery = json!({"v": 2, "id": "d1", "kind": "delivery", "bindingId": "b",
            "streamId": "s", "seq": 1, "createdAt": 5,
            "payload": {"type": "selection", "selectionId": "sel", "title": "T", "text": "1. ok",
                "options": [{"id": "allow", "label": "Allow"}], "action": "permission",
                "meta": {"kind": "permission", "status": "pending"}}});
        let parsed = safe_parse_bots_bridge_server_frame(&delivery);
        assert!(parsed.success);
        let typed: BotsBridgeServerFrame =
            zc_schema::typed::from_value(parsed.data.expect("data")).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), delivery);
        assert!(
            !safe_parse_bots_bridge_server_frame(&json!({"v": 2, "id": "d",
            "kind": "delivery", "bindingId": "b", "streamId": "s", "seq": 0, "createdAt": 5,
            "payload": {"type": "text", "text": "x"}}))
            .success
        );
    }
}
