//! Port of `packages/provider/src/model-selection-config.ts`: the initial model selection of a
//! new draft and the normalization of a selection about to be submitted.
//!
//! Differences from the TypeScript: the structural `ModelSelectionCompletionView` (provider ids,
//! model ids and published reasoning levels) is the [`ModelSelectionCompletionView`] trait,
//! implemented for the registry view; `InitialModelSelectionResolution` is an enum.

use zc_json::Maybe;

use crate::config::provider_config::ProviderVisibility;
use crate::registry::{
    ModelSelection, ModelSelectionOptions, ProviderRegistryView, validate_model_selection_options,
};

/// Where the initial selection came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InitialModelSelectionResolution {
    /// `source: "configured-default"`.
    ConfiguredDefault {
        /// The selection.
        selection: ModelSelection,
    },
    /// `source: "registry-fallback"`.
    RegistryFallback {
        /// The selection.
        selection: ModelSelection,
    },
    /// `source: "none"`.
    None,
}

impl InitialModelSelectionResolution {
    /// `source`.
    pub fn source(&self) -> &'static str {
        match self {
            InitialModelSelectionResolution::ConfiguredDefault { .. } => "configured-default",
            InitialModelSelectionResolution::RegistryFallback { .. } => "registry-fallback",
            InitialModelSelectionResolution::None => "none",
        }
    }

    /// The selection, when there is one.
    pub fn selection(&self) -> Option<&ModelSelection> {
        match self {
            InitialModelSelectionResolution::ConfiguredDefault { selection }
            | InitialModelSelectionResolution::RegistryFallback { selection } => Some(selection),
            InitialModelSelectionResolution::None => None,
        }
    }
}

/// The facts selection completion reads: the reasoning levels each model publishes.
pub trait ModelSelectionCompletionView {
    /// The published reasoning levels of a model, `None` when the model is unknown.
    fn reasoning_levels(&self, provider_id: &str, model_id: &str) -> Option<Vec<String>>;
}

impl ModelSelectionCompletionView for ProviderRegistryView {
    fn reasoning_levels(&self, provider_id: &str, model_id: &str) -> Option<Vec<String>> {
        self.providers
            .iter()
            .find(|provider| provider.provider_id == provider_id)?
            .models
            .iter()
            .find(|model| model.model_id == model_id)
            .map(|model| {
                model
                    .config
                    .complete()
                    .option_specs
                    .reasoning_level
                    .values
                    .clone()
            })
    }
}

/// What [`resolve_initial_model_selection`] reads.
pub struct ResolveInitialModelSelectionInput<'a> {
    /// The configured default selection.
    pub configured_default: Option<&'a ModelSelection>,
    /// The registry view.
    pub registry: &'a ProviderRegistryView,
}

/// The initial recommendation of the host.
pub fn resolve_initial_model_selection(
    input: &ResolveInitialModelSelectionInput<'_>,
) -> InitialModelSelectionResolution {
    // Only the host's initial recommendation is built here; an existing session intent is not
    // resolved. A stale default is a disposable preference and the registry order keeps
    // recommending; the rule that leaves a historical selection empty must not be applied to
    // initializing a new draft.
    if let Some(configured) = input.configured_default
        && is_selectable(input.registry, configured)
    {
        return InitialModelSelectionResolution::ConfiguredDefault {
            selection: configured.clone(),
        };
    }

    // Only for the host's initial recommendation of a brand-new draft; an unbound historical
    // state must never enter this branch.
    for provider in &input.registry.providers {
        if provider.config.complete().visibility == Maybe::Value(ProviderVisibility::Hidden) {
            continue;
        }
        for model in &provider.models {
            let candidate = ModelSelection {
                provider_id: provider.provider_id.clone(),
                model_id: model.model_id.clone(),
                options: None,
            };
            if let Some(selection) = complete_new_model_selection(input.registry, &candidate) {
                return InitialModelSelectionResolution::RegistryFallback { selection };
            }
        }
    }
    InitialModelSelectionResolution::None
}

