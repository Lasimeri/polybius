//! Port of `apps/zcode-cli/packages/bootstrap/src/app/model-catalog-port.ts` (87 lines): the
//! host's side of the model catalog, from the provider registry to what the tools may see.
//!
//! The contract is in zc-contracts, interfaces/model_catalog_port.rs. It exists for one reason:
//! the `subagent_model` of `CreateWorkflow` and `AmendWorkflow` turns the model name a user wrote
//! into the choice of the subagents of a workflow run, and the core does not see the registry. This
//! file hands over the fact which models there are; the resolution stays a pure function of the
//! core.
//!
//! It is one of TWO faces of one registry. `listRegistryBackedModels`
//! (provider-registry-selection.ts) makes the options of the graphical picker, this file the narrow
//! entries of the tools. They share no projection on purpose: a change for the picker must not
//! silently change how a model is resolved. What they share is the rule of the default level.
//!
//! A MODEL WITHOUT LEVELS OR WITHOUT A CONTEXT WINDOW: the original's code fails on a missing level
//! specification and leaves the window out, but no such model gets into its registry
//! (`createRegistryModelConfig` refuses it: lanes/t23/model_catalog_gate_probe.out, 7 of 8 rows).
//! Here `RegistryModelConfig` proves the same by its type, so neither case can be written.
//!
//! Rows: lanes/t23/app_config_probe.out, kind `catalog`.

use std::sync::Arc;

use zc_contracts::interfaces::model_catalog_port::{ModelCatalogEntry, ModelCatalogPort};
use zc_contracts::model::model::ModelSelection;
use zc_json::number::is_js_whitespace;

use super::provider_registry_model_runtime::ProviderRegistryModelSource;

/// `ModelCatalogPortDeps`.
pub struct ModelCatalogPortDeps {
    /// The registry of the process, the whole object: never a view taken once.
    pub registry: Arc<dyn ProviderRegistryModelSource>,
    /// The CURRENT choice of the session. A function for the same reason: `current` is a fact of
    /// the moment of the listing, and the user can change the model between two tool calls.
    pub current_selection: Arc<dyn Fn() -> Option<ModelSelection> + Send + Sync>,
}

struct RegistryModelCatalog(ModelCatalogPortDeps);

/// `createModelCatalogPort(deps)`.
///
/// `list_models` reads the view of the registry at EVERY call. A catalog frozen at construction
/// would let `subagent_model` pick a model that has been deleted since, and the failure would only
/// come when the subagent first speaks, long after the user confirmed. The view is an object in
/// memory: reading it again is no input or output.
pub fn create_model_catalog_port(deps: ModelCatalogPortDeps) -> Arc<dyn ModelCatalogPort> {
    Arc::new(RegistryModelCatalog(deps))
}

impl ModelCatalogPort for RegistryModelCatalog {
    fn list_models(&self) -> Vec<ModelCatalogEntry> {
        let view = self.0.registry.get_view();
        let current = (self.0.current_selection)();
        let mut entries = Vec::new();
        for provider in &view.providers {
            // Absent, `null`, empty and blank are ONE answer, no label: an empty text would be
            // printed as it is, and the reader wants to fall back to the provider's id.
            let provider_label = provider
                .provider_name
                .value_ref()
                .map(|name| name.trim_matches(is_js_whitespace))
                .filter(|name| !name.is_empty());
            for model in &provider.models {
                let config = model.config.complete();
                let reasoning_levels = config.option_specs.reasoning_level.values.clone();
                entries.push(ModelCatalogEntry {
                    provider_id: provider.provider_id.clone(),
                    model_id: model.model_id.clone(),
                    provider_label: provider_label.map(ToString::to_string),
                    // The last level, the same rule as the default of the picker.
                    default_reasoning_level: reasoning_levels.last().cloned(),
                    reasoning_levels,
                    context_window: i64::try_from(config.properties.context_window).ok(),
                    // The two ids are the identity; the options are no part of it.
                    current: current.as_ref().is_some_and(|current| {
                        current.provider_id == provider.provider_id
                            && current.model_id == model.model_id
                    }),
                    // Always absent: the registry has no source for this fact, and every model of
                    // its view is valid by construction.
                    disabled_reason: None,
                });
            }
        }
        entries
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};
    use zc_json::Maybe;
    use zc_provider::config::schema::parse_model_config;
    use zc_provider::registry::{ModelSelectionValidation, ProviderRegistryView};
    use zc_provider::resolver::{
        Provider, ProviderModel, RegistryModelConfig, create_registry_model_config,
    };
    use zc_provider::sources::Subscription;

    use super::*;
    use crate::app::app_config_options::tests::rows;
    use crate::app::runtime_config::tests::options;

    fn gate_rows() -> Vec<Value> {
        include_str!("../../../../lanes/t23/model_catalog_gate_probe.out")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a JSON row"))
            .collect()
    }

