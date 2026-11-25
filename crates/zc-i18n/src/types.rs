//! Port of `apps/zcode-cli/packages/i18n/src/types.ts`: the shape of one locale catalog.
//!
//! Differences from the TypeScript:
//! - A catalog is plain data, so the anonymous object types of the TypeScript interfaces are
//!   named structs here. A nested field `a.b` of `TuiCopy` is the struct `Tui<A><B>Copy`
//!   (`tui.sidebar.mcp.status` is `TuiSidebarMcpStatusCopy`); the object parameter of a
//!   catalog function is the struct `<Group><Function>Input`.
//! - A text field is `&'static str`, a catalog function is a plain `fn` pointer (the catalog
//!   functions capture nothing), so a catalog is a `static` of this crate.
//! - A `number` parameter is an `i64`: every call site passes a count, an attempt number, a
//!   status code or a token total, all of them integers, and an integer prints the same in
//!   Rust and JavaScript.
//! - `Record<"running" | "waiting" | ..., string>` is a struct with one field per key, in the
//!   order of the union.
//! - A function the TypeScript calls with an optional object member (`help?: string`) takes an
//!   `Option<&str>`.

pub use zc_contracts::config::{SupportedLocale, UiLocale};

/// One complete locale catalog.
#[derive(Debug, Clone, Copy)]
pub struct ZCodeCopy {
    /// The command line texts.
    pub cli: CliCopy,
    /// The locale this catalog is written in.
    pub locale: SupportedLocale,
    /// The terminal UI texts.
    pub tui: TuiCopy,
}

/// The command line texts.
#[derive(Debug, Clone, Copy)]
pub struct CliCopy {
    /// The error messages.
    pub errors: CliErrorsCopy,
    /// The `--help` text for the given version.
    pub help: fn(version: &str) -> String,
}

/// The error messages of the command line.
#[derive(Debug, Clone, Copy)]
pub struct CliErrorsCopy {
    /// The message for an unsupported `--locale` value.
    pub locale_unsupported: fn(value: &str) -> String,
}

/// The terminal UI texts.
#[derive(Debug, Clone, Copy)]
pub struct TuiCopy {
    /// The clipboard messages.
    pub copy: TuiCopyCopy,
    /// The labels of the effort switch.
    pub effort: TuiEffortCopy,
    /// The input box.
    pub input: TuiInputCopy,
    /// The notice shown when no model is available.
    pub login_required: TuiLoginRequiredCopy,
    /// The login setup dialog.
    pub login_setup: TuiLoginSetupCopy,
    /// The model request status lines.
    pub model: TuiModelCopy,
    /// The sidebar.
    pub sidebar: TuiSidebarCopy,
    /// The status line.
    pub status: TuiStatusCopy,
    /// The terminal start-up messages.
    pub terminal: TuiTerminalCopy,
    /// The transcript.
    pub transcript: TuiTranscriptCopy,
    /// The selection lists.
    pub selection: TuiSelectionCopy,
    /// The file mention popup.
    pub file_mention: TuiFileMentionCopy,
    /// The slash command popup.
    pub slash: TuiSlashCopy,
}

/// `tui.copy`.
#[derive(Debug, Clone, Copy)]
pub struct TuiCopyCopy {
    pub copied: &'static str,
    pub failed: &'static str,
    pub unavailable: &'static str,
}

/// `tui.effort`.
#[derive(Debug, Clone, Copy)]
pub struct TuiEffortCopy {
    pub disabled: &'static str,
    pub enabled: &'static str,
}

/// `tui.input`.
#[derive(Debug, Clone, Copy)]
pub struct TuiInputCopy {
    pub active_status_hint: &'static str,
    pub busy_placeholder: &'static str,
    pub placeholder: &'static str,
    pub queued_more: fn(count: i64) -> String,
    pub queued_submit_hint: &'static str,
    pub queued_title: fn(count: i64) -> String,
    pub title: &'static str,
    pub no_history_source: &'static str,
    pub no_previous_input: &'static str,
    pub restored_previous_input: &'static str,
    pub restored_previous_input_with_attachments: fn(count: i64) -> String,
    pub restore_previous_input_failed: &'static str,
    pub type_prompt: &'static str,
}

/// `tui.loginRequired`.
#[derive(Debug, Clone, Copy)]
pub struct TuiLoginRequiredCopy {
    pub help: &'static str,
    pub message: &'static str,
    pub status: &'static str,
    pub title: &'static str,
}

/// `tui.loginSetup`.
#[derive(Debug, Clone, Copy)]
pub struct TuiLoginSetupCopy {
    pub empty_message: &'static str,
    pub help: &'static str,
    pub options: TuiLoginSetupOptionsCopy,
    pub pending: TuiLoginSetupPendingCopy,
    pub input: TuiLoginSetupInputCopy,
    pub prompt: &'static str,
    pub response: &'static str,
    pub title: &'static str,
}

