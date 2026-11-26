//! Port of `packages/provider/src/registry.ts`: the registry of executable providers and the
//! validation of a model selection against it.
//!
//! Differences from the TypeScript:
//! - The registry is shared between threads: its view and indexes live behind one mutex that is
//!   never held while listeners run; readers get owned copies (`Arc` for the view).
//! - The constructor and `replace` return `Result` (duplicate provider or model ids throw in
//!   TypeScript). `replace` checks the new providers before committing anything, where the
//!   TypeScript would already have swapped the view when its index rebuild throws.
//! - `validateModelSelectionOptions` takes the published reasoning levels of the model
//!   (`model.config.optionSpecs.reasoningLevel.values`), which is all the TypeScript reads.
//! - `ModelSelectionValidation` is an enum; [`ModelSelectionValidation::to_json`] writes the
//!   TypeScript object.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};

use crate::config::schema_validation::ProviderConfigError;
use crate::resolver::{Provider, ProviderModel};
use crate::sources::{Listeners, Subscription};

pub use zc_shared::model_selection::ModelSelection;

/// The options of a selection (`NonNullable<ModelSelection["options"]>`).
pub type ModelSelectionOptions = zc_shared::model_selection::ModelSelectionOptions;

/// The outcome of validating a selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelSelectionValidation {
    /// `{ ok: true }`.
    Ok,
    /// `code: "provider-not-found"`.
    ProviderNotFound {
        /// The provider.
        provider_id: String,
    },
    /// `code: "model-not-found"`.
    ModelNotFound {
        /// The provider.
        provider_id: String,
        /// The model.
        model_id: String,
    },
    /// `code: "reasoning-level-missing"`.
    ReasoningLevelMissing {
        /// The provider.
        provider_id: String,
        /// The model.
        model_id: String,
    },
    /// `code: "reasoning-level-not-supported"`.
    ReasoningLevelNotSupported {
        /// The provider.
        provider_id: String,
        /// The model.
        model_id: String,
        /// The requested level.
        reasoning_level: String,
        /// The levels the model publishes.
        supported_levels: Vec<String>,
    },
}

impl ModelSelectionValidation {
    /// `ok`.
    pub fn is_ok(&self) -> bool {
        matches!(self, ModelSelectionValidation::Ok)
    }

    /// `code`, absent for `Ok`.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            ModelSelectionValidation::Ok => None,
            ModelSelectionValidation::ProviderNotFound { .. } => Some("provider-not-found"),
            ModelSelectionValidation::ModelNotFound { .. } => Some("model-not-found"),
            ModelSelectionValidation::ReasoningLevelMissing { .. } => {
                Some("reasoning-level-missing")
            }
            ModelSelectionValidation::ReasoningLevelNotSupported { .. } => {
                Some("reasoning-level-not-supported")
            }
        }
    }

    /// The TypeScript object (`ok`, `code`, `providerId`, `modelId`, ... in that order).
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("ok".to_string(), Value::Bool(self.is_ok()));
        if let Some(code) = self.code() {
            map.insert("code".to_string(), Value::String(code.to_string()));
        }
        let text = |value: &str| Value::String(value.to_string());
        match self {
            ModelSelectionValidation::Ok => {}
            ModelSelectionValidation::ProviderNotFound { provider_id } => {
                map.insert("providerId".to_string(), text(provider_id));
            }
            ModelSelectionValidation::ModelNotFound {
                provider_id,
                model_id,
            }
            | ModelSelectionValidation::ReasoningLevelMissing {
                provider_id,
                model_id,
            } => {
                map.insert("providerId".to_string(), text(provider_id));
                map.insert("modelId".to_string(), text(model_id));
            }
            ModelSelectionValidation::ReasoningLevelNotSupported {
                provider_id,
                model_id,
                reasoning_level,
                supported_levels,
            } => {
                map.insert("providerId".to_string(), text(provider_id));
                map.insert("modelId".to_string(), text(model_id));
                map.insert("reasoningLevel".to_string(), text(reasoning_level));
                map.insert(
                    "supportedLevels".to_string(),
                    Value::Array(supported_levels.iter().map(|level| text(level)).collect()),
                );
            }
        }
        Value::Object(map)
    }
}

