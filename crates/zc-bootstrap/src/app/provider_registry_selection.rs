//! Port of `apps/zcode-cli/packages/bootstrap/src/app/provider-registry-selection.ts` (203
//! lines): model selection against the process provider registry.
//!
//! Differences from the TypeScript: the inline options object `{ allowMissingReasoning }` is an
//! `Option<bool>` parameter; `String.prototype.trim` is [`js_trim`] (the JavaScript whitespace
//! set, which includes U+FEFF).

use zc_contracts::model::index::{ModelErrorCode, ModelProtocolError};
use zc_core::runtime::types::RuntimeError;
use zc_provider::model_selection_config::normalize_model_selection;
use zc_provider::registry::{ModelSelection, ModelSelectionOptions, ModelSelectionValidation};
use zc_provider::resolver::{Provider, ProviderModel};
use zc_shared::zcode_protocol::index::{
    ZCodeModelFormatProperties, ZCodeModelOption, ZCodeModelReasoningOptions,
    ZCodeThoughtLevelOption,
};

use super::provider_registry_model_runtime::ProviderRegistryModelSource;

/// A selection the registry owns, with its provider and model (`ResolvedRegistrySelection`).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedRegistrySelection {
    /// The provider.
    pub provider: Provider,
    /// The model.
    pub model: ProviderModel,
    /// The selection.
    pub selection: ModelSelection,
}

/// The registry is the formal candidate source of model selection. A provider carried
/// temporarily by the current turn is execution input and does not enter the selection list.
pub fn list_registry_backed_models(
    registry: &dyn ProviderRegistryModelSource,
) -> Vec<ZCodeModelOption> {
    let view = registry.get_view();
    view.providers
        .iter()
        .flat_map(|provider| {
            provider
                .models
                .iter()
                .map(move |model| to_model_option(provider, model))
        })
        .collect()
}

/// `getRegistryBackedModel`.
pub fn get_registry_backed_model(
    registry: &dyn ProviderRegistryModelSource,
    selection: &ModelSelection,
) -> Option<ZCodeModelOption> {
    let provider = registry.get_provider(&selection.provider_id);
    let model = registry.get_model(&selection.provider_id, &selection.model_id);
    match (provider, model) {
        (Some(provider), Some(model)) => Some(to_model_option(&provider, &model)),
        _ => None,
    }
}

/// Fills the lowest reasoning level for auxiliary calls such as connectivity checks. The
/// factory accepts only a complete execution selection, so this happens before the model is
/// created, never bound afterwards.
pub fn complete_auxiliary_registry_model_selection(
    registry: &dyn ProviderRegistryModelSource,
    selection: &ModelSelection,
) -> ModelSelection {
    let model = registry.get_model(&selection.provider_id, &selection.model_id);
    let reasoning_level = model.and_then(|model| {
        model
            .config
            .complete()
            .option_specs
            .reasoning_level
            .values
            .first()
            .cloned()
    });
    let Some(reasoning_level) = reasoning_level.filter(|level| !level.is_empty()) else {
        return selection.clone();
    };
    ModelSelection {
        provider_id: selection.provider_id.clone(),
        model_id: selection.model_id.clone(),
        options: Some(ModelSelectionOptions {
            reasoning_level: Some(reasoning_level),
        }),
    }
}

/// `resolveRegistryOwnedSelection`.
pub fn resolve_registry_owned_selection(
    registry: &dyn ProviderRegistryModelSource,
    requested: &str,
    configured_default: Option<&ModelSelection>,
    allow_missing_reasoning: Option<bool>,
) -> Result<Option<ResolvedRegistrySelection>, RuntimeError> {
    let parsed = parse_requested_model_selection(requested, configured_default);
    let selection = match parsed {
        Some(parsed) if js_trim(requested) != "main" => {
            normalize_model_selection(registry.get_view().as_ref(), &parsed)
        }
        other => other,
    };
    match selection {
        Some(selection) => {
            resolve_registry_owned_model_selection(registry, &selection, allow_missing_reasoning)
        }
        None => Ok(None),
    }
}