/// Builds the highest level only when the user actively picks a model or a fresh
/// initialization runs; never for restoring or re-resolving an existing selection.
pub fn complete_new_model_selection(
    registry: &dyn ModelSelectionCompletionView,
    selection: &ModelSelection,
) -> Option<ModelSelection> {
    let reasoning_level = registry
        .reasoning_levels(&selection.provider_id, &selection.model_id)?
        .last()
        .filter(|level| !level.is_empty())?
        .clone();
    Some(ModelSelection {
        provider_id: selection.provider_id.clone(),
        model_id: selection.model_id.clone(),
        options: Some(ModelSelectionOptions {
            reasoning_level: Some(reasoning_level),
        }),
    })
}

/// Normalizes a selection about to be submitted.
///
/// When the level of an existing selection is missing or stale only the model identity is
/// kept until the user picks a level; actively picking a model goes through completion. Every
/// execution entry must check afterwards that the selection is complete and never fill a level
/// silently.
pub fn normalize_model_selection(
    registry: &dyn ModelSelectionCompletionView,
    selection: &ModelSelection,
) -> Option<ModelSelection> {
    let values = registry.reasoning_levels(&selection.provider_id, &selection.model_id)?;
    let reasoning_level = selection
        .options
        .as_ref()
        .and_then(|options| options.reasoning_level.as_ref());
    if reasoning_level.is_some_and(|level| values.contains(level)) {
        return Some(selection.clone());
    }
    Some(ModelSelection {
        provider_id: selection.provider_id.clone(),
        model_id: selection.model_id.clone(),
        options: None,
    })
}

fn is_selectable(registry: &ProviderRegistryView, selection: &ModelSelection) -> bool {
    let provider = registry
        .providers
        .iter()
        .find(|candidate| candidate.provider_id == selection.provider_id);
    if provider.is_some_and(|provider| {
        provider.config.complete().visibility == Maybe::Value(ProviderVisibility::Hidden)
    }) {
        return false;
    }
    let Some(model) = provider.and_then(|provider| {
        provider
            .models
            .iter()
            .find(|candidate| candidate.model_id == selection.model_id)
    }) else {
        return false;
    };
    validate_model_selection_options(
        &model.config.complete().option_specs.reasoning_level.values,
        selection,
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Levels;

    impl ModelSelectionCompletionView for Levels {
        fn reasoning_levels(&self, provider_id: &str, model_id: &str) -> Option<Vec<String>> {
            (provider_id == "p" && model_id == "m")
                .then(|| vec!["low".to_string(), "high".to_string()])
        }
    }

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
    fn completion_picks_the_highest_level() {
        assert_eq!(
            complete_new_model_selection(&Levels, &selection(None)),
            Some(selection(Some("high")))
        );
    }

    #[test]
    fn normalization_drops_a_stale_level_and_keeps_a_valid_one() {
        assert_eq!(
            normalize_model_selection(&Levels, &selection(Some("max"))),
            Some(selection(None))
        );
        assert_eq!(
            normalize_model_selection(&Levels, &selection(Some("low"))),
            Some(selection(Some("low")))
        );
        let unknown = ModelSelection {
            model_id: "x".to_string(),
            ..selection(None)
        };
        assert_eq!(normalize_model_selection(&Levels, &unknown), None);
    }

    #[test]
    fn empty_registry_has_no_initial_selection() {
        let view = ProviderRegistryView {
            revision: 0,
            providers: Vec::new(),
        };
        let resolution = resolve_initial_model_selection(&ResolveInitialModelSelectionInput {
            configured_default: Some(&selection(Some("high"))),
            registry: &view,
        });
        assert_eq!(resolution, InitialModelSelectionResolution::None);
        assert_eq!(resolution.source(), "none");
    }
}
