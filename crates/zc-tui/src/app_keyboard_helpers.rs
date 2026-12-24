//! Port of `apps/zcode-cli/packages/tui/src/app-keyboard-helpers.ts`: Tab's completion of the four
//! suggestion lists, the rule for Up and Down in the input history, the mode key, the `+` / `-`
//! keys of the workflow cards, and Ctrl-C (clear the draft, then ask, then leave).
//!
//! Differences: `setDraftValue` is a callback. opentui's `key.name ?? key.raw` is the name, or the
//! key's text when it has no name ([`TuiKeyEvent`] writes an absent name as an empty one).

use crate::app_input::clamp_index;
use crate::app_model::{
    EffortCommandSelectionState, ModeCommandSelectionState, ModelCommandSelectionState,
    SlashCommand, SlashSelectionState,
};
use crate::app_model_ref::model_option_value;
use crate::app_selection_keyboard::TuiKeyEvent;
use crate::types::{TuiEffortOption, TuiModeOption, TuiModelOption};

/// `completeSlashCommand`: the draft becomes the selected command and a space. False without a
/// selection or a command.
pub fn complete_slash_command(
    commands: &[SlashCommand],
    slash_selection: Option<SlashSelectionState>,
    set_draft_value: &mut dyn FnMut(&str),
) -> bool {
    let Some(command) = chosen(commands, slash_selection) else {
        return false;
    };
    set_draft_value(&format!("/{} ", command.name));
    true
}

/// `completeModelCommand`: the draft becomes `/model <provider/model>`.
pub fn complete_model_command(
    models: &[TuiModelOption],
    model_selection: Option<ModelCommandSelectionState>,
    set_draft_value: &mut dyn FnMut(&str),
) -> bool {
    let Some(model) = chosen(models, model_selection) else {
        return false;
    };
    set_draft_value(&format!("/model {}", model_option_value(model)));
    true
}

/// `completeEffortCommand`: the draft becomes `/effort <id>`.
pub fn complete_effort_command(
    efforts: &[TuiEffortOption],
    effort_selection: Option<EffortCommandSelectionState>,
    set_draft_value: &mut dyn FnMut(&str),
) -> bool {
    let Some(effort) = chosen(efforts, effort_selection) else {
        return false;
    };
    set_draft_value(&format!("/effort {}", effort.id));
    true
}

/// `completeModeCommand`: the draft becomes `/mode <id>`.
pub fn complete_mode_command(
    modes: &[TuiModeOption],
    mode_selection: Option<ModeCommandSelectionState>,
    set_draft_value: &mut dyn FnMut(&str),
) -> bool {
    let Some(mode) = chosen(modes, mode_selection) else {
        return false;
    };
    set_draft_value(&format!("/mode {}", mode.id.as_str()));
    true
}

/// The option of a list its selection points at, kept inside the list; none without a selection.
fn chosen<T>(options: &[T], selection: Option<SlashSelectionState>) -> Option<&T> {
    options.get(clamp_index(selection?.selected_index, options.len()))
}

/// `shouldHandleInputHistoryNavigation`: Up and Down walk the history while a recalled input is
/// shown or the draft is empty. Whether a turn runs does not matter: streaming output leaves the
/// input box editable, and blocking then made the history unavailable exactly when users queue
/// follow-ups.
pub fn should_handle_input_history_navigation(
    draft_value: &str,
    input_history_active: bool,
) -> bool {
    input_history_active || draft_value.is_empty()
}

/// `isModeSwitchKey`: Shift+Tab.
pub fn is_mode_switch_key(key: &TuiKeyEvent) -> bool {
    key.name == "tab" && key.shift
}

/// What `+` and `-` do to the workflow cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkflowExpansionAction {
    /// `expand`.
    Expand,
    /// `collapse`.
    Collapse,
}

impl WorkflowExpansionAction {
    /// The original's word.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowExpansionAction::Expand => "expand",
            WorkflowExpansionAction::Collapse => "collapse",
        }
    }
}

