//! Port of `apps/zcode-cli/packages/tui/src/app-model.ts` (246 lines): the TUI's message model (a
//! message and its ordered transcript parts: text, thought, tool call), the draft, the open
//! selection, the approval prompt and what the sidebar shows.
//!
//! Differences: `ApprovalPrompt` answers through one `Resolver` in place of `cleanup`, `reject`
//! and `resolve`, and holds the state of this program's plan review. `palette` (the original
//! re-exports the theme's) is [`crate::theme`]'s.

use std::fmt;

use serde::{Deserialize, Serialize};
use zc_contracts::interfaces::mcp_port::McpServerStatus;
use zc_contracts::interfaces::permission_port::{PermissionBrokerRequest, PermissionBrokerResult};
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::model::index::ModelUsageSummary;
use zc_contracts::tools::ask_user_question::{AskUserQuestionAnnotation, AskUserQuestionInput};
use zc_contracts::tools::todo::TodoItem;
use zc_rt::latch::Resolver;

use crate::types::{TuiSelectionInput, TuiSelectionPending};

/// The role of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MessageRole {
    /// The agent.
    #[serde(rename = "agent")]
    Agent,
    /// The program itself.
    #[serde(rename = "system")]
    System,
    /// A timeline entry (context compaction).
    #[serde(rename = "timeline")]
    Timeline,
    /// The user.
    #[serde(rename = "user")]
    User,
}

/// One message of the transcript.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    /// The plain content.
    pub content: String,
    /// The id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The ordered parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<TranscriptPart>>,
    /// The role.
    pub role: MessageRole,
    /// The parts were projected from the stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_projected: Option<bool>,
    /// The message is still streaming.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streaming: Option<bool>,
    /// The timeline entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<TimelineMessage>,
}

/// A part of a message, in the order it happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TranscriptPart {
    /// Text.
    #[serde(rename = "text")]
    Text(TextTranscriptPart),
    /// Reasoning.
    #[serde(rename = "thought")]
    Thought(ThoughtTranscriptPart),
    /// A tool call.
    #[serde(rename = "tool")]
    Tool(Box<ToolTranscriptPart>),
}

/// The status of a timeline entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TimelineStatus {
    /// Started.
    #[serde(rename = "started")]
    Started,
    /// Retrying.
    #[serde(rename = "retrying")]
    Retrying,
    /// Skipped.
    #[serde(rename = "skipped")]
    Skipped,
    /// Completed.
    #[serde(rename = "completed")]
    Completed,
    /// Failed.
    #[serde(rename = "failed")]
    Failed,
    /// Interrupted.
    #[serde(rename = "interrupted")]
    Interrupted,
}

/// A context compaction entry of the timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineMessage {
    /// The attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u32>,
    /// The command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The attempt limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_attempts: Option<u32>,
    /// The message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// The operation.
    pub operation_id: String,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The status.
    pub status: TimelineStatus,
    /// What triggered it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    /// Always `context_compaction`.
    #[serde(rename = "type")]
    pub type_: String,
}

/// `"markdown" | "plain"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TuiTextFormat {
    /// Markdown.
    #[serde(rename = "markdown")]
    Markdown,
    /// Plain text.
    #[serde(rename = "plain")]
    Plain,
}

/// Answer text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextTranscriptPart {
    /// How the text is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<TuiTextFormat>,
    /// Projected from the stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_projected: Option<bool>,
    /// The text.
    pub text: String,
}

/// `"thinking" | "thought"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ThoughtStatus {
    /// Reasoning is streaming.
    #[serde(rename = "thinking")]
    Thinking,
    /// Reasoning is complete.
    #[serde(rename = "thought")]
    Thought,
}

/// A reasoning block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThoughtTranscriptPart {
    /// Characters of the reasoning.
    pub content_char_count: usize,
    /// Streaming or complete.
    pub status: ThoughtStatus,
    /// Projected from the stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_projected: Option<bool>,
    /// The reasoning text.
    pub text: String,
}

