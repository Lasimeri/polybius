//! Port of `apps/zcode-cli/packages/tui/src/types.ts` (355 lines): what the terminal interface
//! and the command line exchange: the options the interface starts with ([`TuiOptions`]), the
//! callbacks among them, the prompt input, the submit result, and the selection a command hands
//! over to be drawn as a list to choose from ([`TuiSelection`]).
//!
//! Differences:
//! - A callback is an `Arc<dyn Fn ... + Send + Sync>` that blocks; an `AbortSignal` is a
//!   `CancelToken`. A rejection is the text the original reads from the error (`error.message`,
//!   else `String(error)`). A subscription returns the closure that ends it.
//! - `TuiSetModeResult` and `TuiModeOption` live in the modules that were ported first
//!   (`app_mode`, `app_mode_command`) and are re-exported here. `TuiSwitchableMode` (`plan`,
//!   `build`, `edit`, `yolo`, `guarded`) is the whole [`CollaborationMode`]: nothing offers
//!   `auto`.
//! - The three streams are shared `File`s ([`TuiStream`]).

use std::collections::HashSet;
use std::fs::File;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use zc_contracts::config::index::{SupportedLocale, UiThemeMode, UiThemePreference};
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::mcp_port::McpServerStatus;
use zc_contracts::interfaces::permission_port::{
    PermissionBrokerRequest, PermissionBrokerRequestOptions, PermissionBrokerResult,
};
use zc_contracts::interfaces::session_port::{CollaborationMode, InputDelivery, TurnSteerResult};
use zc_contracts::interfaces::shared::{JsRecord, TurnId};
use zc_contracts::model::index::ModelUsageSummary;
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;
use zc_json::Maybe;
use zc_rt::CancelToken;
use zc_shared::model_selection::ModelSelection;
use zc_shared::zcode_protocol::index::ZCodeSessionSubagentsResult;
use zc_shared::zcode_protocol_v4::workflow_runs_reducer::WorkflowRunProgressEnvelope;

pub use crate::app_mode::TuiSetModeResult;
pub use crate::app_mode_command::TuiModeOption;
use crate::app_model::{MessageRole, ToolPartStatus};

/// `TuiSessionMetadata`: the part of a [`TuiSubmitPromptResult`] that describes the session.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TuiSessionMetadata {
    /// `locale`.
    pub locale: Option<SupportedLocale>,
    /// `model`.
    pub model: Option<String>,
    /// `theme`.
    pub theme: Option<UiThemePreference>,
    /// `thoughtLevel`.
    pub thought_level: Option<String>,
    /// `modelOptions`.
    pub model_options: Option<Vec<TuiModelOption>>,
    /// `effortOptions`.
    pub effort_options: Option<Vec<TuiEffortOption>>,
    /// `loginRequired`.
    pub login_required: Option<bool>,
}

/// `TuiSwitchableMode`.
pub type TuiSwitchableMode = CollaborationMode;

/// `TuiSetMode`.
pub type TuiSetMode =
    Arc<dyn Fn(TuiSwitchableMode) -> Result<TuiSetModeResult, String> + Send + Sync>;

/// `TuiReadClipboardImage`: `None` when the clipboard holds no image.
pub type TuiReadClipboardImage =
    Arc<dyn Fn(&CancelToken) -> Result<Option<TuiClipboardImage>, String> + Send + Sync>;

/// `TuiWriteClipboardText`.
pub type TuiWriteClipboardText = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// `TuiWorkspacePathKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TuiWorkspacePathKind {
    /// A directory.
    #[serde(rename = "directory")]
    Directory,
    /// A file.
    #[serde(rename = "file")]
    File,
}

/// `TuiWorkspacePathSuggestion`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TuiWorkspacePathSuggestion {
    /// The kind.
    pub kind: TuiWorkspacePathKind,
    /// The path in the workspace.
    pub path: String,
}

/// `TuiWorkspacePathSuggestionResult`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TuiWorkspacePathSuggestionResult {
    /// The paths.
    pub items: Vec<TuiWorkspacePathSuggestion>,
    /// There were more than the limit.
    pub truncated: bool,
}

