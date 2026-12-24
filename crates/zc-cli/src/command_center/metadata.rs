//! Port of `apps/zcode-cli/packages/cli/src/command-center/metadata.ts` (22 lines).

use zc_json::Maybe;
use zc_tui::types::{TuiPrompt, TuiPromptInput, TuiSubmitPromptResult};

use crate::command_center::types::{CommandCenterApp, CommandCenterDeps};

/// `normalizeTuiPromptInput(input)`.
pub fn normalize_tui_prompt_input(input: &TuiPromptInput) -> TuiPrompt {
    match input {
        TuiPromptInput::Text(text) => TuiPrompt {
            text: text.clone(),
            attachments: None,
            model_selection: None,
        },
        TuiPromptInput::Prompt(prompt) => prompt.clone(),
    }
}

/// `attachCurrentSessionMetadata(result, deps, app)`: what the result does not say itself comes
/// from the session.
pub fn attach_current_session_metadata(
    result: TuiSubmitPromptResult,
    deps: &CommandCenterDeps,
    app: &CommandCenterApp,
) -> TuiSubmitPromptResult {
    TuiSubmitPromptResult {
        locale: result.locale.or_else(|| app.locale()),
        mode: result.mode.or_else(|| deps.mode()),
        model: result.model.or_else(|| app.model()),
        theme: result.theme.or_else(|| app.theme()),
        thought_level: Maybe::from_nullable(
            result.thought_level.value().or_else(|| app.thought_level()),
        ),
        ..result
    }
}