/// `"pending" | "running" | "completed" | "failed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolPartStatus {
    /// Scheduled, not started.
    #[serde(rename = "pending")]
    Pending,
    /// Running.
    #[serde(rename = "running")]
    Running,
    /// Finished.
    #[serde(rename = "completed")]
    Completed,
    /// Failed.
    #[serde(rename = "failed")]
    Failed,
}

impl ToolPartStatus {
    /// The status word (`Tool <name> <status>` titles).
    pub fn as_str(self) -> &'static str {
        match self {
            ToolPartStatus::Pending => "pending",
            ToolPartStatus::Running => "running",
            ToolPartStatus::Completed => "completed",
            ToolPartStatus::Failed => "failed",
        }
    }
}

/// A tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolTranscriptPart {
    /// The input summary rows.
    pub detail_lines: Vec<String>,
    /// The error of a failed call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Output text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// A structured result display (a file diff).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_display: Option<ToolResultDisplay>,
    /// The status.
    pub status: ToolPartStatus,
    /// The title (`Read src/a.rs`); without one the row reads `Tool <name> <status>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The call id.
    pub tool_call_id: String,
    /// The tool.
    pub tool_name: String,
}

/// A structured tool result (a file diff).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultDisplay {
    /// The unified diff text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    /// The file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    /// The file type for highlighting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filetype: Option<String>,
    /// The display rows.
    pub lines: Vec<ToolResultDisplayLine>,
    /// The hunks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_patch: Option<Vec<ToolResultDisplayHunk>>,
    /// A title row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The display was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// The tone of a display row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolResultDisplayTone {
    /// An added line.
    #[serde(rename = "addition")]
    Addition,
    /// A context line.
    #[serde(rename = "context")]
    Context,
    /// A removed line.
    #[serde(rename = "deletion")]
    Deletion,
    /// A header or hunk line.
    #[serde(rename = "meta")]
    Meta,
}

/// One display row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResultDisplayLine {
    /// The text.
    pub text: String,
    /// The tone.
    pub tone: ToolResultDisplayTone,
}

/// One hunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResultDisplayHunk {
    /// The lines with their `+`, `-` or space prefix.
    pub lines: Vec<String>,
    /// New line count.
    pub new_lines: i64,
    /// New start line.
    pub new_start: i64,
    /// Old line count.
    pub old_lines: i64,
    /// Old start line.
    pub old_start: i64,
}

/// `ActiveSelectionPending` (`TuiSelectionPending & { command, itemId }`): the row whose command
/// runs while the panel waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSelectionPending {
    /// The row's texts.
    pub pending: TuiSelectionPending,
    /// The row's command.
    pub command: String,
    /// The row's id.
    pub item_id: String,
}

/// `ActiveSelectionInput` (`TuiSelectionInput & { command, itemId, value }`): the open text field
/// of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSelectionInput {
    /// The row's texts.
    pub input: TuiSelectionInput,
    /// The row's command.
    pub command: String,
    /// The row's id.
    pub item_id: String,
    /// What was typed.
    pub value: String,
}

/// `SelectionState` (`TuiSelection & { filter, input?, pending?, selectedIndex }`): an open
/// selection with the text typed to filter it and its selected row (an index into the filtered
/// rows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionState {
    /// The selection as the command handed it over.
    pub selection: crate::types::TuiSelection,
    /// The filter text.
    pub filter: String,
    /// The open text field.
    pub input: Option<ActiveSelectionInput>,
    /// The row whose command runs.
    pub pending: Option<ActiveSelectionPending>,
    /// The selected row among the filtered ones.
    pub selected_index: usize,
}

/// `SubmitValueOptions`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubmitValueOptions {
    /// The status after the submission was aborted.
    pub abort_status: Option<String>,
    /// The selection stays open while the command runs.
    pub preserve_selection: Option<bool>,
}

