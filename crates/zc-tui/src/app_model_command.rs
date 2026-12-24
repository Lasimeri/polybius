//! Port of `apps/zcode-cli/packages/tui/src/app-model-command.ts`: the suggestions of `/model`
//! while it is typed, with the catalog read again each time the command is opened.
//!
//! Differences: the hook `useModelCommandController` is [`ModelCommandController`];
//! [`ModelCommandController::update`] runs before each draw and stands for both effects: it moves
//! the selection and gives a [`ModelCatalogQuery`] when the catalog is to be read, which the host
//! runs on a thread of its own and hands back to [`ModelCommandController::settle`]. `setSelection`
//! is the public field.

use std::sync::Arc;

use crate::app_input::{
    filter_model_options, model_command_query, reconcile_model_command_selection,
    selected_model_option,
};
use crate::app_model::ModelCommandSelectionState;
use crate::app_workflow_seed::same_function;
use crate::types::{TuiListModelOptions, TuiModelOption, TuiSubmitPromptResult};

/// One reading of the catalog.
#[derive(Clone)]
pub struct ModelCatalogQuery {
    list_model_options: TuiListModelOptions,
    serial: u64,
}

impl ModelCatalogQuery {
    /// Asks for the models (blocks).
    pub fn ask(&self) -> Result<Vec<TuiModelOption>, String> {
        (self.list_model_options)()
    }
}

/// `useModelCommandController`: the models that match the draft and the highlighted one.
#[derive(Default)]
pub struct ModelCommandController {
    /// `selection` and `setSelection`.
    pub selection: Option<ModelCommandSelectionState>,
    model_options: Arc<[TuiModelOption]>,
    filtered_options: Vec<TuiModelOption>,
    /// Counts the lists set: the identity of `modelOptions`.
    options_version: u64,
    /// The dependencies of the reading effect at its last run.
    read_for: Option<(bool, Option<TuiListModelOptions>)>,
    /// The dependencies of the selection effect at its last run.
    selected_for: Option<(bool, u64)>,
    /// The query whose answer still counts.
    waiting_for: Option<u64>,
    serial: u64,
}

impl ModelCommandController {
    /// The models of the screen's start: those of the first answer, else those of the options.
    pub fn new(
        initial_result: Option<&TuiSubmitPromptResult>,
        model_options: Option<&[TuiModelOption]>,
    ) -> ModelCommandController {
        let initial = initial_result.and_then(|result| result.model_options.as_deref());
        ModelCommandController {
            model_options: initial.or(model_options).unwrap_or_default().into(),
            ..ModelCommandController::default()
        }
    }

    /// The screen draws with this draft and this reader. Gives a query when the draft has become
    /// a `/model` command (or the reader another one meanwhile); the answer of an earlier query
    /// does not count any more once the command is closed.
    pub fn update(
        &mut self,
        draft: &str,
        list_model_options: Option<&TuiListModelOptions>,
    ) -> Option<ModelCatalogQuery> {
        let active = model_command_query(draft).is_some();
        let same = self.read_for.as_ref().is_some_and(|(was_active, list)| {
            *was_active == active && same_function(list.as_ref(), list_model_options)
        });
        let mut query = None;
        if !same {
            self.read_for = Some((active, list_model_options.cloned()));
            self.waiting_for = None;
            if let Some(list) = list_model_options.filter(|_| active) {
                self.serial += 1;
                self.waiting_for = Some(self.serial);
                query = Some(ModelCatalogQuery {
                    list_model_options: list.clone(),
                    serial: self.serial,
                });
            }
        }
        // Opening from an empty catalog must admit selection when the fresh catalog arrives.
        let selected_for = Some((active, self.options_version));
        if self.selected_for != selected_for {
            self.selected_for = selected_for;
            self.selection = (active && !self.model_options.is_empty()).then(|| {
                self.selection
                    .unwrap_or(ModelCommandSelectionState { selected_index: 0 })
            });
        }
        self.filtered_options = filter_model_options(draft, &self.model_options);
        query
    }

