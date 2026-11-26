//! Port of `packages/provider/src/config/rule-data-schema.ts`: the schemas and data types of the
//! configuration rules written to the Built-in and Personal configuration files.
//!
//! Differences from the TypeScript: `providerGroupDataSchema.exclude([...])` / `.extract([...])`
//! are spelled as the enums they produce; a pattern is valid when `zc_regex` accepts
//! `^(?:pattern)$` (the documented JavaScript dialect of the port); the identity tuple
//! `JSON.stringify([providerId, modelId])` is a `(String, String)` pair.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;
use zc_regex::JsRegex;
use zc_schema::{
    IssueCode, IssueSpec, PathSegment, RefineCtx, Schema, array, boolean, enum_, object, string,
};
use zc_shared::model_config::model_config_data_schema;

pub use super::manual_model_config::{ManualModelConfig, manual_model_config_schema};
use super::model_config::ModelConfigObject;
use super::provider_config::{ProviderConfigObject, ProviderTemplateNameMap};
use super::provider_data_schema::{
    api_key_access_data_schema, personal_provider_api_data_schema, provider_config_data_schema,
    provider_template_data_schema,
};

fn id_schema() -> Schema {
    string().min(1)
}

fn pattern_schema() -> Schema {
    string().min(1).refine(
        |pattern| {
            pattern
                .as_str()
                .is_some_and(|pattern| JsRegex::new(&format!("^(?:{pattern})$"), "").is_ok())
        },
        "无效匹配正则",
    )
}

/// A rule that matches models by a pattern over the model id.
pub fn model_match_config_rule_schema() -> Schema {
    object([
        ("modelMatch", pattern_schema()),
        ("config", model_config_data_schema()),
    ])
    .strict()
}

/// A rule that matches models by model id and API type.
pub fn model_api_match_config_rule_schema() -> Schema {
    model_match_config_rule_schema().extend([("apiTypeMatch", pattern_schema())])
}

/// A rule that matches models by model id, base URL and optionally API type.
pub fn provider_site_match_config_rule_schema() -> Schema {
    model_match_config_rule_schema().extend([
        ("baseUrlMatch", pattern_schema()),
        ("apiTypeMatch", pattern_schema().optional()),
    ])
}

/// A rule for one model of one provider template.
pub fn template_model_config_rule_schema() -> Schema {
    object([
        ("templateId", id_schema()),
        ("modelId", id_schema()),
        ("config", model_config_data_schema()),
    ])
    .strict()
}

/// A rule for one model of one provider.
pub fn provider_model_config_rule_schema() -> Schema {
    template_model_config_rule_schema()
        .omit(&["templateId"])
        .extend([("providerId", id_schema())])
}

/// A manual rule for one model of one provider: every editable leaf is present.
pub fn manual_provider_model_config_rule_schema() -> Schema {
    provider_model_config_rule_schema().extend([("config", manual_model_config_schema())])
}

/// The model rules of the ZCode Built-in configuration.
pub fn builtin_model_config_rules_schema() -> Schema {
    object([
        ("modelRules", array(model_match_config_rule_schema())),
        ("modelApiRules", array(model_api_match_config_rule_schema())),
        (
            "providerSiteRules",
            array(provider_site_match_config_rule_schema()),
        ),
        (
            "templateModelRules",
            array(template_model_config_rule_schema()),
        ),
        (
            "builtinProviderModelRules",
            array(provider_model_config_rule_schema()),
        ),
    ])
    .strict()
}

fn exact_rule_identity(rule: &Value) -> (String, String) {
    let text = |key: &str| {
        rule.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    (text("providerId"), text("modelId"))
}

fn rule_list<'a>(rules: &'a Value, key: &str) -> &'a [Value] {
    rules
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The model rules of the personal configuration.
pub fn personal_model_config_rules_schema() -> Schema {
    object([
        (
            "providerModelRules",
            array(provider_model_config_rule_schema()),
        ),
        (
            "manualProviderModelRules",
            array(manual_provider_model_config_rule_schema()),
        ),
    ])
    .strict()
    .super_refine(|rules: &Value, context: &mut RefineCtx| {
        // A contradiction cannot be hidden by the last override; the identity is a tuple, so a
        // model id that contains a separator cannot collide.
        let smart_ids: HashSet<(String, String)> = rule_list(rules, "providerModelRules")
            .iter()
            .map(exact_rule_identity)
            .collect();
        for (index, rule) in rule_list(rules, "manualProviderModelRules")
            .iter()
            .enumerate()
        {
            if smart_ids.contains(&exact_rule_identity(rule)) {
                context.add_issue(
                    IssueSpec::new(IssueCode::Custom)
                        .path(vec![
                            PathSegment::Key("manualProviderModelRules".to_string()),
                            PathSegment::Index(index),
                        ])
                        .message("同一 Provider/Model 不能同时声明智能和手动配置"),
                );
            }
        }
    })
}