fn parse_requested_model_selection(
    requested: &str,
    configured_default: Option<&ModelSelection>,
) -> Option<ModelSelection> {
    let normalized = js_trim(requested);
    if normalized == "main" {
        return configured_default.cloned();
    }
    parse_provider_qualified_model_selection(normalized)
}

/// `parseProviderQualifiedModelSelection`: `provider/model`.
pub fn parse_provider_qualified_model_selection(requested: &str) -> Option<ModelSelection> {
    let normalized = js_trim(requested);
    let separator = normalized.find('/')?;
    if separator == 0 || separator == normalized.len() - 1 {
        return None;
    }
    let provider_id = js_trim(&normalized[..separator]);
    let model_id = js_trim(&normalized[separator + 1..]);
    if provider_id.is_empty() || model_id.is_empty() {
        return None;
    }
    Some(ModelSelection {
        provider_id: provider_id.to_string(),
        model_id: model_id.to_string(),
        options: None,
    })
}

/// Resolves a selection of a provider the registry owns.
///
/// `Ok(None)` means the process registry does not own the provider. When the registry owns
/// the provider, a missing model is an error; callers must not fall back to a turn overlay or a
/// temporary provider snapshot.
pub fn resolve_registry_owned_model_selection(
    registry: &dyn ProviderRegistryModelSource,
    selection: &ModelSelection,
    allow_missing_reasoning: Option<bool>,
) -> Result<Option<ResolvedRegistrySelection>, RuntimeError> {
    let validation = registry.validate_selection(selection);
    if !validation.is_ok() {
        if matches!(
            validation,
            ModelSelectionValidation::ProviderNotFound { .. }
        ) {
            return Ok(None);
        }
        if matches!(
            validation,
            ModelSelectionValidation::ReasoningLevelMissing { .. }
        ) && allow_missing_reasoning == Some(true)
        {
            return Ok(resolve_registry_model_selection(registry, selection));
        }
        return Err(create_registry_selection_protocol_error(&validation).into());
    }
    match resolve_registry_model_selection(registry, selection) {
        Some(resolved) => Ok(Some(resolved)),
        None => Err(RuntimeError::new(
            "Registry Selection \u{6821}\u{9a8c}\u{4e0e}\u{7d22}\u{5f15}\u{7ed3}\u{679c}\
             \u{4e0d}\u{4e00}\u{81f4}",
        )),
    }
}

/// The only mapping from a failed registry selection validation to a stable model protocol
/// error. `validation` is never `Ok` (the TypeScript excludes it by type); an `Ok` maps to the
/// invalid-request code with an empty message.
pub fn create_registry_selection_protocol_error(
    validation: &ModelSelectionValidation,
) -> ModelProtocolError {
    match validation {
        ModelSelectionValidation::ProviderNotFound { provider_id } => ModelProtocolError::new(
            ModelErrorCode::ProviderNotFound,
            format!("Provider Registry \u{4e2d}\u{4e0d}\u{5b58}\u{5728} Provider: {provider_id}"),
            None,
        ),
        ModelSelectionValidation::ModelNotFound {
            provider_id,
            model_id,
        } => ModelProtocolError::new(
            ModelErrorCode::ModelNotFound,
            format!(
                "Provider Registry \u{4e2d}\u{4e0d}\u{5b58}\u{5728} Model: {provider_id}/{model_id}"
            ),
            None,
        ),
        ModelSelectionValidation::ReasoningLevelMissing {
            provider_id,
            model_id,
        } => ModelProtocolError::new(
            ModelErrorCode::InvalidModelRequest,
            format!("Reasoning level is required for {provider_id}/{model_id}"),
            None,
        ),
        ModelSelectionValidation::ReasoningLevelNotSupported {
            provider_id,
            model_id,
            reasoning_level,
            ..
        } => ModelProtocolError::new(
            ModelErrorCode::InvalidModelRequest,
            format!(
                "Reasoning effort \"{reasoning_level}\" is not supported by \
                 {provider_id}/{model_id}"
            ),
            None,
        ),
        ModelSelectionValidation::Ok => {
            ModelProtocolError::new(ModelErrorCode::InvalidModelRequest, "", None)
        }
    }
}