/// The request of [`TuiListWorkspacePathSuggestions`].
#[derive(Debug, Clone, Default)]
pub struct TuiWorkspacePathSuggestionRequest {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `limit`.
    pub limit: Option<usize>,
    /// `token`: what was typed after the `@`.
    pub token: String,
}

/// `TuiListWorkspacePathSuggestions`.
pub type TuiListWorkspacePathSuggestions = Arc<
    dyn Fn(&TuiWorkspacePathSuggestionRequest) -> Result<TuiWorkspacePathSuggestionResult, String>
        + Send
        + Sync,
>;

/// `TuiRequestPermission`.
pub type TuiRequestPermission = Arc<
    dyn Fn(
            &PermissionBrokerRequest,
            Option<&PermissionBrokerRequestOptions>,
        ) -> Result<PermissionBrokerResult, String>
        + Send
        + Sync,
>;

/// The sink of session events (`onEvent`, and the one a subscription is given).
pub type TuiSessionEventSink = Arc<dyn Fn(&SessionEvent) + Send + Sync>;

/// The options of [`TuiSubmitPrompt`].
#[derive(Clone)]
pub struct TuiSubmitPromptOptions {
    /// `abortSignal`.
    pub abort_signal: CancelToken,
    /// `onEvent`.
    pub on_event: Option<TuiSessionEventSink>,
    /// `requestPermission`.
    pub request_permission: Option<TuiRequestPermission>,
}

/// `TuiSubmitPrompt`.
pub type TuiSubmitPrompt = Arc<
    dyn Fn(&TuiPromptInput, &TuiSubmitPromptOptions) -> Result<TuiSubmitPromptResult, String>
        + Send
        + Sync,
>;

/// The options of [`TuiSendInput`].
#[derive(Clone, Default)]
pub struct TuiSendInputOptions {
    /// `abortSignal`.
    pub abort_signal: Option<CancelToken>,
    /// `delivery`.
    pub delivery: Option<InputDelivery>,
    /// `expectedTurnId`.
    pub expected_turn_id: Option<TurnId>,
    /// `onEvent`.
    pub on_event: Option<TuiSessionEventSink>,
    /// `requestPermission`.
    pub request_permission: Option<TuiRequestPermission>,
}

/// `TuiSendInput`.
pub type TuiSendInput = Arc<
    dyn Fn(&TuiPromptInput, &TuiSendInputOptions) -> Result<TuiSendInputResult, String>
        + Send
        + Sync,
>;

/// What [`TuiRecallPreviousInput`] answers.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TuiRecalledInput {
    /// `attachments`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<TuiPromptAttachment>>,
    /// `text`.
    pub text: String,
}

/// `TuiRecallPreviousInput`: the input `skip` places before the last one; `None` past the first.
pub type TuiRecallPreviousInput =
    Arc<dyn Fn(Option<usize>) -> Result<Option<TuiRecalledInput>, String> + Send + Sync>;

/// `TuiCancelBackgroundTask` (nothing reads its answer).
pub type TuiCancelBackgroundTask = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// Ends a subscription.
pub type TuiUnsubscribe = Box<dyn FnOnce() + Send>;

/// `TuiSubscribeSessionEvents`: a subscription to the session's events that outlives the turns.
///
/// The `onEvent` of a turn does not do for this: the progress of a dynamic workflow comes outside
/// any turn (no turn id), and a turn's sink dies with the turn; the same holds for the model
/// turns a background notice starts. The command line attaches it again when `/new`, `/resume` or
/// `/fork` replaces the app.
pub type TuiSubscribeSessionEvents =
    Arc<dyn Fn(TuiSessionEventSink) -> TuiUnsubscribe + Send + Sync>;

/// The status of a [`TuiWorkflowRunSummary`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TuiWorkflowRunSummaryStatus {
    /// `completed`.
    Completed,
    /// `errored`.
    Errored,
    /// `pending`.
    Pending,
    /// `running`.
    Running,
    /// `stopped`.
    Stopped,
}

