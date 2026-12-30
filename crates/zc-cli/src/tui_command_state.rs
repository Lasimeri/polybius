//! Port of `apps/zcode-cli/packages/cli/src/tui-command-state.ts` (56 lines): the prompt handler of
//! the interface as a type, and the mode the command line and the interface show.
//!
//! Differences from the TypeScript:
//! - `TuiPromptHandler` is a function that carries further functions as properties; here it is a
//!   struct whose member `submit` is that function.
//! - The app that `readTuiMode` is given may lack its runtime, the runtime's question or the mode;
//!   the port's app always has all three. [`read_tui_mode`] therefore never comes to `fallback`;
//!   what an absent answer gives stands in `tui_mode`, which its test drives.
//!
//! Nothing in the program calls this file until `tui_prompt_handler.rs` and `tui_command.rs` are
//! ported.

use std::sync::Arc;

use zc_bootstrap::app::types::ZCodeApp;
use zc_core::runtime::internal_methods::AgentRuntimeCoreMethods;
use zc_core::runtime::types::TitleGenerationConfig;
use zc_tui::types::{
    TuiEffortOption, TuiGetMainSessionId, TuiListMcpServers, TuiListModelOptions,
    TuiListWorkflowRuns, TuiReadSubagentTranscript, TuiReadSubagents, TuiRecallPreviousInput,
    TuiReplayWorkflowRuns, TuiSendInput, TuiSessionMetadata, TuiSetMode, TuiSubmitPrompt,
    TuiSubscribeSessionEvents,
};

use crate::cli_types::{CliModeState, CliPermissionMode, CliRuntimeMode};

/// The type of `TuiPromptHandler.close`.
pub type TuiClosePromptHandler = Arc<dyn Fn() -> Result<(), String> + Send + Sync>;

/// The type of `TuiPromptHandler.getSessionMetadata`.
pub type TuiGetSessionMetadata = Arc<dyn Fn() -> Result<TuiSessionMetadata, String> + Send + Sync>;

/// The type of `TuiPromptHandler.listEffortOptions`.
pub type TuiListEffortOptions = Arc<dyn Fn() -> Result<Vec<TuiEffortOption>, String> + Send + Sync>;

/// `TuiPromptHandler`.
#[derive(Clone)]
pub struct TuiPromptHandler {
    /// The function itself: sends a prompt.
    pub submit: TuiSubmitPrompt,
    /// `close`.
    pub close: Option<TuiClosePromptHandler>,
    /// `getSessionMetadata`.
    pub get_session_metadata: Option<TuiGetSessionMetadata>,
    /// `listEffortOptions`.
    pub list_effort_options: Option<TuiListEffortOptions>,
    /// `listMcpServers`.
    pub list_mcp_servers: Option<TuiListMcpServers>,
    /// `readSubagents`.
    pub read_subagents: Option<TuiReadSubagents>,
    /// `readSubagentTranscript`.
    pub read_subagent_transcript: Option<TuiReadSubagentTranscript>,
    /// `listWorkflowRuns`.
    pub list_workflow_runs: Option<TuiListWorkflowRuns>,
    /// `replayWorkflowRuns`.
    pub replay_workflow_runs: Option<TuiReplayWorkflowRuns>,
    /// `getMainSessionId`.
    pub get_main_session_id: Option<TuiGetMainSessionId>,
    /// `listModelOptions`.
    pub list_model_options: Option<TuiListModelOptions>,
    /// `recallPreviousInput`.
    pub recall_previous_input: Option<TuiRecallPreviousInput>,
    /// `sendInput`.
    pub send_input: Option<TuiSendInput>,
    /// `setMode`.
    pub set_mode: Option<TuiSetMode>,
    /// `subscribeSessionEvents`.
    pub subscribe_session_events: Option<TuiSubscribeSessionEvents>,
}

/// `TUI_TITLE_GENERATION_CONFIG`: the interface asks for titles with nothing set.
pub const TUI_TITLE_GENERATION_CONFIG: TitleGenerationConfig = TitleGenerationConfig {
    enabled: None,
    model_selection: None,
    timeout_ms: None,
};

/// `createCliModeState`.
pub fn create_cli_mode_state(mode: Option<CliPermissionMode>) -> CliModeState {
    CliModeState {
        current: mode,
        override_: mode,
    }
}

/// `currentCliMode`.
pub fn current_cli_mode(state: &CliModeState) -> CliRuntimeMode {
    state
        .current
        .or(state.override_)
        .unwrap_or(CliRuntimeMode::Build)
}

/// `readTuiMode`: the interface's Plan entry projects the runtime's independent planning flag.
pub fn read_tui_mode(app: &dyn ZCodeApp, fallback: CliRuntimeMode) -> CliRuntimeMode {
    tui_mode(
        Some(app.runtime().get_plan_enabled()),
        || Some(app.get_mode()),
        fallback,
    )
}

/// The rule of [`read_tui_mode`]. The app's mode is asked for only where planning is not on.
fn tui_mode(
    plan_enabled: Option<bool>,
    mode: impl FnOnce() -> Option<CliRuntimeMode>,
    fallback: CliRuntimeMode,
) -> CliRuntimeMode {
    if plan_enabled == Some(true) {
        CliRuntimeMode::Plan
    } else {
        mode().unwrap_or(fallback)
    }
}

#[cfg(test)]
mod tests {
    use zc_contracts::interfaces::session_port::CollaborationMode::{
        Auto, Build, Edit, Plan, Yolo,
    };

    use super::*;

    /// The mode of the command line over what is present, the mode of the interface over the
    /// planning flag, and that the app is not asked for its mode while planning is on.
    #[test]
    fn a_mode_comes_from_the_first_place_that_has_one() {
        let mut wrong = Vec::new();
        for mode in [None, Some(Edit)] {
            let state = create_cli_mode_state(mode);
            if (state.current, state.override_) != (mode, mode) {
                wrong.push(format!("a new state of {mode:?}"));
            }
        }
        let states = [
            (Some(Auto), Some(Yolo), Auto),
            (Some(Auto), None, Auto),
            (None, Some(Yolo), Yolo),
            (None, None, Build),
        ];
        for (current, override_, owed) in states {
            if current_cli_mode(&CliModeState { current, override_ }) != owed {
                wrong.push(format!("the state {current:?}, {override_:?}"));
            }
        }
        let shown = [
            (Some(true), Some(Edit), Plan, false),
            (Some(true), None, Plan, false),
            (Some(false), Some(Edit), Edit, true),
            (Some(false), None, Yolo, true),
            (None, Some(Edit), Edit, true),
            (None, None, Yolo, true),
        ];
        for (plan, mode, owed, owed_question) in shown {
            let mut asked = false;
            let answer = tui_mode(
                plan,
                || {
                    asked = true;
                    mode
                },
                Yolo,
            );
            if (answer, asked) != (owed, owed_question) {
                wrong.push(format!("planning {plan:?} with the mode {mode:?}"));
            }
        }
        assert!(wrong.is_empty(), "{} differ: {wrong:?}", wrong.len());
    }
}
