//! Port of `apps/zcode-cli/packages/tui/src/app-keyboard-suggestions.ts`: Up and Down in the open
//! suggestion list ([`handle_suggestion_navigation_key`]).
//!
//! Difference: each selection and its setter are one `&mut Option<..>`.

use crate::app_input::clamp_index;
use crate::app_model::{
    EffortCommandSelectionState, ModeCommandSelectionState, ModelCommandSelectionState,
    SlashCommand, SlashSelectionState,
};
use crate::app_selection_keyboard::TuiKeyEvent;
use crate::types::{TuiEffortOption, TuiModeOption, TuiModelOption};

/// `SuggestionNavigationInput`: the four lists as filtered, their selections, and what marks the
/// key as used.
pub struct SuggestionNavigationInput<'a> {
    /// `consumeKey`.
    pub consume_key: &'a mut dyn FnMut(&TuiKeyEvent),
    /// `effortSelection`, `setEffortSelection`.
    pub effort_selection: &'a mut Option<EffortCommandSelectionState>,
    /// `filteredEffortOptions`.
    pub filtered_effort_options: &'a [TuiEffortOption],
    /// `filteredModeOptions`.
    pub filtered_mode_options: &'a [TuiModeOption],
    /// `filteredModelOptions`.
    pub filtered_model_options: &'a [TuiModelOption],
    /// `filteredSlashCommands`.
    pub filtered_slash_commands: &'a [SlashCommand],
    /// The key.
    pub key: &'a TuiKeyEvent,
    /// `modelSelection`, `setModelSelection`.
    pub model_selection: &'a mut Option<ModelCommandSelectionState>,
    /// `modeSelection`, `setModeSelection`.
    pub mode_selection: &'a mut Option<ModeCommandSelectionState>,
    /// `slashSelection`, `setSlashSelection`.
    pub slash_selection: &'a mut Option<SlashSelectionState>,
}

/// `handleSuggestionNavigationKey`: Up and Down move the selection of the first open list that
/// has rows (models, efforts, modes, slash commands) and are used up; every other key, and a key
/// with no such list, is left alone (false).
pub fn handle_suggestion_navigation_key(input: SuggestionNavigationInput<'_>) -> bool {
    let Some(delta) = suggestion_navigation_delta(input.key) else {
        return false;
    };
    let moved = move_suggestion(
        delta,
        input.filtered_model_options.len(),
        input.model_selection,
    ) || move_suggestion(
        delta,
        input.filtered_effort_options.len(),
        input.effort_selection,
    ) || move_suggestion(
        delta,
        input.filtered_mode_options.len(),
        input.mode_selection,
    ) || move_suggestion(
        delta,
        input.filtered_slash_commands.len(),
        input.slash_selection,
    );
    if moved {
        (input.consume_key)(input.key);
    }
    moved
}

fn suggestion_navigation_delta(key: &TuiKeyEvent) -> Option<i64> {
    match key.name.as_str() {
        "up" => Some(-1),
        "down" => Some(1),
        _ => None,
    }
}

fn move_suggestion(
    delta: i64,
    option_count: usize,
    selection: &mut Option<SlashSelectionState>,
) -> bool {
    let Some(selection) = selection else {
        return false;
    };
    if option_count == 0 {
        return false;
    }
    selection.selected_index = clamp_index(selection.selected_index + delta, option_count) as i64;
    true
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_keyboard_helpers::tests::{efforts, models, modes, slash};
    use crate::app_sidebar::tests::record;

    /// The record's trace: the setter called with its value, then the used key. A row with
    /// `empty` has no rows in the first of its open lists.
    #[test]
    fn up_and_down_move_the_open_list_as_recorded() {
        let rows = record("suggestion");
        assert_eq!(rows.len(), 84);
        for row in rows {
            let open: Vec<&str> = row["open"]
                .as_array()
                .unwrap()
                .iter()
                .map(|kind| kind.as_str().unwrap())
                .collect();
            let index = row["index"].as_i64().unwrap();
            let empty = row["empty"].as_bool().unwrap();
            let full = |kind: &str| !(empty && open.first() == Some(&kind));
            let (mut model_rows, mut effort_rows) = (models(), efforts());
            let (mut mode_rows, mut slash_rows) = (modes(), slash());
            model_rows.retain(|_| full("model"));
            effort_rows.retain(|_| full("effort"));
            mode_rows.retain(|_| full("mode"));
            slash_rows.retain(|_| full("slash"));
            let start = |kind: &str| {
                open.contains(&kind).then_some(SlashSelectionState {
                    selected_index: index,
                })
            };
            let kinds = ["model", "effort", "mode", "slash"];
            let [mut model, mut effort, mut mode, mut commands] = kinds.map(start);
            let mut trace: Vec<Value> = Vec::new();
            let mut used: Vec<Value> = Vec::new();
            let handled = handle_suggestion_navigation_key(SuggestionNavigationInput {
                consume_key: &mut |key| used.push(json!(["consume", key.name])),
                effort_selection: &mut effort,
                filtered_effort_options: &effort_rows,
                filtered_mode_options: &mode_rows,
                filtered_model_options: &model_rows,
                filtered_slash_commands: &slash_rows,
                key: &TuiKeyEvent::named(row["name"].as_str().unwrap()),
                model_selection: &mut model,
                mode_selection: &mut mode,
                slash_selection: &mut commands,
            });
            // The list the record says was set holds the recorded value, the others are as before.
            let set = row["trace"][0][0].as_str();
            for (kind, now) in kinds.into_iter().zip([model, effort, mode, commands]) {
                if set == Some(kind) {
                    let value = json!({"selectedIndex": now.unwrap().selected_index});
                    trace.push(json!([kind, value]));
                } else {
                    assert_eq!(now, start(kind), "{row}");
                }
            }
            trace.append(&mut used);
            assert_eq!(
                json!([handled, trace]),
                json!([row["handled"], row["trace"]])
            );
        }
    }
}