/// A queued input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedInput {
    /// The id.
    pub id: String,
    /// The text.
    pub text: String,
}

/// `"allow_once" | "allow_project" | "deny"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ApprovalDecision {
    /// Allow this call.
    #[serde(rename = "allow_once")]
    AllowOnce,
    /// Always allow in this project.
    #[serde(rename = "allow_project")]
    AllowProject,
    /// Deny.
    #[serde(rename = "deny")]
    Deny,
}

impl ApprovalDecision {
    /// The wire string (`allow_once`, `allow_project`, `deny`).
    pub fn as_str(self) -> &'static str {
        match self {
            ApprovalDecision::AllowOnce => "allow_once",
            ApprovalDecision::AllowProject => "allow_project",
            ApprovalDecision::Deny => "deny",
        }
    }
}

/// The decisions of the approval panel, in order.
pub const APPROVAL_DECISIONS: [ApprovalDecision; 3] = [
    ApprovalDecision::AllowOnce,
    ApprovalDecision::AllowProject,
    ApprovalDecision::Deny,
];

/// The answers being collected for an AskUserQuestion request (`QuestionPromptState`). The
/// records keep JavaScript key order: the answers go to the model in that order.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionPromptState {
    /// Annotations by question text (the previews of the chosen options).
    pub annotations: JsRecord<AskUserQuestionAnnotation>,
    /// Answers by question text.
    pub answers: JsRecord<String>,
    /// The question shown.
    pub current_question_index: usize,
    /// The custom ("Other") answer is being typed.
    pub editing_other: bool,
    /// The request's questions.
    pub input: AskUserQuestionInput,
    /// The toggled labels of multiple-choice questions, by question text.
    pub multi_selections: JsRecord<Vec<String>>,
    /// The custom answer being typed.
    pub other_buffer: String,
    /// Accepted custom answers by question text.
    pub other_text: JsRecord<String>,
    /// The review page is shown.
    pub reviewing: bool,
    /// The highlighted row (the options, then "Other").
    pub selected_option_index: usize,
}

/// The choice highlighted in a plan review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlanReviewChoice {
    /// The question's one option, "Approve".
    #[default]
    Approve,
    /// The typed feedback.
    Feedback,
}

/// The review of an ExitPlanMode plan. NOT IN THE ORIGINAL TUI (its approval panel shows the
/// input as one cut line of JSON): the screen asks the question the original's protocol broker
/// sends to its desktop client (`requestExitPlanModeApproval` in
/// bootstrap/src/zcode-protocol/interaction-broker.ts: "Review this implementation plan.", one
/// option "Approve", typed text as feedback, anything else a decline) and draws the plan as
/// wrapped text that scrolls. The keys and the panel are the screen's
/// (`polybius::chat_approval`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlanReviewState {
    /// The plan (`input.plan`).
    pub plan: String,
    /// The first plan row shown.
    pub scroll: usize,
    /// Plan rows the panel shows (the page of Page Up and Page Down; 0 before the first fit).
    pub view_rows: usize,
    /// Rows of the wrapped plan at the panel's width (0 before the first fit).
    pub total_rows: usize,
    /// The feedback typed so far.
    pub feedback: String,
    /// The highlighted choice.
    pub selected: PlanReviewChoice,
}

/// One permission request waiting for the user (`ApprovalPrompt`).
///
/// The TypeScript prompt also carries `cleanup` (it detaches the abort listener) and `reject`
/// (the abort path): in the port the requesting thread waits on the other half of `resolve`
/// with its own cancel token, so both are its business.
#[derive(Clone)]
pub struct ApprovalPrompt {
    /// The questions of an AskUserQuestion request: the panel asks them instead of approving.
    pub question_state: Option<QuestionPromptState>,
    /// The plan review of an ExitPlanMode request (the screen's; see [`PlanReviewState`]).
    pub plan_review: Option<PlanReviewState>,
    /// The request.
    pub request: PermissionBrokerRequest,
    /// Settles the request; the first answer wins.
    pub resolve: Resolver<PermissionBrokerResult>,
    /// The highlighted decision.
    pub selected_decision: ApprovalDecision,
}

