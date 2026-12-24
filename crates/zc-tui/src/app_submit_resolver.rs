//! Port of `apps/zcode-cli/packages/tui/src/app-submit-resolver.ts`: the text Enter submits when a
//! suggestion list is open ([`resolve_composer_submitted_text`]).

use crate::app_input::selected_slash_command;
use crate::app_model::{SlashCommand, SlashSelectionState};
use crate::app_model_ref::model_option_value;
use crate::types::{TuiEffortOption, TuiModeOption, TuiModelOption};

/// What the submitted text is resolved against (the object parameter of the original).
#[derive(Debug, Clone, Copy)]
pub struct ComposerSubmission<'a> {
    /// The highlighted effort of an open `/effort` list.
    pub effort_option: Option<&'a TuiEffortOption>,
    /// The highlighted mode of an open `/mode` list.
    pub mode_option: Option<&'a TuiModeOption>,
    /// The highlighted model of an open `/model` list.
    pub model_option: Option<&'a TuiModelOption>,
    /// The commands the slash list shows.
    pub slash_commands: &'a [SlashCommand],
    /// The slash list's selection.
    pub slash_selection: Option<SlashSelectionState>,
    /// The text of the input box.
    pub submitted_value: &'a str,
}

/// `resolveComposerSubmittedText`: the command of the highlighted model, else effort, else mode,
/// else the highlighted slash command, else the text itself.
pub fn resolve_composer_submitted_text(input: &ComposerSubmission<'_>) -> String {
    let slash_command = selected_slash_command(
        input.submitted_value,
        input.slash_selection,
        input.slash_commands,
    );
    if let Some(model) = input.model_option {
        return format!("/model {}", model_option_value(model));
    }
    if let Some(effort) = input.effort_option {
        return format!("/effort {}", effort.id);
    }
    if let Some(mode) = input.mode_option {
        return format!("/mode {}", mode.id.as_str());
    }
    if let Some(command) = slash_command {
        return format!("/{}", command.name);
    }
    input.submitted_value.to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::app_input::filter_slash_commands;
    use crate::app_keyboard_helpers::tests::{efforts, models, modes, selection, slash};
    use crate::app_sidebar::tests::record;

    /// The record offers the second option of each list.
    #[test]
    fn enter_submits_the_highlighted_option_as_recorded() {
        let (models, efforts, modes) = (models(), efforts(), modes());
        let rows = record("submitted");
        assert_eq!(rows.len(), 48);
        for row in rows {
            let submitted_value = row["submittedValue"].as_str().unwrap();
            let option = row["option"].as_str();
            let slash_commands = filter_slash_commands(submitted_value, &slash());
            let text = resolve_composer_submitted_text(&ComposerSubmission {
                effort_option: (option == Some("effort")).then(|| &efforts[1]),
                mode_option: (option == Some("mode")).then(|| &modes[1]),
                model_option: (option == Some("model")).then(|| &models[1]),
                slash_commands: &slash_commands,
                slash_selection: selection(&row["index"]),
                submitted_value,
            });
            assert_eq!(json!(text), row["text"], "{row}");
        }
    }
}
