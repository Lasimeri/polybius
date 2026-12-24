//! Port of `apps/zcode-cli/packages/tui/src/app-effort-command.ts`: the suggestions of `/effort`
//! while it is typed.
//!
//! Differences: the hook `useEffortCommandController` is [`EffortCommandController`]; its inputs
//! (the draft and the efforts) are set with [`EffortCommandController::update`] before each draw,
//! and `setSelection` is the public field.

use crate::app_input::{
    filter_effort_options, reconcile_effort_command_selection, selected_effort_option,
};
use crate::app_model::EffortCommandSelectionState;
use crate::types::TuiEffortOption;

/// `useEffortCommandController`: the efforts that match the draft and the highlighted one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EffortCommandController {
    /// `selection` and `setSelection`.
    pub selection: Option<EffortCommandSelectionState>,
    effort_options: Vec<TuiEffortOption>,
    filtered_options: Vec<TuiEffortOption>,
}

impl EffortCommandController {
    /// The screen draws with this draft and these efforts.
    pub fn update(&mut self, draft: &str, effort_options: &[TuiEffortOption]) {
        self.effort_options = effort_options.to_vec();
        self.filtered_options = filter_effort_options(draft, effort_options);
    }

    /// `filteredOptions`.
    pub fn filtered_options(&self) -> &[TuiEffortOption] {
        &self.filtered_options
    }

    /// `reconcileDraft`: the draft was edited to `value`; the first effort is highlighted while
    /// it is an `/effort` command, else none is.
    pub fn reconcile_draft(&mut self, value: &str) -> Option<EffortCommandSelectionState> {
        self.selection = reconcile_effort_command_selection(value, &self.effort_options);
        self.selection
    }

    /// `selectedOption`: the highlighted effort when `submitted_value` is an `/effort` command.
    pub fn selected_option(&self, submitted_value: &str) -> Option<TuiEffortOption> {
        selected_effort_option(submitted_value, self.selection, &self.filtered_options)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The rows with this label of lanes/t18/components_probe.out and components2_probe.out,
    /// which share no label.
    pub(crate) fn components_record(label: &str) -> Vec<Value> {
        let head = format!("{label}\t");
        let first = include_str!("../../../lanes/t18/components_probe.out");
        first
            .lines()
            .chain(include_str!("../../../lanes/t18/components2_probe.out").lines())
            .filter_map(|line| line.strip_prefix(&head))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// A selection as a row writes it.
    pub(crate) fn selection_value(selection: Option<EffortCommandSelectionState>) -> Value {
        selection.map_or(
            Value::Null,
            |state| json!({"selectedIndex": state.selected_index}),
        )
    }

    #[test]
    fn the_controller_follows_the_recorded_scripts() {
        let efforts: Vec<TuiEffortOption> = serde_json::from_value(json!([
            {"id": "low", "label": "Low", "description": "Quick answers"},
            {"id": "high", "label": "High"},
            {"id": "max", "label": "max", "description": " "}
        ]))
        .unwrap();
        let rows = components_record("effortCommand");
        assert_eq!(rows.len(), 3);
        for row in rows {
            let mut controller = EffortCommandController::default();
            let mut draft = String::new();
            controller.update(&draft, &efforts);
            let steps = row["steps"].as_array().unwrap();
            for (step, state) in steps.iter().zip(row["states"].as_array().unwrap()) {
                if let Some(text) = step["draft"].as_str() {
                    draft = text.to_string();
                }
                let mut result = Value::Null;
                if let Some(value) = step["reconcile"].as_str() {
                    result = selection_value(controller.reconcile_draft(value));
                }
                if let Some(selected_index) = step["select"].as_i64() {
                    controller.selection = Some(EffortCommandSelectionState { selected_index });
                }
                if let Some(value) = step["submit"].as_str() {
                    result = json!(controller.selected_option(value).map(|one| one.id));
                }
                controller.update(&draft, &efforts);
                let filtered: Vec<&str> = controller
                    .filtered_options()
                    .iter()
                    .map(|one| one.id.as_str())
                    .collect();
                let selection = selection_value(controller.selection);
                assert_eq!(
                    json!({"result": result, "filtered": filtered, "selection": selection}),
                    *state,
                    "{step} of {row}"
                );
            }
        }
    }
}