/// `tui.loginSetup.options`.
#[derive(Debug, Clone, Copy)]
pub struct TuiLoginSetupOptionsCopy {
    pub bigmodel_api_key: TuiLoginSetupOptionsBigmodelApiKeyCopy,
    pub bigmodel_oauth: TuiLoginSetupOptionsBigmodelOauthCopy,
    pub zai_api_key: TuiLoginSetupOptionsZaiApiKeyCopy,
    pub zai_oauth: TuiLoginSetupOptionsZaiOauthCopy,
}

/// `tui.loginSetup.options.bigmodelApiKey`.
#[derive(Debug, Clone, Copy)]
pub struct TuiLoginSetupOptionsBigmodelApiKeyCopy {
    pub input_primary: &'static str,
    pub input_secondary: &'static str,
    pub primary: &'static str,
    pub secondary: &'static str,
}

/// `tui.loginSetup.options.bigmodelOauth`.
#[derive(Debug, Clone, Copy)]
pub struct TuiLoginSetupOptionsBigmodelOauthCopy {
    pub pending_primary: &'static str,
    pub pending_secondary: &'static str,
    pub primary: &'static str,
    pub secondary: &'static str,
}

/// `tui.loginSetup.options.zaiApiKey`.
#[derive(Debug, Clone, Copy)]
pub struct TuiLoginSetupOptionsZaiApiKeyCopy {
    pub input_primary: &'static str,
    pub input_secondary: &'static str,
    pub primary: &'static str,
    pub secondary: &'static str,
}

/// `tui.loginSetup.options.zaiOauth`.
#[derive(Debug, Clone, Copy)]
pub struct TuiLoginSetupOptionsZaiOauthCopy {
    pub pending_primary: &'static str,
    pub pending_secondary: &'static str,
    pub primary: &'static str,
    pub secondary: &'static str,
}

/// `tui.loginSetup.pending`.
#[derive(Debug, Clone, Copy)]
pub struct TuiLoginSetupPendingCopy {
    pub cancel_status: &'static str,
    pub help: &'static str,
    pub status: &'static str,
}

/// `tui.loginSetup.input`.
#[derive(Debug, Clone, Copy)]
pub struct TuiLoginSetupInputCopy {
    pub cancel_status: &'static str,
    pub clear_status: &'static str,
    pub empty_status: &'static str,
    pub help: &'static str,
    pub placeholder: &'static str,
    pub status: &'static str,
    pub submit_status: &'static str,
}

/// `tui.model`.
#[derive(Debug, Clone, Copy)]
pub struct TuiModelCopy {
    pub request_failed: fn(message: &str) -> String,
    pub response_received: &'static str,
    pub response_received_with_tokens: fn(tokens: &str) -> String,
    pub retry_scheduled: fn(input: &TuiModelRetryScheduledInput<'_>) -> String,
    pub stream_stalled: &'static str,
}

/// The object parameter of `tui.model.retryScheduled`.
#[derive(Debug, Clone, Copy)]
pub struct TuiModelRetryScheduledInput<'a> {
    pub attempt: i64,
    pub delay: &'a str,
    pub max_attempts: i64,
    pub reason: &'a str,
}

/// `tui.sidebar`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarCopy {
    pub subagents: TuiSidebarSubagentsCopy,
    pub api: TuiSidebarApiCopy,
    pub cache: TuiSidebarCacheCopy,
    pub context: TuiSidebarContextCopy,
    pub modified_files: TuiSidebarModifiedFilesCopy,
    pub mcp: TuiSidebarMcpCopy,
    pub request: TuiSidebarRequestCopy,
    pub status: TuiSidebarStatusCopy,
    pub run: TuiSidebarRunCopy,
    pub sections: TuiSidebarSectionsCopy,
    pub shell_subtitle: &'static str,
    pub title: &'static str,
    pub todos: TuiSidebarTodosCopy,
}

/// `tui.sidebar.subagents`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarSubagentsCopy {
    pub title: &'static str,
    pub empty: &'static str,
    pub empty_output: &'static str,
    pub back: &'static str,
    pub readonly: &'static str,
    pub loading: &'static str,
    pub unavailable: &'static str,
    pub retry: &'static str,
    pub more: &'static str,
    pub pending_main: &'static str,
    pub ended: fn(count: i64) -> String,
    pub status: TuiSidebarSubagentsStatusCopy,
}

