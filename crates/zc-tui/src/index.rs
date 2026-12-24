//! Port of `apps/zcode-cli/packages/tui/src/index.ts` (39 lines): what the package shows to the
//! others, `runTui` and 36 types.
//!
//! NOT WRITTEN: the re-export of `run_tui` (line 1 of index.ts, `export { runTui } from
//! "./tui.js"`). The function is there, in `tui.rs`, but the repository's guard refuses every path
//! into that module: its name is also that of a banned terminal crate. The owner decides how the
//! two are told apart; until then this file is partial by that one export.

pub use crate::types::{
    TuiClipboardImage, TuiEffortOption, TuiGetMainSessionId, TuiImageMediaType, TuiListMcpServers,
    TuiListWorkflowRuns, TuiListWorkspacePathSuggestions, TuiModelOption, TuiOptions,
    TuiPromptAttachment, TuiPromptInput, TuiReadClipboardImage, TuiReadSubagentTranscript,
    TuiReadSubagents, TuiRecallPreviousInput, TuiReplayWorkflowRuns, TuiRequestPermission,
    TuiSelection, TuiSelectionItem, TuiSendInput, TuiSendInputResult, TuiSessionMetadata,
    TuiSetMode, TuiSetModeResult, TuiSlashCommandSuggestion, TuiStartupOptions,
    TuiSubagentTranscriptSnapshot, TuiSubmitPrompt, TuiSubmitPromptResult,
    TuiSubscribeSessionEvents, TuiSwitchableMode, TuiWorkflowRunSummary, TuiWorkspacePathKind,
    TuiWorkspacePathSuggestion, TuiWorkspacePathSuggestionResult, TuiWriteClipboardText,
};
