//! Port of `apps/zcode-cli/packages/tui/src/index.ts` (39 lines): what the package shows to the
//! others, `runTui` and 36 types.
//!
//! `run_tui` asks its caller for the maker of its renderer, which `runTui` makes itself: the types
//! of that argument (`TuiRenderer`, `TuiRendererConfig`) are named through their own module. The two
//! makers below, `create_tui_renderer` and `create_tui_renderer_on`, are the port's own.

pub use crate::renderer::{create_tui_renderer, create_tui_renderer_on};
/// The port's own too: what [`create_tui_renderer_on`] takes for the signals that end it.
pub use crate::renderer_signals::TuiSignals;
pub use crate::tui::run_tui;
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