    /// The answer of `query`. A failure keeps the models there are.
    pub fn settle(
        &mut self,
        query: &ModelCatalogQuery,
        answer: Result<Vec<TuiModelOption>, String>,
    ) {
        if self.waiting_for != Some(query.serial) {
            return;
        }
        self.waiting_for = None;
        if let Ok(models) = answer {
            self.set_model_options(models);
        }
    }

    /// The screen goes (the effect's cleanup): no answer counts any more.
    pub fn stop(&mut self) {
        self.waiting_for = None;
    }

    /// `setModelOptions`.
    pub fn set_model_options(&mut self, models: Vec<TuiModelOption>) {
        self.model_options = models.into();
        self.options_version += 1;
    }

    /// `modelOptions`: all models of the catalog.
    pub fn model_options(&self) -> &[TuiModelOption] {
        &self.model_options
    }

    /// `modelOptions` for what keeps the list of one draw.
    pub fn shared_model_options(&self) -> Arc<[TuiModelOption]> {
        Arc::clone(&self.model_options)
    }

    /// `filteredOptions`.
    pub fn filtered_options(&self) -> &[TuiModelOption] {
        &self.filtered_options
    }

    /// `reconcileDraft`: the draft was edited to `value`; the first model is highlighted while it
    /// is a `/model` command, else none is.
    pub fn reconcile_draft(&mut self, value: &str) -> Option<ModelCommandSelectionState> {
        self.selection = reconcile_model_command_selection(value, &self.model_options);
        self.selection
    }

    /// `selectedOption`: the highlighted model when `submitted_value` is a `/model` command.
    pub fn selected_option(&self, submitted_value: &str) -> Option<TuiModelOption> {
        selected_model_option(submitted_value, self.selection, &self.filtered_options)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::{components_record, selection_value};

    fn models(ids: &Value) -> Option<Vec<TuiModelOption>> {
        let known = crate::app_keyboard_helpers::tests::models();
        let one = |id: &Value| known.iter().find(|one| id_of(one) == *id).unwrap().clone();
        Some(ids.as_array()?.iter().map(one).collect())
    }

    #[test]
    fn the_controller_follows_the_recorded_scripts() {
        let rows = components_record("modelCommand");
        assert_eq!(rows.len(), 5);
        for row in rows {
            let initial = models(&row["initial"]).map(|list| TuiSubmitPromptResult {
                model_options: Some(list),
                ..TuiSubmitPromptResult::default()
            });
            let options = models(&row["options"]);
            // The answers come from the script, not from the reader.
            let reader: TuiListModelOptions = Arc::new(|| Err("not asked".to_string()));
            let reader = row["provider"].as_bool().unwrap().then_some(&reader);
            let mut controller = ModelCommandController::new(initial.as_ref(), options.as_deref());
            let mut asks: VecDeque<ModelCatalogQuery> = VecDeque::new();
            let mut draft = String::new();
            asks.extend(controller.update(&draft, reader));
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
                    controller.selection = Some(ModelCommandSelectionState { selected_index });
                }
                if let Some(value) = step["submit"].as_str() {
                    let chosen = controller.selected_option(value);
                    result = chosen.map_or(Value::Null, |one| json!(id_of(&one)));
                }
                if let Some(list) = models(&step["options"]) {
                    controller.set_model_options(list);
                }
                if let Some(list) = models(&step["answer"]) {
                    controller.settle(&asks.pop_front().unwrap(), Ok(list));
                }
                if step["fail"] == json!(true) {
                    controller.settle(&asks.pop_front().unwrap(), Err("no".to_string()));
                }
                asks.extend(controller.update(&draft, reader));
                let filtered: Vec<Value> =
                    controller.filtered_options().iter().map(id_of).collect();
                assert_eq!(
                    json!({
                        "result": result,
                        "filtered": filtered,
                        "selection": selection_value(controller.selection),
                        "waiting": asks.len()
                    }),
                    *state,
                    "{step} of {row}"
                );
            }
        }
    }

    fn id_of(model: &TuiModelOption) -> Value {
        serde_json::to_value(model).unwrap()["ref"]["modelId"].clone()
    }
}
