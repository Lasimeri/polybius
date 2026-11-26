//! Port of `packages/provider/src/effective-model-selection.ts`: the selection that future
//! execution will really use.
//!
//! Differences from the TypeScript: the input object is [`ResolveEffectiveModelSelectionInput`]
//! with borrowed fields and closures as `&dyn Fn`.

use serde::{Deserialize, Serialize};
use zc_json::Maybe;
use zc_shared::model_selection::SelectionIssue;

use crate::account_provider_state::AccountProviderStates;
use crate::config::provider_config::ProviderVisibility;
use crate::registry::{
    ModelSelection, ModelSelectionOptions, ModelSelectionValidation, ProviderRegistryView,
    validate_model_selection_options,
};

pub use zc_shared::model_selection::EffectiveModelSelectionResult;

/// How a provider takes part in selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelSelectionProviderKind {
    /// `"ordinary"`
    #[serde(rename = "ordinary")]
    Ordinary,
    /// `"account-plan"`
    #[serde(rename = "account-plan")]
    AccountPlan,
    /// `"account-offpeak"`
    #[serde(rename = "account-offpeak")]
    AccountOffpeak,
}

/// Classifies a provider id.
pub type ModelSelectionProviderClassifier<'a> = &'a dyn Fn(&str) -> ModelSelectionProviderKind;

/// Maps a retired reasoning level of a selection to its current name.
pub type LegacyReasoningLevelLookup<'a> = &'a dyn Fn(&ModelSelection) -> Option<String>;

/// What [`resolve_effective_model_selection`] reads.
pub struct ResolveEffectiveModelSelectionInput<'a> {
    /// The stored selection.
    pub selection: Option<&'a ModelSelection>,
    /// The registry view.
    pub registry: &'a ProviderRegistryView,
    /// The live account states.
    pub account_states: Option<&'a AccountProviderStates>,
    /// The provider classifier.
    pub classify_provider: ModelSelectionProviderClassifier<'a>,
    /// Maps a retired reasoning level to its current name.
    pub resolve_legacy_reasoning_level: Option<LegacyReasoningLevelLookup<'a>>,
}

fn issue_only(issue: SelectionIssue) -> EffectiveModelSelectionResult {
    EffectiveModelSelectionResult {
        effective_selection: None,
        selection_issue: Some(issue),
    }
}

/// Only resolves the intent of future execution; it never changes the original selection, a
/// persisted record or a request already pinned. Reason: clearing the store on read would turn
/// a temporary failure into a permanent loss, and the account mapping must not degrade into
/// matching a model of the same name across arbitrary suppliers.
pub fn resolve_effective_model_selection(
    input: &ResolveEffectiveModelSelectionInput<'_>,
) -> EffectiveModelSelectionResult {
    let Some(original) = input.selection else {
        return issue_only(SelectionIssue::SelectionMissing);
    };
    let kind = (input.classify_provider)(&original.provider_id);
    let mut provider_id = original.provider_id.clone();
    if kind == ModelSelectionProviderKind::AccountPlan {
        let current: Vec<&String> = input
            .account_states
            .map(|states| {
                states
                    .iter()
                    .filter(|(id, state)| {
                        state.current == Some(true)
                            && (input.classify_provider)(id)
                                == ModelSelectionProviderKind::AccountPlan
                    })
                    .map(|(id, _)| id)
                    .collect()
            })
            .unwrap_or_default();
        let [only] = current.as_slice() else {
            return issue_only(SelectionIssue::AccountConnectionUnavailable);
        };
        provider_id = (*only).clone();
    }
    let provider = input
        .registry
        .providers
        .iter()
        .find(|candidate| candidate.provider_id == provider_id);
    let Some(provider) = provider.filter(|provider| {
        provider.config.complete().visibility != Maybe::Value(ProviderVisibility::Hidden)
            || kind == ModelSelectionProviderKind::AccountOffpeak
    }) else {
        return issue_only(SelectionIssue::ProviderNotFound);
    };
    let Some(model) = provider
        .models
        .iter()
        .find(|candidate| candidate.model_id == original.model_id)
    else {
        return issue_only(SelectionIssue::ModelNotFound);
    };
    let levels = &model.config.complete().option_specs.reasoning_level.values;
    let mut normalized = original.clone();
    let mut validation = validate_model_selection_options(levels, &normalized);
    if matches!(
        validation,
        ModelSelectionValidation::ReasoningLevelNotSupported { .. }
    ) && let Some(resolve_legacy) = input.resolve_legacy_reasoning_level
    {
        let with_provider = ModelSelection {
            provider_id: provider_id.clone(),
            ..original.clone()
        };
        if let Some(reasoning_level) = resolve_legacy(&with_provider) {
            let candidate = ModelSelection {
                options: Some(ModelSelectionOptions {
                    reasoning_level: Some(reasoning_level),
                }),
                ..original.clone()
            };
            let checked = validate_model_selection_options(levels, &candidate);
            if checked.is_ok() {
                normalized = candidate;
                validation = checked;
            }
        }
    }
    let selection = ModelSelection {
        provider_id,
        model_id: original.model_id.clone(),
        options: if validation.is_ok() {
            normalized.options.clone()
        } else {
            None
        },
    };
    let selection_issue = match validation {
        ModelSelectionValidation::ReasoningLevelMissing { .. } => {
            Some(SelectionIssue::ReasoningLevelMissing)
        }
        ModelSelectionValidation::ReasoningLevelNotSupported { .. } => {
            Some(SelectionIssue::ReasoningLevelNotSupported)
        }
        _ => None,
    };
    EffectiveModelSelectionResult {
        effective_selection: Some(selection),
        selection_issue,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordinary(_: &str) -> ModelSelectionProviderKind {
        ModelSelectionProviderKind::Ordinary
    }

    fn account_plan(_: &str) -> ModelSelectionProviderKind {
        ModelSelectionProviderKind::AccountPlan
    }

    fn empty_view() -> ProviderRegistryView {
        ProviderRegistryView {
            revision: 0,
            providers: Vec::new(),
        }
    }

    #[test]
    fn missing_selection_and_unknown_provider_are_issues() {
        let view = empty_view();
        let missing = resolve_effective_model_selection(&ResolveEffectiveModelSelectionInput {
            selection: None,
            registry: &view,
            account_states: None,
            classify_provider: &ordinary,
            resolve_legacy_reasoning_level: None,
        });
        assert_eq!(
            missing.selection_issue,
            Some(SelectionIssue::SelectionMissing)
        );
        let selection = ModelSelection {
            provider_id: "p".to_string(),
            model_id: "m".to_string(),
            options: None,
        };
        let unknown = resolve_effective_model_selection(&ResolveEffectiveModelSelectionInput {
            selection: Some(&selection),
            registry: &view,
            account_states: None,
            classify_provider: &ordinary,
            resolve_legacy_reasoning_level: None,
        });
        assert_eq!(
            unknown.selection_issue,
            Some(SelectionIssue::ProviderNotFound)
        );
        let no_account = resolve_effective_model_selection(&ResolveEffectiveModelSelectionInput {
            selection: Some(&selection),
            registry: &view,
            account_states: None,
            classify_provider: &account_plan,
            resolve_legacy_reasoning_level: None,
        });
        assert_eq!(
            no_account.selection_issue,
            Some(SelectionIssue::AccountConnectionUnavailable)
        );
    }
}