/// `resolveRegistryModelSelection`.
pub fn resolve_registry_model_selection(
    registry: &dyn ProviderRegistryModelSource,
    selection: &ModelSelection,
) -> Option<ResolvedRegistrySelection> {
    let provider = registry.get_provider(&selection.provider_id)?;
    let model = registry.get_model(&selection.provider_id, &selection.model_id)?;
    Some(ResolvedRegistrySelection {
        provider,
        model,
        selection: ModelSelection {
            provider_id: selection.provider_id.clone(),
            model_id: selection.model_id.clone(),
            options: selection.options.clone(),
        },
    })
}

/// `resolveRegistryThoughtLevel`.
pub fn resolve_registry_thought_level(
    selection: Option<&ResolvedRegistrySelection>,
    requested: Option<&str>,
) -> Option<String> {
    let spec = &selection?
        .model
        .config
        .complete()
        .option_specs
        .reasoning_level;
    let requested = requested.filter(|requested| !requested.is_empty())?;
    spec.values
        .iter()
        .any(|value| value == requested)
        .then(|| requested.to_string())
}

/// `requireRegistryThoughtLevel`.
pub fn require_registry_thought_level(
    selection: &ResolvedRegistrySelection,
    requested: &str,
) -> Result<String, String> {
    let spec = &selection
        .model
        .config
        .complete()
        .option_specs
        .reasoning_level;
    if !spec.values.iter().any(|value| value == requested) {
        return Err(format!("Unsupported reasoning effort: {requested}"));
    }
    Ok(requested.to_string())
}

fn to_model_option(provider: &Provider, model: &ProviderModel) -> ZCodeModelOption {
    let complete = model.config.complete();
    let properties = &complete.properties;
    let option_specs = &complete.option_specs;
    let reasoning = &option_specs.reasoning_level;
    ZCodeModelOption {
        ref_: ModelSelection {
            provider_id: provider.provider_id.clone(),
            model_id: model.model_id.clone(),
            options: None,
        },
        label: model.model_id.clone(),
        provider_label: Some(
            provider
                .provider_name
                .value_ref()
                .cloned()
                .unwrap_or_else(|| provider.provider_id.clone()),
        ),
        description: None,
        context_window: Some(properties.context_window),
        max_output_tokens: Some(option_specs.max_output_tokens.max),
        reasoning: Some(ZCodeModelReasoningOptions {
            levels: reasoning
                .values
                .iter()
                .map(|level| ZCodeThoughtLevelOption {
                    value: level.clone(),
                    label: level.clone(),
                    description: None,
                })
                .collect(),
            default_level: reasoning.values.last().cloned(),
        }),
        properties: ZCodeModelFormatProperties {
            input_format: properties.input_format,
            output_format: properties.output_format,
        },
        disabled_reason: None,
    }
}

/// `String.prototype.trim`: JavaScript whitespace, including U+FEFF.
pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_qualified_selection_is_split_at_the_first_slash() {
        let cases = [
            (" a/b ", Some(("a", "b"))),
            ("a/b/c", Some(("a", "b/c"))),
            ("/b", None),
            ("a/", None),
            ("ab", None),
            ("a / b", Some(("a", "b"))),
            ("a/ ", None),
        ];
        for (input, expected) in cases {
            let parsed = parse_provider_qualified_model_selection(input);
            let parsed = parsed
                .as_ref()
                .map(|s| (s.provider_id.as_str(), s.model_id.as_str()));
            assert_eq!(parsed, expected, "{input}");
        }
    }

    #[test]
    fn protocol_errors_carry_the_original_codes() {
        let error = create_registry_selection_protocol_error(
            &ModelSelectionValidation::ReasoningLevelNotSupported {
                provider_id: "p".into(),
                model_id: "m".into(),
                reasoning_level: "x".into(),
                supported_levels: vec![],
            },
        );
        assert_eq!(error.code, ModelErrorCode::InvalidModelRequest);
        assert_eq!(
            error.message,
            "Reasoning effort \"x\" is not supported by p/m"
        );
    }
}