    #[test]
    fn a_model_that_is_not_whole_gets_into_no_registry() {
        let rows = gate_rows();
        assert_eq!(rows.len(), 8);
        for row in rows {
            let gate = match parse_model_config(&row["config"]) {
                Err(_) => json!({ "unreadable": "ZodError" }),
                Ok(config) => match create_registry_model_config(&config, None) {
                    Ok(_) => json!({ "ok": true }),
                    Err(issues) => {
                        let issues = issues.iter().map(|issue| {
                            json!({ "code": issue.code, "path": issue.path, "message": issue.message })
                        });
                        json!({ "issues": issues.collect::<Vec<_>>() })
                    }
                },
            };
            assert_eq!(gate, row["gate"], "{}", row["case"]);
        }
    }

    /// A registry whose view the test replaces.
    struct Changing(Mutex<Arc<ProviderRegistryView>>);

    impl ProviderRegistryModelSource for Changing {
        fn get_view(&self) -> Arc<ProviderRegistryView> {
            self.0.lock().expect("the view").clone()
        }
        fn get_provider(&self, _provider_id: &str) -> Option<Provider> {
            unreachable!("the catalog reads the view")
        }
        fn get_model(&self, _provider_id: &str, _model_id: &str) -> Option<ProviderModel> {
            unreachable!("the catalog reads the view")
        }
        fn validate_selection(&self, _selection: &ModelSelection) -> ModelSelectionValidation {
            unreachable!("the catalog reads the view")
        }
        fn on_did_change(&self, _listener: Arc<dyn Fn() + Send + Sync>) -> Subscription {
            unreachable!("the catalog reads the view")
        }
    }

    /// The probe's views hold models that no registry takes. They become whole here, and the
    /// recorded answer changes with them: one level `x` for none, a window of 1 for none.
    fn make_whole(call: &mut Value) {
        for provider in call["view"].as_array_mut().expect("providers") {
            for model in provider["models"].as_array_mut().expect("models") {
                let values = &mut model["config"]["optionSpecs"]["reasoningLevel"]["values"];
                if values == &json!([]) {
                    *values = json!(["x"]);
                }
                let window = &mut model["config"]["properties"]["contextWindow"];
                if window.is_null() {
                    *window = json!(1);
                }
            }
        }
        for entry in call["answer"].as_array_mut().expect("entries") {
            if entry["reasoningLevels"] == json!([]) {
                entry["reasoningLevels"] = json!(["x"]);
                entry["defaultReasoningLevel"] = json!("x");
            }
            if entry.get("contextWindow").is_none() {
                entry["contextWindow"] = json!(1);
            }
        }
    }

    fn model_config(given: &Value) -> RegistryModelConfig {
        let mut config = gate_rows()[0]["config"].clone();
        config["optionSpecs"]["reasoningLevel"]["values"] =
            given["optionSpecs"]["reasoningLevel"]["values"].clone();
        config["properties"]["contextWindow"] = given["properties"]["contextWindow"].clone();
        let config = parse_model_config(&config).expect("a model configuration");
        create_registry_model_config(&config, None).expect("a whole one")
    }

    fn view_of(call: &Value) -> Arc<ProviderRegistryView> {
        let some_provider = options(true).provider_registry.get_view().providers[0].clone();
        let providers = call["view"].as_array().expect("providers").iter();
        let providers = providers.map(|given| Provider {
            provider_id: given["providerId"].as_str().expect("an id").to_string(),
            provider_name: match given.get("providerName") {
                None => Maybe::Absent,
                Some(name) => name
                    .as_str()
                    .map_or(Maybe::Null, |name| Maybe::Value(name.into())),
            },
            models: given["models"]
                .as_array()
                .expect("models")
                .iter()
                .map(|model| ProviderModel {
                    model_id: model["modelId"].as_str().expect("an id").to_string(),
                    config: model_config(&model["config"]),
                })
                .collect(),
            ..some_provider.clone()
        });
        Arc::new(ProviderRegistryView {
            revision: 1,
            providers: providers.collect(),
        })
    }

    /// The keys are compared by their values: the type of the contract has an order of its own.
    #[test]
    fn the_catalog_equals_the_original_at_every_call() {
        for row in rows("catalog", 7) {
            let empty = view_of(&json!({ "view": [] }));
            let registry = Arc::new(Changing(Mutex::new(empty)));
            let selected = Arc::new(Mutex::new(None::<ModelSelection>));
            let selection = selected.clone();
            let port = create_model_catalog_port(ModelCatalogPortDeps {
                registry: registry.clone(),
                current_selection: Arc::new(move || selection.lock().expect("a choice").clone()),
            });
            for call in row["calls"].as_array().expect("calls") {
                let mut call = call.clone();
                make_whole(&mut call);
                *registry.0.lock().expect("the view") = view_of(&call);
                *selected.lock().expect("a choice") = call
                    .get("current")
                    .map(|current| serde_json::from_value(current.clone()).expect("a choice"));
                assert_eq!(json!(port.list_models()), call["answer"], "{}", row["case"]);
            }
        }
    }
}