/// Why a run of a [`TuiWorkflowRunSummary`] stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TuiWorkflowRunSummaryStopReason {
    /// `user`.
    User,
    /// `model`.
    Model,
    /// `provider`.
    Provider,
    /// `interrupted`.
    Interrupted,
    /// `superseded`.
    Superseded,
}

/// `TuiWorkflowRunSummary`: a workflow run of the session, to seed the mirror after a cold start
/// or a resume. An older server sends neither `label` nor `updatedAt`: the reader falls back to
/// the run id and shows no time. The server alone decides `resumable`; the interface never
/// derives it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuiWorkflowRunSummary {
    /// The run.
    pub run_id: String,
    /// The call that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The status.
    pub status: TuiWorkflowRunSummaryStatus,
    /// Why it stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<TuiWorkflowRunSummaryStopReason>,
    /// The name shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// When it changed last.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "zc_shared::zcode_task_types_core::js_number_opt"
    )]
    pub updated_at: Option<f64>,
    /// It can be resumed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumable: Option<bool>,
}

/// `TuiListWorkflowRuns`.
pub type TuiListWorkflowRuns =
    Arc<dyn Fn() -> Result<Vec<TuiWorkflowRunSummary>, String> + Send + Sync>;

/// `TuiReplayWorkflowRuns`: the runs of this session the mirror does not hold yet (the argument
/// names those it does, `excludeRunIds`), replayed from the journal as progress envelopes for the
/// mirror's shared reducer: after a restart or `/resume` a card shows its real steps, usage and
/// agents and not an empty 0/0.
pub type TuiReplayWorkflowRuns =
    Arc<dyn Fn(&HashSet<String>) -> Result<Vec<WorkflowRunProgressEnvelope>, String> + Send + Sync>;

/// `TuiGetMainSessionId`: the main session now. A getter, since `/new`, `/resume` and `/fork`
/// change the session: a copy would soon be stale and make the whole transcript look foreign.
pub type TuiGetMainSessionId = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// `TuiListMcpServers`.
pub type TuiListMcpServers =
    Arc<dyn Fn() -> Result<JsRecord<McpServerStatus>, String> + Send + Sync>;

/// A terminal stream of [`TuiOptions`].
pub type TuiStream = Arc<File>;

/// `TuiOptions`: what the command line starts the interface with.
#[derive(Clone)]
pub struct TuiOptions {
    /// `loadStartupOptions`: called after the startup screen has painted; the runtime stays the
    /// command line's.
    pub load_startup_options: Option<TuiLoadStartupOptions>,
    /// `initialMode`.
    pub initial_mode: Option<CollaborationMode>,
    /// `initialModel`.
    pub initial_model: Option<String>,
    /// `initialResult`.
    pub initial_result: Option<TuiSubmitPromptResult>,
    /// `initialThoughtLevel`.
    pub initial_thought_level: Option<String>,
    /// `loginRequired`.
    pub login_required: Option<bool>,
    /// `locale`.
    pub locale: Option<SupportedLocale>,
    /// `theme`.
    pub theme: Option<UiThemePreference>,
    /// `initialThemeMode`.
    pub initial_theme_mode: Option<UiThemeMode>,
    /// `developerMode`.
    pub developer_mode: Option<bool>,
    /// `version`.
    pub version: Option<String>,
    /// `workspaceDirectory`.
    pub workspace_directory: Option<String>,
    /// `workspaceGitBranch`.
    pub workspace_git_branch: Option<String>,
    /// `noColor`.
    pub no_color: bool,
    /// `stderr`.
    pub stderr: TuiStream,
    /// `stdin`.
    pub stdin: TuiStream,
    /// `stdout`.
    pub stdout: TuiStream,
    /// `cancelBackgroundTask`.
    pub cancel_background_task: Option<TuiCancelBackgroundTask>,
    /// `readSubagents`.
    pub read_subagents: Option<TuiReadSubagents>,
    /// `readSubagentTranscript`.
    pub read_subagent_transcript: Option<TuiReadSubagentTranscript>,
    /// `listWorkspacePathSuggestions`.
    pub list_workspace_path_suggestions: Option<TuiListWorkspacePathSuggestions>,
    /// `listMcpServers`.
    pub list_mcp_servers: Option<TuiListMcpServers>,
    /// `listWorkflowRuns`.
    pub list_workflow_runs: Option<TuiListWorkflowRuns>,
    /// `replayWorkflowRuns`.
    pub replay_workflow_runs: Option<TuiReplayWorkflowRuns>,
    /// `getMainSessionId`.
    pub get_main_session_id: Option<TuiGetMainSessionId>,
    /// `readClipboardImage`.
    pub read_clipboard_image: Option<TuiReadClipboardImage>,
    /// `recallPreviousInput`.
    pub recall_previous_input: Option<TuiRecallPreviousInput>,
    /// `sendInput`.
    pub send_input: Option<TuiSendInput>,
    /// `setMode`.
    pub set_mode: Option<TuiSetMode>,
    /// `effortOptions`.
    pub effort_options: Option<Vec<TuiEffortOption>>,
    /// `modelOptions`.
    pub model_options: Option<Vec<TuiModelOption>>,
    /// `listModelOptions`.
    pub list_model_options: Option<TuiListModelOptions>,
    /// `slashCommands`.
    pub slash_commands: Option<Vec<TuiSlashCommandSuggestion>>,
    /// `submitPrompt`.
    pub submit_prompt: TuiSubmitPrompt,
    /// `subscribeSessionEvents`.
    pub subscribe_session_events: Option<TuiSubscribeSessionEvents>,
    /// `subscribeThemeMode`.
    pub subscribe_theme_mode: Option<TuiSubscribeThemeMode>,
    /// `setTerminalBackgroundColor`.
    pub set_terminal_background_color: Option<TuiSetTerminalBackgroundColor>,
    /// `writeClipboardText`.
    pub write_clipboard_text: Option<TuiWriteClipboardText>,
}