/// `tui.sidebar.subagents.status`: one text per subagent status.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarSubagentsStatusCopy {
    pub running: &'static str,
    pub waiting: &'static str,
    pub blocked: &'static str,
    pub success: &'static str,
    pub failed: &'static str,
    pub cancelled: &'static str,
    pub lost: &'static str,
}

/// `tui.sidebar.api`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarApiCopy {
    pub empty: &'static str,
    pub model: &'static str,
    pub more: fn(count: i64) -> String,
    pub requests: &'static str,
    pub server: &'static str,
}

/// `tui.sidebar.cache`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarCacheCopy {
    pub hit: &'static str,
    pub last_hit: &'static str,
    pub last_miss: &'static str,
    pub read_write: fn(input: &TuiSidebarCacheReadWriteInput<'_>) -> String,
    pub total: &'static str,
}

/// The object parameter of `tui.sidebar.cache.readWrite`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarCacheReadWriteInput<'a> {
    pub read: &'a str,
    pub write: &'a str,
}

/// `tui.sidebar.context`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarContextCopy {
    pub cache: &'static str,
    pub cache_read_write: &'static str,
    pub input_output: &'static str,
    pub reason: &'static str,
    pub tokens: &'static str,
    pub used: &'static str,
    pub window: &'static str,
}

/// `tui.sidebar.modifiedFiles`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarModifiedFilesCopy {
    pub empty: &'static str,
    pub more: fn(count: i64) -> String,
}

/// `tui.sidebar.mcp`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarMcpCopy {
    pub empty: &'static str,
    pub load_failed: &'static str,
    pub loading: &'static str,
    pub more: fn(count: i64) -> String,
    pub servers: &'static str,
    pub status: TuiSidebarMcpStatusCopy,
    pub summary: fn(input: &TuiSidebarMcpSummaryInput) -> String,
    pub tools: fn(count: i64) -> String,
}

/// `tui.sidebar.mcp.status`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarMcpStatusCopy {
    pub connected: &'static str,
    pub connecting: &'static str,
    pub disabled: &'static str,
    pub disconnected: &'static str,
    pub failed: &'static str,
    pub untrusted: &'static str,
}

/// The object parameter of `tui.sidebar.mcp.summary`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarMcpSummaryInput {
    pub connected: i64,
    pub total: i64,
}

/// `tui.sidebar.request`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarRequestCopy {
    pub complete: &'static str,
    pub error: &'static str,
    pub error_with_status: fn(status_code: i64) -> String,
    pub pending: &'static str,
}

/// `tui.sidebar.status`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarStatusCopy {
    pub last: &'static str,
}

/// `tui.sidebar.run`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarRunCopy {
    pub draft: &'static str,
    pub draft_chars: fn(count: i64) -> String,
    pub draft_empty: &'static str,
    pub messages: &'static str,
    pub mode: &'static str,
    pub model: &'static str,
    pub provider: &'static str,
    pub thought: &'static str,
    pub trace: &'static str,
    pub turn: &'static str,
    pub workspace: &'static str,
}

/// `tui.sidebar.sections`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarSectionsCopy {
    pub apis: &'static str,
    pub context: &'static str,
    pub mcp: &'static str,
    pub modified_files: &'static str,
    pub run: &'static str,
    pub status: &'static str,
    pub todos: &'static str,
}

/// `tui.sidebar.todos`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSidebarTodosCopy {
    pub empty: &'static str,
    pub more: fn(count: i64) -> String,
    pub progress: &'static str,
}

/// `tui.status`.
#[derive(Debug, Clone, Copy)]
pub struct TuiStatusCopy {
    pub compact_failed: &'static str,
    pub compacted: &'static str,
    pub compacting: &'static str,
    pub interrupted_stream_discarded: &'static str,
    pub model_calling: &'static str,
    pub permission_requested: fn(tool_name: &str) -> String,
    pub permission_resolved: fn(tool_name: &str) -> String,
    pub ready: &'static str,
    pub recovering_stream: &'static str,
    pub retrying_stream: &'static str,
    pub session_resumed: &'static str,
    pub target_changed: fn(action: &str) -> String,
    pub thinking: &'static str,
    pub tool_completed: fn(tool_name: &str) -> String,
    pub tool_failed: fn(tool_name: &str) -> String,
    pub tool_pending: fn(tool_name: &str) -> String,
    pub tool_running: fn(tool_name: &str) -> String,
    pub turn_failed: &'static str,
}

/// `tui.terminal`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTerminalCopy {
    pub requires_interactive: &'static str,
    pub starting: &'static str,
}

/// `tui.transcript`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptCopy {
    pub compact: TuiTranscriptCompactCopy,
    pub roles: TuiTranscriptRolesCopy,
    pub thought: TuiTranscriptThoughtCopy,
    pub title: &'static str,
    pub workflow: TuiTranscriptWorkflowCopy,
}

