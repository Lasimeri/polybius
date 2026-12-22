//! Port of `apps/zcode-cli/packages/tui/src/types.ts` (355 lines), in part: the selection types a
//! command hands the TUI to draw as a list to choose from ([`TuiSelection`], [`TuiSelectionItem`],
//! [`TuiSelectionPlacement`]); the chat screen's `/resume` menu is one (lanes/t3/STATUS.md).
//!
//! Not ported yet: `TuiSelectionInput` and `TuiSelectionPending` (an item that asks for typed
//! input, or runs its command while the panel waits): no selection of the screen has such an
//! item, so [`TuiSelectionItem`] has no `input` and no `pending` field. `TuiOptions` and the
//! callback types it holds (`TuiSubmitPrompt`, `TuiSendInput`, the readers and subscribers):
//! the screen drives its runtime through its own client (polybius `chat_*`).
//!
//! Ported for the session event lane (t16): the prompt input ([`TuiPromptInput`],
//! [`TuiPromptAttachment`]), `TuiModelOption` (= `ZCodeModelOption`), the clipboard image, the
//! slash command suggestion, the effort option, the submit result with its restored transcript
//! ([`TuiSubmitPromptResult`], [`TuiRestoredMessage`], [`TuiRestoredTranscriptPart`]) and the
//! send result ([`TuiSendInputResult`]).

use serde::{Deserialize, Serialize};
use zc_contracts::config::index::{SupportedLocale, UiThemePreference};
use zc_contracts::interfaces::session_port::{CollaborationMode, TurnSteerResult};
use zc_contracts::model::index::ModelUsageSummary;
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;
use zc_shared::model_selection::ModelSelection;

use crate::app_model::{MessageRole, ToolPartStatus};

/// `TuiContextUsage`: `contextUsed` and `contextWindow` of the session projection.
pub type TuiContextUsage = crate::app_model::ContextUsage;

/// `TuiImageMediaType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TuiImageMediaType {
    /// `image/png`.
    #[serde(rename = "image/png")]
    Png,
    /// `image/jpeg`.
    #[serde(rename = "image/jpeg")]
    Jpeg,
    /// `image/gif`.
    #[serde(rename = "image/gif")]
    Gif,
    /// `image/webp`.
    #[serde(rename = "image/webp")]
    Webp,
}

impl TuiImageMediaType {
    /// The media type text.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }
}

/// `TuiClipboardImage`: an image read from the clipboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuiClipboardImage {
    /// The `data:` URL.
    pub data_url: String,
    /// The media type.
    pub media_type: TuiImageMediaType,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

/// `TuiSlashCommandSuggestion`: a slash command the input box offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TuiSlashCommandSuggestion {
    /// Other names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
    /// The name (with its slash).
    pub name: String,
    /// The summary.
    pub summary: String,
    /// The usage.
    pub usage: String,
}

/// `TuiEffortOption`: a reasoning effort the picker offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TuiEffortOption {
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The id.
    pub id: String,
    /// The label.
    pub label: String,
}

/// The tool form of [`TuiRestoredTranscriptPart`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuiRestoredToolPart {
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The tool input.
    pub input: serde_json::Map<String, serde_json::Value>,
    /// The output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// The result display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_display: Option<ToolResultDisplayPayload>,
    /// The status.
    pub status: ToolPartStatus,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The call id.
    pub tool_call_id: String,
    /// The tool.
    pub tool_name: String,
}

/// `TuiRestoredTranscriptPart`: a persisted part a resumed session replays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TuiRestoredTranscriptPart {
    /// Text.
    #[serde(rename = "text")]
    Text {
        /// The text.
        text: String,
    },
    /// Reasoning.
    #[serde(rename = "thought")]
    Thought {
        /// The text.
        text: String,
    },
    /// A tool call.
    #[serde(rename = "tool")]
    Tool(Box<TuiRestoredToolPart>),
}

/// One entry of `TuiSubmitPromptResult.restoredMessages` (role `agent`, `system` or `user`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TuiRestoredMessage {
    /// The id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The content.
    pub content: String,
    /// The parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<TuiRestoredTranscriptPart>>,
    /// The role.
    pub role: MessageRole,
}