/// The type of `TuiOptions.loadStartupOptions`.
pub type TuiLoadStartupOptions = Arc<dyn Fn() -> Result<TuiStartupOptions, String> + Send + Sync>;

/// The type of `TuiOptions.listModelOptions`.
pub type TuiListModelOptions = Arc<dyn Fn() -> Result<Vec<TuiModelOption>, String> + Send + Sync>;

/// The type of `TuiOptions.setTerminalBackgroundColor`.
pub type TuiSetTerminalBackgroundColor = Arc<dyn Fn(&str) + Send + Sync>;

/// The listener of [`TuiSubscribeThemeMode`].
pub type TuiThemeModeListener = Arc<dyn Fn(UiThemeMode) + Send + Sync>;

/// The type of `TuiOptions.subscribeThemeMode`: tells the listener when the terminal turns dark
/// or light.
pub type TuiSubscribeThemeMode = Arc<dyn Fn(TuiThemeModeListener) -> TuiUnsubscribe + Send + Sync>;

/// `TuiStartupOptions`: the options of [`TuiOptions`] that may come after the first paint.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TuiStartupOptions {
    /// `initialMode`.
    pub initial_mode: Option<CollaborationMode>,
    /// `initialModel`.
    pub initial_model: Option<String>,
    /// `initialThoughtLevel`.
    pub initial_thought_level: Option<String>,
    /// `loginRequired`.
    pub login_required: Option<bool>,
    /// `locale`.
    pub locale: Option<SupportedLocale>,
    /// `theme`.
    pub theme: Option<UiThemePreference>,
    /// `modelOptions`.
    pub model_options: Option<Vec<TuiModelOption>>,
    /// `effortOptions`.
    pub effort_options: Option<Vec<TuiEffortOption>>,
    /// `slashCommands`.
    pub slash_commands: Option<Vec<TuiSlashCommandSuggestion>>,
    /// `workspaceGitBranch`.
    pub workspace_git_branch: Option<String>,
}

/// `TuiContextUsage`: `contextUsed` and `contextWindow` of the session projection.
pub type TuiContextUsage = crate::app_model::ContextUsage;