/// `workflowExpansionActionFor`: the complete rule for `+` / `-`, which unfold or fold all
/// workflow cards: the key and both gates, a pure function so that it can be tested directly.
/// Key: a bare `+` or `-`; combinations with Ctrl or Meta belong to others and are never taken.
/// Gates: the draft must be empty and at least one workflow card must exist. Otherwise both keys
/// have to reach the draft as usual (the first character of a pasted diff is a `+` or `-`: taking
/// it would damage the input).
pub fn workflow_expansion_action_for(
    key: &TuiKeyEvent,
    draft_value: &str,
    has_cards: bool,
) -> Option<WorkflowExpansionAction> {
    if key.ctrl || key.meta {
        return None;
    }
    if !draft_value.is_empty() || !has_cards {
        return None;
    }
    let character = if key.name.is_empty() {
        &key.sequence
    } else {
        &key.name
    };
    match character.as_str() {
        "+" => Some(WorkflowExpansionAction::Expand),
        "-" => Some(WorkflowExpansionAction::Collapse),
        _ => None,
    }
}

/// The status after Ctrl-C cleared a draft.
pub const PROMPT_DRAFT_CLEARED_STATUS: &str = "Ready.";
/// The status after the first Ctrl-C on an empty draft.
pub const CTRL_C_EXIT_PROMPT: &str = "Press Ctrl-C again to exit.";
/// How long a second Ctrl-C counts as the confirmation.
pub const CTRL_C_EXIT_CONFIRMATION_WINDOW_MS: i64 = 2_000;

/// `shouldClearPromptDraftOnCtrlC`: Ctrl-C clears a draft that has text.
pub fn should_clear_prompt_draft_on_ctrl_c(draft_value: &str) -> bool {
    !draft_value.is_empty()
}

/// `CtrlCExitGuard`: when Ctrl-C was pressed last, while that press can still be confirmed.
/// `createCtrlCExitGuard` is its default value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CtrlCExitGuard {
    /// `lastPressAtMs`.
    pub last_press_at_ms: Option<i64>,
}

/// `CtrlCExitIntent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CtrlCExitIntent {
    /// `confirm_exit`: the program ends.
    ConfirmExit,
    /// `show_prompt`: the status asks for a second press.
    ShowPrompt,
}

impl CtrlCExitIntent {
    /// The original's word.
    pub fn as_str(self) -> &'static str {
        match self {
            CtrlCExitIntent::ConfirmExit => "confirm_exit",
            CtrlCExitIntent::ShowPrompt => "show_prompt",
        }
    }
}

/// `createCtrlCExitGuard`.
pub fn create_ctrl_c_exit_guard() -> CtrlCExitGuard {
    CtrlCExitGuard::default()
}

/// `resolveCtrlCExitIntent`: a press within `window_ms` (`None`: the default window) of the last
/// one, not before it, leaves; any other press starts the window anew.
pub fn resolve_ctrl_c_exit_intent(
    guard: &mut CtrlCExitGuard,
    now_ms: i64,
    window_ms: Option<i64>,
) -> CtrlCExitIntent {
    let window = window_ms.unwrap_or(CTRL_C_EXIT_CONFIRMATION_WINDOW_MS);
    if let Some(last) = guard.last_press_at_ms
        && (0..=window).contains(&(now_ms - last))
    {
        guard.last_press_at_ms = None;
        return CtrlCExitIntent::ConfirmExit;
    }
    guard.last_press_at_ms = Some(now_ms);
    CtrlCExitIntent::ShowPrompt
}