/// Identity, template reference and instance name belong to the rule and are no longer leaves
/// that overlay onto the execution configuration.
pub fn provider_config_rule_schema() -> Schema {
    object([
        ("providerId", id_schema()),
        ("templateId", id_schema().nullable().optional()),
        ("providerName", id_schema().nullable().optional()),
        ("enabled", boolean().optional()),
        ("config", provider_config_data_schema()),
    ])
    .strict()
}

/// A provider template rule of the Built-in configuration.
pub fn provider_template_config_rule_schema() -> Schema {
    provider_template_data_schema().extend([(
        "config",
        provider_config_data_schema()
            .pick(&["logo", "access", "api", "builtinModelIds"])
            .extend([(
                "access",
                api_key_access_data_schema()
                    .omit(&["apiKey"])
                    .nullable()
                    .optional(),
            )]),
    )])
}

/// A provider rule of the Built-in configuration.
pub fn builtin_provider_config_rule_schema() -> Schema {
    provider_config_rule_schema().extend([(
        "config",
        provider_config_data_schema()
            .omit(&["personalModelIds", "modelOrder"])
            .extend([("group", enum_(&["zai-family", "bigmodel-family"]))]),
    )])
}

/// A provider rule of the personal configuration.
pub fn personal_provider_config_rule_schema() -> Schema {
    provider_config_rule_schema()
        .extend([(
            "config",
            provider_config_data_schema()
                .omit(&["builtinModelIds"])
                .extend([
                    ("group", enum_(&["standard-personal"]).nullable().optional()),
                    (
                        "api",
                        personal_provider_api_data_schema().nullable().optional(),
                    ),
                ]),
        )])
        .super_refine(|rule: &Value, context: &mut RefineCtx| {
            let account = rule
                .get("providerId")
                .and_then(Value::as_str)
                .is_some_and(|id| id.starts_with("account:"));
            let has_access = rule
                .get("config")
                .and_then(|config| config.get("access"))
                .is_some();
            if account && has_access {
                context.add_issue(
                    IssueSpec::new(IssueCode::Custom)
                        .path(vec![
                            PathSegment::Key("config".to_string()),
                            PathSegment::Key("access".to_string()),
                        ])
                        .message(
                            "固定 Account Provider 的 Access 只能由 ZCode Built-in Config 声明",
                        ),
                );
            }
        })
}

fn rule_ids(rules: &Value, group: &str, key: &str) -> Vec<String> {
    rule_list(rules, group)
        .iter()
        .map(|rule| {
            rule.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The provider rules of the ZCode Built-in configuration.
pub fn builtin_provider_config_rules_schema() -> Schema {
    object([
        (
            "templateRules",
            array(provider_template_config_rule_schema()),
        ),
        (
            "providerRules",
            array(builtin_provider_config_rule_schema()),
        ),
    ])
    .strict()
    .super_refine(|rules: &Value, context: &mut RefineCtx| {
        check_unique_ids(
            &rule_ids(rules, "templateRules", "templateId"),
            "templateRules",
            "templateId",
            context,
        );
        check_unique_ids(
            &rule_ids(rules, "providerRules", "providerId"),
            "providerRules",
            "providerId",
            context,
        );
    })
}

/// The provider rules of the personal configuration.
pub fn personal_provider_config_rules_schema() -> Schema {
    object([(
        "providerRules",
        array(personal_provider_config_rule_schema()),
    )])
    .strict()
    .super_refine(|rules: &Value, context: &mut RefineCtx| {
        check_unique_ids(
            &rule_ids(rules, "providerRules", "providerId"),
            "providerRules",
            "providerId",
            context,
        );
    })
}

fn check_unique_ids(ids: &[String], group: &str, key: &str, context: &mut RefineCtx) {
    let mut seen: HashSet<&str> = HashSet::new();
    for (index, id) in ids.iter().enumerate() {
        if seen.contains(id.as_str()) {
            context.add_issue(
                IssueSpec::new(IssueCode::Custom)
                    .path(vec![
                        PathSegment::Key(group.to_string()),
                        PathSegment::Index(index),
                        PathSegment::Key(key.to_string()),
                    ])
                    .message(format!("重复 {key}: {id}")),
            );
        }
        seen.insert(id);
    }
}

/// The type inferred from [`model_match_config_rule_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelMatchConfigRuleData {
    /// The pattern over the model id.
    pub model_match: String,
    /// The configuration the rule overlays.
    pub config: ModelConfigObject,
}

/// The type inferred from [`model_api_match_config_rule_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelApiMatchConfigRuleData {
    /// The pattern over the model id.
    pub model_match: String,
    /// The configuration the rule overlays.
    pub config: ModelConfigObject,
    /// The pattern over the API type.
    pub api_type_match: String,
}

/// The type inferred from [`provider_site_match_config_rule_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSiteMatchConfigRuleData {
    /// The pattern over the model id.
    pub model_match: String,
    /// The configuration the rule overlays.
    pub config: ModelConfigObject,
    /// The pattern over the normalized base URL.
    pub base_url_match: String,
    /// The pattern over the API type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_type_match: Option<String>,
}

/// The type inferred from [`template_model_config_rule_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateModelConfigRuleData {
    /// The provider template.
    pub template_id: String,
    /// The model.
    pub model_id: String,
    /// The configuration the rule overlays.
    pub config: ModelConfigObject,
}