/// One published state of the registry.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRegistryView {
    /// Increases with every replacement.
    pub revision: i64,
    /// The providers in order.
    pub providers: Vec<Provider>,
}

/// The event of a replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRegistryChangedEvent {
    /// The new revision.
    pub revision: i64,
    /// Why the registry changed.
    pub reason: String,
}

struct RegistryState {
    view: Arc<ProviderRegistryView>,
    provider_by_id: HashMap<String, usize>,
    model_by_provider_id: HashMap<String, HashMap<String, usize>>,
}

/// The registry of executable providers.
pub struct ProviderRegistry {
    state: Mutex<RegistryState>,
    listeners: Listeners<ProviderRegistryChangedEvent>,
}

impl ProviderRegistry {
    /// A registry at revision 0.
    pub fn new(providers: Vec<Provider>) -> Result<Self, ProviderConfigError> {
        let view = Arc::new(ProviderRegistryView {
            revision: 0,
            providers,
        });
        let (provider_by_id, model_by_provider_id) = build_indexes(&view)?;
        Ok(ProviderRegistry {
            state: Mutex::new(RegistryState {
                view,
                provider_by_id,
                model_by_provider_id,
            }),
            listeners: Listeners::new(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, RegistryState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The current view.
    pub fn get_view(&self) -> Arc<ProviderRegistryView> {
        self.lock().view.clone()
    }

    /// The providers of the current view.
    pub fn list_providers(&self) -> Vec<Provider> {
        self.lock().view.providers.clone()
    }

    /// The provider of `provider_id`.
    pub fn get_provider(&self, provider_id: &str) -> Option<Provider> {
        let state = self.lock();
        state
            .provider_by_id
            .get(provider_id)
            .map(|&index| state.view.providers[index].clone())
    }

    /// The model of `provider_id` / `model_id`.
    pub fn get_model(&self, provider_id: &str, model_id: &str) -> Option<ProviderModel> {
        let state = self.lock();
        let provider_index = *state.provider_by_id.get(provider_id)?;
        let model_index = *state.model_by_provider_id.get(provider_id)?.get(model_id)?;
        Some(state.view.providers[provider_index].models[model_index].clone())
    }

    /// Checks a selection against the registry.
    pub fn validate_selection(&self, selection: &ModelSelection) -> ModelSelectionValidation {
        let known_provider = self
            .lock()
            .provider_by_id
            .contains_key(&selection.provider_id);
        if !known_provider {
            return ModelSelectionValidation::ProviderNotFound {
                provider_id: selection.provider_id.clone(),
            };
        }
        let Some(model) = self.get_model(&selection.provider_id, &selection.model_id) else {
            return ModelSelectionValidation::ModelNotFound {
                provider_id: selection.provider_id.clone(),
                model_id: selection.model_id.clone(),
            };
        };
        validate_model_selection_options(
            &model.config.complete().option_specs.reasoning_level.values,
            selection,
        )
    }

    /// Publishes new providers at the next revision.
    pub fn replace(
        &self,
        providers: Vec<Provider>,
        reason: &str,
    ) -> Result<(), ProviderConfigError> {
        let event = {
            let mut state = self.lock();
            let view = Arc::new(ProviderRegistryView {
                revision: state.view.revision + 1,
                providers,
            });
            let (provider_by_id, model_by_provider_id) = build_indexes(&view)?;
            let event = ProviderRegistryChangedEvent {
                revision: view.revision,
                reason: reason.to_string(),
            };
            *state = RegistryState {
                view,
                provider_by_id,
                model_by_provider_id,
            };
            event
        };
        self.listeners.emit(&event);
        Ok(())
    }

    /// Calls `listener` after every replacement.
    pub fn on_did_change(
        &self,
        listener: Arc<dyn Fn(&ProviderRegistryChangedEvent) + Send + Sync>,
    ) -> Subscription {
        self.listeners.add(listener)
    }
}

type Indexes = (
    HashMap<String, usize>,
    HashMap<String, HashMap<String, usize>>,
);

fn build_indexes(view: &ProviderRegistryView) -> Result<Indexes, ProviderConfigError> {
    let mut provider_by_id: HashMap<String, usize> = HashMap::new();
    let mut model_by_provider_id: HashMap<String, HashMap<String, usize>> = HashMap::new();
    for (index, provider) in view.providers.iter().enumerate() {
        if provider_by_id.contains_key(&provider.provider_id) {
            return Err(ProviderConfigError::Failed(format!(
                "Registry 中存在重复 Provider: {}",
                provider.provider_id
            )));
        }
        provider_by_id.insert(provider.provider_id.clone(), index);
        let mut models: HashMap<String, usize> = HashMap::new();
        for (model_index, model) in provider.models.iter().enumerate() {
            if models.contains_key(&model.model_id) {
                return Err(ProviderConfigError::Failed(format!(
                    "Registry 中存在重复 Model: {}/{}",
                    provider.provider_id, model.model_id
                )));
            }
            models.insert(model.model_id.clone(), model_index);
        }
        model_by_provider_id.insert(provider.provider_id.clone(), models);
    }
    Ok((provider_by_id, model_by_provider_id))
}

/// The registry and the default selection initialization share one generic model option check;
/// it only depends on the option facts published to the renderer, so the UI keeps no second
/// level check and builds no domain class.
pub fn validate_model_selection_options(
    reasoning_level_values: &[String],
    selection: &ModelSelection,
) -> ModelSelectionValidation {
    let reasoning_level = selection
        .options
        .as_ref()
        .and_then(|options| options.reasoning_level.as_ref());
    let Some(reasoning_level) = reasoning_level else {
        return ModelSelectionValidation::ReasoningLevelMissing {
            provider_id: selection.provider_id.clone(),
            model_id: selection.model_id.clone(),
        };
    };
    if !reasoning_level_values.contains(reasoning_level) {
        return ModelSelectionValidation::ReasoningLevelNotSupported {
            provider_id: selection.provider_id.clone(),
            model_id: selection.model_id.clone(),
            reasoning_level: reasoning_level.clone(),
            supported_levels: reasoning_level_values.to_vec(),
        };
    }
    ModelSelectionValidation::Ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn selection(level: Option<&str>) -> ModelSelection {
        ModelSelection {
            provider_id: "p".to_string(),
            model_id: "m".to_string(),
            options: level.map(|level| ModelSelectionOptions {
                reasoning_level: Some(level.to_string()),
            }),
        }
    }

    #[test]
    fn option_validation_requires_a_published_level() {
        let levels = ["low".to_string(), "high".to_string()];
        assert!(validate_model_selection_options(&levels, &selection(Some("high"))).is_ok());
        assert_eq!(
            validate_model_selection_options(&levels, &selection(None)).to_json(),
            json!({"ok": false, "code": "reasoning-level-missing", "providerId": "p", "modelId": "m"})
        );
        assert_eq!(
            serde_json::to_string(
                &validate_model_selection_options(&levels, &selection(Some("max"))).to_json()
            )
            .expect("validation encodes"),
            r#"{"ok":false,"code":"reasoning-level-not-supported","providerId":"p","modelId":"m","reasoningLevel":"max","supportedLevels":["low","high"]}"#
        );
    }

    #[test]
    fn empty_registry_reports_unknown_providers_and_counts_revisions() {
        let registry = ProviderRegistry::new(Vec::new()).expect("an empty registry builds");
        assert_eq!(
            registry.validate_selection(&selection(Some("high"))),
            ModelSelectionValidation::ProviderNotFound {
                provider_id: "p".to_string()
            }
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let _subscription =
            registry.on_did_change(Arc::new(move |event: &ProviderRegistryChangedEvent| {
                sink.lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push((event.revision, event.reason.clone()));
            }));
        registry
            .replace(Vec::new(), "reload")
            .expect("an empty replacement succeeds");
        assert_eq!(registry.get_view().revision, 1);
        assert_eq!(
            *seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner()),
            [(1, "reload".to_string())]
        );
    }
}