/// `resetCtrlCExitGuard`.
pub fn reset_ctrl_c_exit_guard(guard: &mut CtrlCExitGuard) {
    guard.last_press_at_ms = None;
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};
    use zc_contracts::interfaces::session_port::CollaborationMode;

    use super::*;
    use crate::app_sidebar::tests::record;

    /// The four lists of the record: slash commands, models, efforts, modes.
    pub(crate) fn slash() -> Vec<SlashCommand> {
        [("help", "Help"), ("model", "Model")]
            .map(|(name, summary)| SlashCommand {
                aliases: None,
                name: name.to_string(),
                summary: summary.to_string(),
                usage: format!("/{name}"),
            })
            .to_vec()
    }

    pub(crate) fn models() -> Vec<TuiModelOption> {
        let properties = json!({
            "inputFormat": {
                "supportsText": true, "supportsImage": false, "supportsVideo": false,
                "supportsAudio": false, "supportsPdf": false
            },
            "outputFormat": {"supportsText": true}
        });
        serde_json::from_value(json!([
            {"ref": {"providerId": "local", "modelId": "m1"}, "label": "M1",
             "properties": properties},
            {"ref": {"providerId": "local", "modelId": "m2"}, "label": "M2",
             "properties": properties}
        ]))
        .unwrap()
    }

    pub(crate) fn efforts() -> Vec<TuiEffortOption> {
        [("low", "Low"), ("high", "High")]
            .map(|(id, label)| TuiEffortOption {
                description: None,
                id: id.to_string(),
                label: label.to_string(),
            })
            .to_vec()
    }

    pub(crate) fn modes() -> Vec<TuiModeOption> {
        [
            (CollaborationMode::Plan, "Plan"),
            (CollaborationMode::Yolo, "Yolo"),
        ]
        .map(|(id, label)| TuiModeOption {
            description: "d",
            id,
            label: label.to_string(),
        })
        .to_vec()
    }

    /// A selection state as a row writes it (`null`: none).
    pub(crate) fn selection(index: &Value) -> Option<SlashSelectionState> {
        index
            .as_i64()
            .map(|selected_index| SlashSelectionState { selected_index })
    }

    /// A key as a row writes it.
    pub(crate) fn key(row: &Value) -> TuiKeyEvent {
        let flag = |name: &str| row[name].as_bool().unwrap();
        TuiKeyEvent {
            name: row["name"].as_str().unwrap().to_string(),
            ctrl: flag("ctrl"),
            meta: flag("meta"),
            shift: flag("shift"),
            sequence: row["sequence"].as_str().unwrap().to_string(),
        }
    }

    fn unless<T>(empty: bool, list: Vec<T>) -> Vec<T> {
        if empty { Vec::new() } else { list }
    }

    #[test]
    fn tab_completes_the_selected_option_as_recorded() {
        let rows = record("complete");
        assert_eq!(rows.len(), 40);
        for row in rows {
            let empty = row["empty"].as_bool().unwrap();
            let at = selection(&row["index"]);
            let mut set: Vec<String> = Vec::new();
            let mut put = |value: &str| set.push(value.to_string());
            let done = match row["kind"].as_str().unwrap() {
                "slash" => complete_slash_command(&unless(empty, slash()), at, &mut put),
                "model" => complete_model_command(&unless(empty, models()), at, &mut put),
                "effort" => complete_effort_command(&unless(empty, efforts()), at, &mut put),
                "mode" => complete_mode_command(&unless(empty, modes()), at, &mut put),
                other => panic!("{other}"),
            };
            assert_eq!(
                json!([done, set]),
                json!([row["done"], row["set"]]),
                "{row}"
            );
        }
    }

    #[test]
    fn the_history_the_mode_key_and_the_card_keys_follow_the_record() {
        for row in record("historyNavigation") {
            let handled = should_handle_input_history_navigation(
                row["draftValue"].as_str().unwrap(),
                row["inputHistoryActive"].as_bool().unwrap(),
            );
            assert_eq!(json!(handled), row["handled"], "{row}");
        }
        for row in record("modeSwitchKey") {
            assert_eq!(
                json!(is_mode_switch_key(&key(&row["key"]))),
                row["is"],
                "{row}"
            );
        }
        let rows = record("expansion");
        assert_eq!(rows.len(), 28);
        for row in rows {
            let action = workflow_expansion_action_for(
                &key(&row["key"]),
                row["draftValue"].as_str().unwrap(),
                row["hasCards"].as_bool().unwrap(),
            );
            assert_eq!(
                json!(action.map(WorkflowExpansionAction::as_str)),
                row["action"],
                "{row}"
            );
        }
    }

    #[test]
    fn ctrl_c_asks_and_leaves_as_recorded() {
        assert_eq!(
            record("ctrlc.constants")[0],
            json!([
                PROMPT_DRAFT_CLEARED_STATUS,
                CTRL_C_EXIT_PROMPT,
                CTRL_C_EXIT_CONFIRMATION_WINDOW_MS,
                should_clear_prompt_draft_on_ctrl_c(""),
                should_clear_prompt_draft_on_ctrl_c("a"),
            ])
        );
        for row in record("ctrlc") {
            let mut guard = create_ctrl_c_exit_guard();
            let intents: Vec<Value> = row["script"]
                .as_array()
                .unwrap()
                .iter()
                .map(|step| match step.as_i64() {
                    Some(now) => {
                        let intent = resolve_ctrl_c_exit_intent(&mut guard, now, None);
                        json!([intent.as_str(), guard.last_press_at_ms])
                    }
                    None => {
                        reset_ctrl_c_exit_guard(&mut guard);
                        json!(["reset", guard.last_press_at_ms])
                    }
                })
                .collect();
            assert_eq!(json!(intents), row["intents"], "{row}");
        }
    }
}