/// The type inferred from [`provider_model_config_rule_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModelConfigRuleData {
    /// The model.
    pub model_id: String,
    /// The configuration the rule overlays.
    pub config: ModelConfigObject,
    /// The provider.
    pub provider_id: String,
}

/// The type inferred from [`manual_provider_model_config_rule_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualProviderModelConfigRuleData {
    /// The model.
    pub model_id: String,
    /// The manual configuration.
    pub config: ManualModelConfig,
    /// The provider.
    pub provider_id: String,
}

/// The type inferred from [`builtin_model_config_rules_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinModelConfigRulesData {
    /// Rules by model id.
    pub model_rules: Vec<ModelMatchConfigRuleData>,
    /// Rules by model id and API type.
    pub model_api_rules: Vec<ModelApiMatchConfigRuleData>,
    /// Rules by model id, base URL and API type.
    pub provider_site_rules: Vec<ProviderSiteMatchConfigRuleData>,
    /// Rules by template and model.
    pub template_model_rules: Vec<TemplateModelConfigRuleData>,
    /// Rules by Built-in provider and model.
    pub builtin_provider_model_rules: Vec<ProviderModelConfigRuleData>,
}

/// The type inferred from [`personal_model_config_rules_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalModelConfigRulesData {
    /// Smart rules by provider and model.
    pub provider_model_rules: Vec<ProviderModelConfigRuleData>,
    /// Manual rules by provider and model.
    pub manual_provider_model_rules: Vec<ManualProviderModelConfigRuleData>,
}

/// The type inferred from [`provider_config_rule_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfigRuleData {
    /// The provider.
    pub provider_id: String,
    /// The template the provider was created from.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub template_id: Maybe<String>,
    /// The instance name.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub provider_name: Maybe<String>,
    /// Whether the provider is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The provider configuration overlay.
    pub config: ProviderConfigObject,
}

/// The type inferred from [`provider_template_config_rule_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTemplateConfigRuleData {
    /// The template.
    pub template_id: String,
    /// The localized names.
    pub template_name_map: ProviderTemplateNameMap,
    /// The provider configuration the template stands for (logo, access, API, Built-in models).
    pub config: ProviderConfigObject,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn issues(schema: &Schema, input: Value) -> Vec<Value> {
        match schema.safe_parse(&input).error {
            Some(error) => error
                .issues
                .iter()
                .map(|issue| json!({"path": issue.path_string(), "message": issue.message}))
                .collect(),
            None => Vec::new(),
        }
    }

    #[test]
    fn patterns_must_compile_as_anchored_regexes() {
        let schema = model_match_config_rule_schema();
        assert!(issues(&schema, json!({"modelMatch": "glm-.*", "config": {}})).is_empty());
        assert_eq!(
            issues(&schema, json!({"modelMatch": "glm-(", "config": {}})),
            [json!({"path": "modelMatch", "message": "无效匹配正则"})]
        );
    }

    #[test]
    fn manual_and_smart_rules_for_one_model_contradict() {
        let manual = json!({
            "modelId": "m",
            "providerId": "p",
            "config": {
                "properties": {
                    "contextWindow": 1000,
                    "supportsJsonSchemaOutput": true,
                    "supportsNativeWebSearch": false,
                    "supportsMidConversationSystem": true,
                    "inputFormat": {"supportsImage": false, "supportsVideo": false, "supportsPdf": false}
                },
                "optionSpecs": {
                    "reasoningLevel": {"values": ["high"], "map": "{'reasoning': {'effort': reasoningLevel}}"},
                    "maxOutputTokens": {"max": 100}
                }
            }
        });
        let input = json!({
            "providerModelRules": [{"providerId": "p", "modelId": "m", "config": {}}],
            "manualProviderModelRules": [manual]
        });
        assert_eq!(
            issues(&personal_model_config_rules_schema(), input),
            [json!({
                "path": "manualProviderModelRules.0",
                "message": "同一 Provider/Model 不能同时声明智能和手动配置"
            })]
        );
    }

    #[test]
    fn duplicate_ids_are_reported_at_the_repeated_rule() {
        let input = json!({
            "templateRules": [],
            "providerRules": [
                {"providerId": "builtin:a", "config": {"group": "zai-family"}},
                {"providerId": "builtin:a", "config": {"group": "zai-family"}}
            ]
        });
        assert_eq!(
            issues(&builtin_provider_config_rules_schema(), input),
            [
                json!({"path": "providerRules.1.providerId", "message": "重复 providerId: builtin:a"})
            ]
        );
    }

    #[test]
    fn account_providers_cannot_declare_personal_access() {
        let input = json!({
            "providerId": "account:zai",
            "config": {"access": {"type": "api-key", "apiKey": "k"}}
        });
        assert_eq!(
            issues(&personal_provider_config_rule_schema(), input),
            [json!({
                "path": "config.access",
                "message": "固定 Account Provider 的 Access 只能由 ZCode Built-in Config 声明"
            })]
        );
    }
}
