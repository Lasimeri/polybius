//! Port of `packages/provider-node/src/legacy-reasoning-level.ts`: restoring the retired names of
//! the reasoning level `"disabled"` for historical selections.
//!
//! Differences from the TypeScript: the `WeakMap` cache keyed by the identity of the Built-in
//! rules object is dropped (Rust rules have no identity to key on); the historical rules are
//! derived on every call, which is the same pure function the cache memoized.

use zc_json::Maybe;
use zc_provider::config::model_config::{
    EnumOptionSpecConfig, ModelConfig, ModelConfigRule, ModelConfigRuleResolutionInput,
    ModelConfigRules, ModelMatchConfigRule, ModelOptionSpecsConfig,
};
use zc_provider::config_overlay::ConfigOverlay;
use zc_provider::registry::ModelSelection;
use zc_provider::registry_service::ProviderRegistryServiceSnapshot;

use crate::legacy_reasoning_level_renames::LEGACY_REASONING_LEVEL_RENAMES as RENAMES;

fn reasoning_values(config: &ModelConfig) -> Maybe<&Vec<String>> {
    match &config.option_specs {
        Maybe::Value(option_specs) => match &option_specs.reasoning_level {
            Maybe::Value(level) => level.values.as_ref(),
            _ => Maybe::Absent,
        },
        _ => Maybe::Absent,
    }
}

fn reasoning_map_is_set(config: &ModelConfig) -> bool {
    match &config.option_specs {
        Maybe::Value(option_specs) => match &option_specs.reasoning_level {
            Maybe::Value(level) => !level.map.is_absent(),
            _ => false,
        },
        _ => false,
    }
}

/// The Built-in rules as they were before the level renames.
fn historical_rules(builtin: &ModelConfigRules) -> ModelConfigRules {
    ModelConfigRules::new(
        builtin
            .rules()
            .iter()
            .map(|rule| {
                let ModelConfigRule::Model(matched) = rule else {
                    return rule.clone();
                };
                // Simplifying the matcher changed its string identity: both the old cache and
                // the new selector are recognized, but the restored scope keeps the historical
                // matcher. Otherwise old selections would break, or a newly relaxed suffix
                // would be taken for a model that once supported off/nothink.
                let rename = RENAMES.iter().find(|entry| {
                    entry.model_match == matched.model_match
                        || entry.simplified_model_match == matched.model_match
                });
                let values = reasoning_values(&matched.config);
                match (rename, values) {
                    (Some(rename), Maybe::Value(values))
                        if values.iter().any(|value| value == "disabled") =>
                    {
                        let renamed: Vec<String> = values
                            .iter()
                            .map(|value| {
                                if value == "disabled" {
                                    rename.old_level.to_string()
                                } else {
                                    value.clone()
                                }
                            })
                            .collect();
                        let overlay = ModelConfig {
                            option_specs: Maybe::Value(ModelOptionSpecsConfig {
                                reasoning_level: Maybe::Value(EnumOptionSpecConfig {
                                    values: Maybe::Value(renamed),
                                    map: Maybe::Absent,
                                }),
                                max_output_tokens: Maybe::Absent,
                            }),
                            ..ModelConfig::empty()
                        };
                        ModelConfigRule::Model(ModelMatchConfigRule {
                            model_match: rename.model_match.to_string(),
                            config: matched.config.overlay(&overlay),
                        })
                    }
                    _ => rule.clone(),
                }
            })
            .collect(),
    )
}

/// Only restores the known old Built-in value ranges for historical selections; it does not
/// migrate the personal configuration or relax checks in the execution layer.
pub fn resolve_legacy_reasoning_level(
    snapshot: &ProviderRegistryServiceSnapshot,
    selection: &ModelSelection,
) -> Option<String> {
    let old_level = selection
        .options
        .as_ref()
        .and_then(|options| options.reasoning_level.as_deref())?;
    if old_level != "off" && old_level != "nothink" {
        return None;
    }
    let personal = snapshot
        .config
        .personal_models
        .get_exact_rule(&selection.provider_id, &selection.model_id);
    if let Some(personal) = personal
        && (personal.is_manual()
            || !reasoning_values(personal.config()).is_absent()
            || reasoning_map_is_set(personal.config()))
    {
        return None;
    }
    let provider = snapshot
        .resolution
        .effective_providers
        .get(&selection.provider_id)?;
    let old_rules = historical_rules(&snapshot.config.zcode_builtin_model_rules);
    let api = provider.api.value_ref();
    // The original rule engine handles case, prefixes and suffixes, API and site matching and
    // later overrides; no second matching logic is copied.
    let resolved = old_rules
        .resolve(&ModelConfigRuleResolutionInput {
            provider_id: selection.provider_id.clone(),
            model_id: selection.model_id.clone(),
            template_id: snapshot
                .resolution
                .effective_providers
                .get_rule(&selection.provider_id)
                .and_then(|rule| rule.template_id.value_ref().cloned()),
            api_type: api
                .and_then(|api| api.type_.value_ref())
                .map(|api_type| api_type.as_str().to_string()),
            base_url: api.and_then(|api| api.base_url.value_ref()).cloned(),
        })
        .ok()?;
    match reasoning_values(&resolved) {
        Maybe::Value(values) if values.iter().any(|value| value == old_level) => {
            Some("disabled".to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_provider::config::schema::parse_zcode_builtin_model_config_rules;

    #[test]
    fn historical_rules_rename_disabled_under_the_old_matcher() {
        let builtin = parse_zcode_builtin_model_config_rules(&json!({
            "modelRules": [
                {"modelMatch": ".*glm-5.*", "config": {"optionSpecs": {"reasoningLevel": {"values": ["disabled", "high"]}}}},
                {"modelMatch": ".*other.*", "config": {"optionSpecs": {"reasoningLevel": {"values": ["disabled"]}}}}
            ],
            "modelApiRules": [], "providerSiteRules": [], "templateModelRules": [], "builtinProviderModelRules": []
        }))
        .expect("rules parse");
        let historical = historical_rules(&builtin);
        let ModelConfigRule::Model(first) = &historical.rules()[0] else {
            panic!("the first rule stays a model rule");
        };
        assert_eq!(first.model_match, r".*glm-5(?:[.\-:/\[].*)?");
        assert_eq!(
            reasoning_values(&first.config),
            Maybe::Value(&vec!["off".to_string(), "high".to_string()])
        );
        assert_eq!(historical.rules()[1], builtin.rules()[1]);
    }
}