/// The input of [`TuiReadSubagents`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TuiReadSubagentsInput {
    /// `endedCursor`.
    pub ended_cursor: Option<String>,
    /// `endedLimit`.
    pub ended_limit: Option<i64>,
}

/// `TuiReadSubagents`: the subagents of the main session. An error is the original's
/// `String(cause)`.
pub type TuiReadSubagents = Arc<
    dyn Fn(&TuiReadSubagentsInput) -> Result<ZCodeSessionSubagentsResult, String> + Send + Sync,
>;

/// `TuiSubagentTranscriptSnapshot`: what is stored of a subagent's transcript.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuiSubagentTranscriptSnapshot {
    /// The child session.
    pub session_id: String,
    /// The last event in it.
    pub sequence_number: i64,
    /// The saved messages.
    pub messages: Vec<TuiRestoredMessage>,
    /// The retained events.
    pub events: Vec<SessionEvent>,
    /// The messages whose whole stream is among the events.
    pub replay_message_ids: Vec<String>,
}

/// `TuiReadSubagentTranscript`: the snapshot of a child session.
pub type TuiReadSubagentTranscript =
    Arc<dyn Fn(&str) -> Result<TuiSubagentTranscriptSnapshot, String> + Send + Sync>;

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
    /// `thoughtLevel`: absent keeps the shown level, a key without a value (`Null`, the original's
    /// `undefined`) clears it.
    pub thought_level: Maybe<String>,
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
    /// `input`: choosing the row asks for a text, which is appended to the command.
    pub input: Option<TuiSelectionInput>,
    /// More texts the filter matches (`keywords`; empty when the original has none).
    pub keywords: Vec<String>,
    /// The detail in parentheses after `secondary`.
    pub meta: Option<String>,
    /// `pending`: the panel stays open with this text while the row's command runs.
    pub pending: Option<TuiSelectionPending>,
    /// The row's name.
    pub primary: String,
    /// The detail.
    pub secondary: Option<String>,
}

/// `TuiSelectionInput`: the text field a row opens.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuiSelectionInput {
    /// The status after Escape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_status: Option<String>,
    /// The status after Ctrl+U.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_status: Option<String>,
    /// The status after Enter on an empty field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_status: Option<String>,
    /// The help row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    /// The value is shown as asterisks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<bool>,
    /// What an empty field shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// The first row.
    pub primary: String,
    /// The second row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary: Option<String>,
    /// The status when it opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The status after Enter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submit_status: Option<String>,
}

/// `TuiSelectionPending`: what the panel shows while a row's command runs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuiSelectionPending {
    /// The status after Escape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_status: Option<String>,
    /// The help row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    /// The first row.
    pub primary: String,
    /// The second row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary: Option<String>,
    /// The status when it starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Options that hold nothing: no callback, `/dev/null` as the streams, and a prompt handler
    /// no test may reach.
    pub(crate) fn tui_options() -> TuiOptions {
        let stream = Arc::new(File::open("/dev/null").unwrap());
        TuiOptions {
            load_startup_options: None,
            initial_mode: None,
            initial_model: None,
            initial_result: None,
            initial_thought_level: None,
            login_required: None,
            locale: None,
            theme: None,
            initial_theme_mode: None,
            developer_mode: None,
            version: None,
            workspace_directory: None,
            workspace_git_branch: None,
            no_color: false,
            stderr: Arc::clone(&stream),
            stdin: Arc::clone(&stream),
            stdout: stream,
            cancel_background_task: None,
            read_subagents: None,
            read_subagent_transcript: None,
            list_workspace_path_suggestions: None,
            list_mcp_servers: None,
            list_workflow_runs: None,
            replay_workflow_runs: None,
            get_main_session_id: None,
            read_clipboard_image: None,
            recall_previous_input: None,
            send_input: None,
            set_mode: None,
            effort_options: None,
            model_options: None,
            list_model_options: None,
            slash_commands: None,
            submit_prompt: Arc::new(|_, _| panic!("no prompt is expected")),
            subscribe_session_events: None,
            subscribe_theme_mode: None,
            set_terminal_background_color: None,
            write_clipboard_text: None,
        }
    }
}
