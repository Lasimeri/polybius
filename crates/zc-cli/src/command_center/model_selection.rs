//! Port of `apps/zcode-cli/packages/cli/src/command-center/model-selection.ts` (23 lines).

use zc_shared::model_selection::{ModelSelection, ModelSelectionOptions};

use crate::command_center::types::{CommandCenterApp, CommandCenterDeps};

/// `rememberCurrentModelSelection(app, deps)`: the text to add to the answer. The switch in the
/// session has happened already, so a failed write of the preference is a warning, never a failed
/// switch.
pub fn remember_current_model_selection(
    app: &CommandCenterApp,
    deps: &CommandCenterDeps,
) -> String {
    let Some(save) = &deps.save_default_model_selection else {
        return String::new();
    };
    let option = app.get_current_model_option.as_ref().and_then(|get| get());
    let level = app.thought_level().filter(|level| !level.is_empty());
    let saved = match (option, level) {
        (Some(option), Some(level)) => save(ModelSelection {
            provider_id: option.ref_.provider_id,
            model_id: option.ref_.model_id,
            options: Some(ModelSelectionOptions {
                reasoning_level: Some(level),
            }),
        }),
        _ => Err("Current model selection is incomplete.".to_string()),
    };
    match saved {
        Ok(()) => String::new(),
        Err(message) => format!(
            "\nWarning: The current selection is active, but could not be saved as the default for new sessions: {message}"
        ),
    }
}