impl fmt::Debug for ApprovalPrompt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApprovalPrompt")
            .field("question_state", &self.question_state)
            .field("plan_review", &self.plan_review)
            .field("request", &self.request)
            .field("selected_decision", &self.selected_decision)
            .finish()
    }
}

/// Two prompts are equal when they show the same request with the same selection and question
/// state (the resolver has no identity of its own to compare).
impl PartialEq for ApprovalPrompt {
    fn eq(&self, other: &ApprovalPrompt) -> bool {
        self.request == other.request
            && self.selected_decision == other.selected_decision
            && self.question_state == other.question_state
            && self.plan_review == other.plan_review
    }
}

/// The user's answer to a request, not yet given to the thread that waits for it.
///
/// `approval.resolve(result)` of the original settles a promise: who awaits it goes on in a later
/// microtask, after the handler that made the call. Here the waiting thread goes on at once, so
/// the handler of a key gives the answer back and its caller delivers it when the handler is done.
#[must_use = "the request waits until the answer is delivered"]
#[derive(Debug)]
pub struct ApprovalAnswer {
    resolve: Resolver<PermissionBrokerResult>,
    result: PermissionBrokerResult,
}

impl ApprovalAnswer {
    /// `result` as the answer to `approval`.
    pub fn new(approval: ApprovalPrompt, result: PermissionBrokerResult) -> ApprovalAnswer {
        ApprovalAnswer {
            resolve: approval.resolve,
            result,
        }
    }

    /// Wakes the thread that waits for the answer. Call it without a lock of the screen's state.
    pub fn deliver(self) {
        self.resolve.resolve(self.result);
    }
}

/// The context meter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    /// Tokens used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_used: Option<u64>,
    /// The window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

pub use crate::app_modified_files::ModifiedFileStat;

/// `"pending" | "complete" | "error"` of a network request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NetworkRequestStatus {
    /// In flight.
    #[serde(rename = "pending")]
    Pending,
    /// Finished.
    #[serde(rename = "complete")]
    Complete,
    /// Failed.
    #[serde(rename = "error")]
    Error,
}

/// One row of the sidebar's request list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkRequest {
    /// The attempt.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "zc_shared::zcode_task_types_core::js_number_opt"
    )]
    pub attempt: Option<f64>,
    /// When it finished (ISO).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    /// How long it took.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "zc_shared::zcode_task_types_core::js_number_opt"
    )]
    pub duration_ms: Option<f64>,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The row id.
    pub id: String,
    /// The HTTP method.
    pub method: String,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// The request id.
    pub request_id: String,
    /// Who made it (`model`, a tool, `unknown`).
    pub source: String,
    /// When it started (ISO).
    pub started_at: String,
    /// The status.
    pub status: NetworkRequestStatus,
    /// The HTTP status code.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "zc_shared::zcode_task_types_core::js_number_opt"
    )]
    pub status_code: Option<f64>,
    /// When the row last changed (ISO).
    pub updated_at: String,
    /// The target.
    pub url: String,
}

/// The prompt cache figures of the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    /// Messages served from the cache.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "zc_shared::zcode_task_types_core::js_number_opt"
    )]
    pub cached_messages: Option<f64>,
    /// Tokens read from the cache.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "zc_shared::zcode_task_types_core::js_number_opt"
    )]
    pub cache_read_tokens: Option<f64>,
    /// Whether the last request hit the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_cache_hit: Option<bool>,
    /// Messages of the last request.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "zc_shared::zcode_task_types_core::js_number_opt"
    )]
    pub total_messages: Option<f64>,
}