/// `TuiSubmitPromptResult`: what a submitted prompt or command answers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TuiSubmitPromptResult {
    /// `effortOptions`.
    pub effort_options: Option<Vec<TuiEffortOption>>,
    /// `modelOptions`.
    pub model_options: Option<Vec<TuiModelOption>>,
    /// `locale`.
    pub locale: Option<SupportedLocale>,
    /// `loginRequired`.
    pub login_required: Option<bool>,
    /// `mode`.
    pub mode: Option<CollaborationMode>,
    /// `model`.
    pub model: Option<String>,
    /// `theme`.
    pub theme: Option<UiThemePreference>,
    /// `projection` (`Partial<TuiContextUsage>`).
    pub projection: Option<TuiContextUsage>,
    /// `response`.
    pub response: String,
    /// `resetSessionProjection`.
    pub reset_session_projection: Option<bool>,
    /// `restoredMessages`.
    pub restored_messages: Option<Vec<TuiRestoredMessage>>,
    /// `selection`.
    pub selection: Option<TuiSelection>,
    /// `sessionId`.
    pub session_id: Option<String>,
    /// `thoughtLevel`.
    pub thought_level: Option<String>,
    /// `traceId`.
    pub trace_id: Option<String>,
    /// `turnId`.
    pub turn_id: Option<String>,
    /// `usage`.
    pub usage: Option<ModelUsageSummary>,
}

/// `TuiSendInputResult`: a send while a turn runs started a turn, ran a command, or was handed
/// to the steer queue (`TurnSteerResult`).
#[derive(Debug, Clone, PartialEq)]
pub enum TuiSendInputResult {
    /// `kind: "started_turn"`.
    StartedTurn(TuiSubmitPromptResult),
    /// `kind: "command_result"`.
    CommandResult(TuiSubmitPromptResult),
    /// A `TurnSteerResult` (`queued` or `rejected`).
    Steer(TurnSteerResult),
}

/// `TuiModelOption`: a model the picker offers.
pub type TuiModelOption = zc_shared::zcode_protocol::index::ZCodeModelOption;

/// `"file" | "image" | "pdf" | "url"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TuiPromptAttachmentType {
    /// A file.
    #[serde(rename = "file")]
    File,
    /// An image.
    #[serde(rename = "image")]
    Image,
    /// A PDF.
    #[serde(rename = "pdf")]
    Pdf,
    /// A URL.
    #[serde(rename = "url")]
    Url,
}

/// An attachment of a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TuiPromptAttachment {
    /// The kind.
    #[serde(rename = "type")]
    pub type_: TuiPromptAttachmentType,
    /// The path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

/// The object form of [`TuiPromptInput`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuiPrompt {
    /// The text.
    pub text: String,
    /// The attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<TuiPromptAttachment>>,
    /// Model picker commands retain the reference separately from their display text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
}

/// `TuiPromptInput`: a plain string or a prompt with attachments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TuiPromptInput {
    /// Plain text.
    Text(String),
    /// Text with attachments or a model reference.
    Prompt(TuiPrompt),
}

/// Where the TUI draws a selection (`placement`): `"action"` in place of the input area, as the
/// approval panel; `"composer"` above the input box, which stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiSelectionPlacement {
    /// `"action"`.
    Action,
    /// `"composer"`.
    Composer,
}

/// One row of a selection (`TuiSelectionItem`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiSelectionItem {
    /// What choosing the row submits (`/resume <id>`).
    pub command: String,
    /// Why the row cannot be chosen (drawn muted, Enter shows the reason).
    pub disabled_reason: Option<String>,
    /// The row's identity (the React key).
    pub id: String,
    /// More texts the filter matches (`keywords`; empty when the original has none).
    pub keywords: Vec<String>,
    /// The detail in parentheses after `secondary`.
    pub meta: Option<String>,
    /// The row's name.
    pub primary: String,
    /// The detail.
    pub secondary: Option<String>,
}

/// A list to choose from (`TuiSelection`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuiSelection {
    /// The text in place of the rows when none is left (`emptyMessage`).
    pub empty_message: String,
    /// `filterable`: `Some(false)` turns typing to filter off.
    pub filterable: Option<bool>,
    /// The help after the filter on the helper line.
    pub help: Option<String>,
    /// The rows.
    pub items: Vec<TuiSelectionItem>,
    /// Where it is drawn (`None`: as `"action"`).
    pub placement: Option<TuiSelectionPlacement>,
    /// The first text row.
    pub prompt: String,
    /// The row selected when it opens (`selectedIndex`, 0 when `None`).
    pub selected_index: Option<i64>,
    /// The title in the top border.
    pub title: String,
}
