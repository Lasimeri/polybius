//! Port of `packages/provider/src/config/schema.ts`: the parse functions that turn configuration
//! file content into the provider and model configuration classes.
//!
//! Differences from the TypeScript: every function returns `Result<_, ProviderConfigError>` (the
//! `ZodError` of a failed parse, or the `Error` of a duplicate key); the pair that
//! `parseZCodeBuiltinProviderConfigRules` returns is [`ZCodeBuiltinProviderConfigRules`].

use serde_json::Value;
use zc_schema::{Schema, array, record, string};
use zc_shared::model_config::model_config_data_schema;

use super::model_config::{
    ModelApiMatchConfigRule, ModelConfig, ModelConfigObject, ModelConfigRule, ModelConfigRules,
    ModelMatchConfigRule, ProviderModelConfigRule, ProviderSiteMatchConfigRule,
    TemplateModelConfigRule,
};
use super::provider_config::{
    ProviderAccessConfig, ProviderApiConfig, ProviderConfig, ProviderConfigInput,
    ProviderConfigMap, ProviderConfigObject, ProviderConfigRule, ProviderTemplate,
    ProviderTemplateInput, ProviderTemplateMap,
};
use super::provider_data_schema::{provider_config_data_schema, zhipu_account_access_data_schema};
use super::rule_data_schema::{
    BuiltinModelConfigRulesData, PersonalModelConfigRulesData, ProviderConfigRuleData,
    ProviderTemplateConfigRuleData, builtin_model_config_rules_schema,
    builtin_provider_config_rule_schema, builtin_provider_config_rules_schema,
    personal_model_config_rules_schema, personal_provider_config_rules_schema,
    provider_config_rule_schema, provider_template_config_rule_schema,
};
use super::schema_validation::ProviderConfigError;

fn account_provider_config_schema() -> Schema {
    provider_config_data_schema()
        .pick(&["builtinModelIds"])
        .extend([(
            "access",
            zhipu_account_access_data_schema()
                .pick(&["type", "entitled"])
                .nullable()
                .optional(),
        )])
}

fn parse_typed<T: serde::de::DeserializeOwned>(
    schema: &Schema,
    input: &Value,
) -> Result<T, ProviderConfigError> {
    let parsed = schema.parse(input)?;
    Ok(zc_schema::typed::from_value(parsed)?)
}

/// Provider rules (the generic rule form).
pub fn parse_provider_config_map(input: &Value) -> Result<ProviderConfigMap, ProviderConfigError> {
    create_provider_rules(parse_typed(&array(provider_config_rule_schema()), input)?)
}

/// The provider rules of the ZCode Built-in configuration.
pub fn parse_zcode_builtin_provider_config_map(
    input: &Value,
) -> Result<ProviderConfigMap, ProviderConfigError> {
    create_provider_rules(parse_typed(
        &array(builtin_provider_config_rule_schema()),
        input,
    )?)
}

/// The provider template rules of the ZCode Built-in configuration.
pub fn parse_provider_template_map(
    input: &Value,
) -> Result<ProviderTemplateMap, ProviderConfigError> {
    create_template_rules(parse_typed(
        &array(provider_template_config_rule_schema()),
        input,
    )?)
}