/// `tui.transcript.compact`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptCompactCopy {
    pub completed: &'static str,
    pub failed: &'static str,
    pub interrupted: &'static str,
    pub retry: fn(command: &str) -> String,
    pub retrying: fn(input: &TuiTranscriptCompactRetryingInput) -> String,
    pub skipped: &'static str,
    pub started: &'static str,
}

/// The object parameter of `tui.transcript.compact.retrying`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptCompactRetryingInput {
    pub attempt: i64,
    pub max_attempts: i64,
}

/// `tui.transcript.roles`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptRolesCopy {
    pub agent: &'static str,
    pub system: &'static str,
    pub user: &'static str,
}

/// `tui.transcript.thought`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptThoughtCopy {
    pub complete: &'static str,
    pub thinking: &'static str,
}

/// `tui.transcript.workflow`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptWorkflowCopy {
    pub actors: &'static str,
    pub actor_row: fn(input: &TuiTranscriptWorkflowActorRowInput<'_>) -> String,
    pub usage: fn(input: &TuiTranscriptWorkflowUsageInput) -> String,
    pub collapsed: fn(input: &TuiTranscriptWorkflowCollapsedInput<'_>) -> String,
    pub error: fn(message: &str) -> String,
    pub expand_hint: &'static str,
    pub collapse_hint: &'static str,
    pub log: &'static str,
    pub nodes: fn(input: &TuiTranscriptWorkflowNodesInput) -> String,
    pub result: fn(preview: &str) -> String,
    pub status: TuiTranscriptWorkflowStatusCopy,
    /// The reason words of `stopped`.
    pub stop_reason: TuiTranscriptWorkflowStopReasonCopy,
    pub truncated: &'static str,
    pub interrupted_notice: fn(input: &TuiTranscriptWorkflowInterruptedNoticeInput<'_>) -> String,
}

/// The object parameter of `tui.transcript.workflow.actorRow`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptWorkflowActorRowInput<'a> {
    pub name: &'a str,
    pub status: &'a str,
}

/// The object parameter of `tui.transcript.workflow.usage`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptWorkflowUsageInput {
    pub spent_tokens: i64,
}

/// The object parameter of `tui.transcript.workflow.collapsed`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptWorkflowCollapsedInput<'a> {
    pub label: &'a str,
    pub status: &'a str,
    pub nodes_settled: i64,
    pub nodes_total: i64,
}

/// The object parameter of `tui.transcript.workflow.nodes`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptWorkflowNodesInput {
    pub nodes_settled: i64,
    pub nodes_total: i64,
}

/// `tui.transcript.workflow.status`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptWorkflowStatusCopy {
    pub completed: &'static str,
    pub errored: &'static str,
    pub pending: &'static str,
    pub running: &'static str,
    pub stopped: &'static str,
}

/// `tui.transcript.workflow.stopReason`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptWorkflowStopReasonCopy {
    pub user: &'static str,
    pub model: &'static str,
    pub provider: &'static str,
    pub interrupted: &'static str,
    pub superseded: &'static str,
}

/// The object parameter of `tui.transcript.workflow.interruptedNotice`.
#[derive(Debug, Clone, Copy)]
pub struct TuiTranscriptWorkflowInterruptedNoticeInput<'a> {
    pub label: &'a str,
    pub run_id: &'a str,
}

/// `tui.selection`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSelectionCopy {
    pub default_help: &'static str,
    pub disabled: fn(reason: &str) -> String,
    pub filter_line: fn(input: &TuiSelectionFilterLineInput<'_>) -> String,
    pub no_filter: &'static str,
}

/// The object parameter of `tui.selection.filterLine`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSelectionFilterLineInput<'a> {
    pub filter: &'a str,
    pub help: Option<&'a str>,
}

/// `tui.fileMention`.
#[derive(Debug, Clone, Copy)]
pub struct TuiFileMentionCopy {
    pub empty: &'static str,
    pub loading: &'static str,
    pub row: fn(input: &TuiFileMentionRowInput<'_>) -> String,
    pub title: &'static str,
}

/// The object parameter of `tui.fileMention.row`.
#[derive(Debug, Clone, Copy)]
pub struct TuiFileMentionRowInput<'a> {
    pub path: &'a str,
    pub selected: bool,
}

/// `tui.slash`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSlashCopy {
    pub title: &'static str,
    pub row: fn(input: &TuiSlashRowInput<'_>) -> String,
}

/// The object parameter of `tui.slash.row`.
#[derive(Debug, Clone, Copy)]
pub struct TuiSlashRowInput<'a> {
    pub name: &'a str,
    pub selected: bool,
    pub summary: &'a str,
}