/// `DraftImageAttachment`: an image pasted into the input box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftImageAttachment {
    /// The `data:` URL.
    pub data_url: String,
    /// The id.
    pub id: u64,
    /// The media type.
    pub media_type: crate::types::TuiImageMediaType,
    /// The text standing for it in the draft (`[image #n]`).
    pub placeholder: String,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

/// `DraftFileAttachment`: a file named in the input box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftFileAttachment {
    /// The id.
    pub id: u64,
    /// The path.
    pub path: String,
    /// The text standing for it in the draft (`@path`).
    pub placeholder: String,
}

/// `DraftAttachment`, tagged by `type`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum DraftAttachment {
    /// `type: "file"`.
    #[serde(rename = "file")]
    File(DraftFileAttachment),
    /// `type: "image"`.
    #[serde(rename = "image")]
    Image(DraftImageAttachment),
}

impl DraftAttachment {
    /// The placeholder of either kind.
    pub fn placeholder(&self) -> &str {
        match self {
            Self::File(file) => &file.placeholder,
            Self::Image(image) => &image.placeholder,
        }
    }
}

/// `SlashCommand` (= `TuiSlashCommandSuggestion`).
pub type SlashCommand = crate::types::TuiSlashCommandSuggestion;

/// `SlashSelectionState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SlashSelectionState {
    /// The selected row.
    pub selected_index: i64,
}

/// `EffortCommandSelectionState`.
pub type EffortCommandSelectionState = SlashSelectionState;
/// `ModelCommandSelectionState`.
pub type ModelCommandSelectionState = SlashSelectionState;
/// `ModeCommandSelectionState`.
pub type ModeCommandSelectionState = SlashSelectionState;

/// `McpSidebarState`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct McpSidebarState {
    /// Why the list could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The list is being read.
    pub loading: bool,
    /// The servers by name.
    pub servers: JsRecord<McpServerStatus>,
}

/// `SidebarState`: what the sidebar shows.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarState {
    /// `activeTurnId`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_turn_id: Option<String>,
    /// `busy`.
    pub busy: bool,
    /// `cacheStats`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_stats: Option<CacheStats>,
    /// `contextUsage`.
    pub context_usage: ContextUsage,
    /// `draft`.
    pub draft: String,
    /// `lastError`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// `lastEvent`.
    pub last_event: String,
    /// `messageCount`.
    pub message_count: usize,
    /// `mode`.
    pub mode: String,
    /// `mcpStatus`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_status: Option<McpSidebarState>,
    /// `model`.
    pub model: String,
    /// `modifiedFiles`.
    pub modified_files: Vec<ModifiedFileStat>,
    /// `networkRequests`.
    pub network_requests: Vec<NetworkRequest>,
    /// `status`.
    pub status: String,
    /// `statusDetails`.
    pub status_details: Vec<String>,
    /// `thoughtLevel`.
    pub thought_level: String,
    /// `todos`.
    pub todos: Vec<TodoItem>,
    /// `traceId`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// `usage`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ModelUsageSummary>,
    /// `workspaceGitBranch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_git_branch: Option<String>,
    /// `workspaceDirectory`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_directory: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_serialize_with_their_type_first() {
        let part = TranscriptPart::Tool(Box::new(ToolTranscriptPart {
            detail_lines: vec!["offset: 5".to_string()],
            error: None,
            output: None,
            result_display: None,
            status: ToolPartStatus::Running,
            title: Some("Read a.rs".to_string()),
            tool_call_id: "c1".to_string(),
            tool_name: "Read".to_string(),
        }));
        assert_eq!(
            serde_json::to_string(&part).unwrap(),
            r#"{"type":"tool","detailLines":["offset: 5"],"status":"running","title":"Read a.rs","toolCallId":"c1","toolName":"Read"}"#
        );
        assert_eq!(APPROVAL_DECISIONS[1], ApprovalDecision::AllowProject);
    }
}