/// The providers and templates of the ZCode Built-in configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct ZCodeBuiltinProviderConfigRules {
    /// The Built-in providers.
    pub providers: ProviderConfigMap,
    /// The Built-in templates.
    pub provider_templates: ProviderTemplateMap,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct BuiltinProviderConfigRulesData {
    template_rules: Vec<ProviderTemplateConfigRuleData>,
    provider_rules: Vec<ProviderConfigRuleData>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersonalProviderConfigRulesData {
    provider_rules: Vec<ProviderConfigRuleData>,
}

/// The `providerConfigRules` section of the ZCode Built-in configuration.
pub fn parse_zcode_builtin_provider_config_rules(
    input: &Value,
) -> Result<ZCodeBuiltinProviderConfigRules, ProviderConfigError> {
    let parsed: BuiltinProviderConfigRulesData =
        parse_typed(&builtin_provider_config_rules_schema(), input)?;
    Ok(ZCodeBuiltinProviderConfigRules {
        providers: create_provider_rules(parsed.provider_rules)?,
        provider_templates: create_template_rules(parsed.template_rules)?,
    })
}

/// The provider rules of the personal configuration.
pub fn parse_personal_provider_config_map(
    input: &Value,
) -> Result<ProviderConfigMap, ProviderConfigError> {
    let parsed: PersonalProviderConfigRulesData =
        parse_typed(&personal_provider_config_rules_schema(), input)?;
    create_provider_rules(parsed.provider_rules)
}

/// Account runtime facts still only hold members and entitlement; they are not a second format
/// of the configuration file rules.
pub fn parse_account_provider_config_map(
    input: &Value,
) -> Result<ProviderConfigMap, ProviderConfigError> {
    let parsed = record(string().min(1), account_provider_config_schema()).parse(input)?;
    let mut entries = Vec::new();
    if let Value::Object(map) = parsed {
        for (provider_id, config) in map {
            let config: ProviderConfigObject = zc_schema::typed::from_value(config)?;
            entries.push((provider_id, create_provider_config(config)?));
        }
    }
    ProviderConfigMap::from_entries(entries)
}

/// One provider configuration.
pub fn parse_provider_config(input: &Value) -> Result<ProviderConfig, ProviderConfigError> {
    create_provider_config(parse_typed(&provider_config_data_schema(), input)?)
}

/// One model configuration.
pub fn parse_model_config(input: &Value) -> Result<ModelConfig, ProviderConfigError> {
    let parsed: ModelConfigObject = parse_typed(&model_config_data_schema(), input)?;
    Ok(create_model_config(&parsed))
}

/// The model rules of the ZCode Built-in configuration, in layer order.
pub fn parse_zcode_builtin_model_config_rules(
    input: &Value,
) -> Result<ModelConfigRules, ProviderConfigError> {
    let parsed: BuiltinModelConfigRulesData =
        parse_typed(&builtin_model_config_rules_schema(), input)?;
    let mut rules: Vec<ModelConfigRule> = Vec::new();
    rules.extend(parsed.model_rules.iter().map(|rule| {
        ModelConfigRule::Model(ModelMatchConfigRule {
            model_match: rule.model_match.clone(),
            config: create_model_config(&rule.config),
        })
    }));
    rules.extend(parsed.model_api_rules.iter().map(|rule| {
        ModelConfigRule::ModelApi(ModelApiMatchConfigRule {
            model_match: rule.model_match.clone(),
            config: create_model_config(&rule.config),
            api_type_match: rule.api_type_match.clone(),
        })
    }));
    rules.extend(parsed.provider_site_rules.iter().map(|rule| {
        ModelConfigRule::ProviderSite(ProviderSiteMatchConfigRule {
            model_match: rule.model_match.clone(),
            config: create_model_config(&rule.config),
            base_url_match: rule.base_url_match.clone(),
            api_type_match: rule.api_type_match.clone(),
        })
    }));
    rules.extend(parsed.template_model_rules.iter().map(|rule| {
        ModelConfigRule::TemplateModel(TemplateModelConfigRule {
            template_id: rule.template_id.clone(),
            model_id: rule.model_id.clone(),
            config: create_model_config(&rule.config),
        })
    }));
    rules.extend(parsed.builtin_provider_model_rules.iter().map(|rule| {
        ModelConfigRule::ProviderModel(ProviderModelConfigRule {
            provider_id: rule.provider_id.clone(),
            model_id: rule.model_id.clone(),
            config: create_model_config(&rule.config),
        })
    }));
    Ok(ModelConfigRules::new(rules))
}

/// The model rules of the personal configuration.
pub fn parse_personal_model_config_rules(
    input: &Value,
) -> Result<ModelConfigRules, ProviderConfigError> {
    let parsed: PersonalModelConfigRulesData =
        parse_typed(&personal_model_config_rules_schema(), input)?;
    let mut rules: Vec<ModelConfigRule> = Vec::new();
    rules.extend(parsed.provider_model_rules.iter().map(|rule| {
        ModelConfigRule::ProviderModel(ProviderModelConfigRule {
            provider_id: rule.provider_id.clone(),
            model_id: rule.model_id.clone(),
            config: create_model_config(&rule.config),
        })
    }));
    for rule in &parsed.manual_provider_model_rules {
        // The manual data holds a subset of the sparse model configuration; read it back as one.
        let config: ModelConfigObject = zc_schema::typed::from_value(
            serde_json::to_value(&rule.config)
                .map_err(|error| ProviderConfigError::Failed(error.to_string()))?,
        )?;
        rules.push(ModelConfigRule::ManualProviderModel(
            ProviderModelConfigRule {
                provider_id: rule.provider_id.clone(),
                model_id: rule.model_id.clone(),
                config: create_model_config(&config),
            },
        ));
    }
    Ok(ModelConfigRules::new(rules))
}

fn create_provider_rules(
    rules: Vec<ProviderConfigRuleData>,
) -> Result<ProviderConfigMap, ProviderConfigError> {
    let mut created = Vec::with_capacity(rules.len());
    for rule in rules {
        created.push(ProviderConfigRule {
            provider_id: rule.provider_id,
            template_id: rule.template_id,
            provider_name: rule.provider_name,
            enabled: rule.enabled,
            config: create_provider_config(rule.config)?,
        });
    }
    ProviderConfigMap::new(created)
}

fn create_template_rules(
    rules: Vec<ProviderTemplateConfigRuleData>,
) -> Result<ProviderTemplateMap, ProviderConfigError> {
    let mut created = Vec::with_capacity(rules.len());
    for rule in rules {
        let template = ProviderTemplate::new(ProviderTemplateInput {
            template_id: rule.template_id.clone(),
            template_name_map: rule.template_name_map,
            config: create_provider_config(rule.config)?,
        });
        created.push((rule.template_id, template));
    }
    ProviderTemplateMap::new(created)
}

fn create_provider_config(
    config: ProviderConfigObject,
) -> Result<ProviderConfig, ProviderConfigError> {
    ProviderConfig::new(ProviderConfigInput {
        group: config.group,
        logo: config.logo,
        access: config.access.map(ProviderAccessConfig::from),
        api: config.api.map(ProviderApiConfig::new),
        builtin_model_ids: config.builtin_model_ids,
        personal_model_ids: config.personal_model_ids,
        model_order: config.model_order,
        visibility: config.visibility,
    })
}

fn create_model_config(config: &ModelConfigObject) -> ModelConfig {
    ModelConfig::from_data(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_overlay::ConfigOverlay;
    use serde_json::json;

    #[test]
    fn builtin_provider_rules_round_trip() {
        let input = json!({
            "templateRules": [{
                "templateId": "openrouter",
                "templateNameMap": {"en-US": "OpenRouter"},
                "config": {"api": {"type": "openai-chat-completions", "baseUrl": "https://openrouter.ai/api/v1"}}
            }],
            "providerRules": [{
                "providerId": "builtin:zai",
                "providerName": "Z.ai",
                "config": {
                    "group": "zai-family",
                    "access": {"type": "zhipu-account", "accountType": "zai", "mode": "start-plan"},
                    "builtinModelIds": ["glm-5"]
                }
            }]
        });
        let parsed = parse_zcode_builtin_provider_config_rules(&input).expect("rules parse");
        assert_eq!(parsed.providers.keys(), ["builtin:zai"]);
        assert_eq!(
            parsed
                .providers
                .get("builtin:zai")
                .and_then(ProviderConfig::access_type),
            Some("zhipu-account")
        );
        assert_eq!(
            serde_json::to_value(parsed.providers.to_json()).expect("providers encode"),
            input["providerRules"]
        );
        assert_eq!(
            serde_json::to_value(parsed.provider_templates.to_json()).expect("templates encode"),
            input["templateRules"]
        );
    }

    #[test]
    fn personal_providers_reject_duplicates_and_builtin_groups() {
        let duplicate = json!({"providerRules": [
            {"providerId": "p", "config": {}},
            {"providerId": "p", "config": {}}
        ]});
        assert!(parse_personal_provider_config_map(&duplicate).is_err());
        let builtin_group =
            json!({"providerRules": [{"providerId": "p", "config": {"group": "zai-family"}}]});
        assert!(parse_personal_provider_config_map(&builtin_group).is_err());
    }

    #[test]
    fn account_map_keeps_members_and_entitlement() {
        let input = json!({"builtin:zai": {
            "builtinModelIds": ["glm-5"],
            "access": {"type": "zhipu-account", "entitled": false}
        }});
        let map = parse_account_provider_config_map(&input).expect("account map parses");
        let base = ProviderConfig::empty();
        let config = base.overlay(map.get("builtin:zai").expect("the provider is present"));
        assert_eq!(
            config.zhipu_account_access().map(|access| access.entitled),
            Some(zc_json::Maybe::Value(false))
        );
    }

    #[test]
    fn builtin_model_rules_keep_layer_order() {
        let input = json!({
            "modelRules": [{"modelMatch": "a", "config": {}}],
            "modelApiRules": [{"modelMatch": "b", "config": {}, "apiTypeMatch": "x"}],
            "providerSiteRules": [{"modelMatch": "c", "config": {}, "baseUrlMatch": "y"}],
            "templateModelRules": [{"templateId": "t", "modelId": "d", "config": {}}],
            "builtinProviderModelRules": [{"providerId": "p", "modelId": "e", "config": {}}]
        });
        let rules = parse_zcode_builtin_model_config_rules(&input).expect("rules parse");
        let types: Vec<&str> = rules
            .rules()
            .iter()
            .map(ModelConfigRule::type_str)
            .collect();
        assert_eq!(
            types,
            [
                "model",
                "model-api",
                "provider-site",
                "template-model",
                "provider-model"
            ]
        );
        assert_eq!(
            serde_json::to_string(&rules.to_zcode_builtin_json().expect("rules encode"))
                .expect("rules serialize"),
            r#"{"modelRules":[{"modelMatch":"a","config":{}}],"modelApiRules":[{"modelMatch":"b","config":{},"apiTypeMatch":"x"}],"providerSiteRules":[{"modelMatch":"c","config":{},"baseUrlMatch":"y"}],"templateModelRules":[{"templateId":"t","modelId":"d","config":{}}],"builtinProviderModelRules":[{"modelId":"e","config":{},"providerId":"p"}]}"#
        );
    }
}
