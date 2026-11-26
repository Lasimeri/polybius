//! Port of `packages/provider/src/config/model-config.ts`: the model configuration, its nested
//! overlays (properties, formats, option specs) and the ordered model configuration rules.
//!
//! Differences from the TypeScript:
//! - Classes are structs with `pub` fields and a `to_json()` that returns the serde struct of the
//!   inferred type (`*ConfigInput`, `ModelConfigObject`); `x?: T | null` is `zc_json::Maybe<T>`.
//! - `ModelConfigRule` (a union tagged by an in-memory `type`) is an enum; `ExactModelConfigRule`
//!   is the `ProviderModel` / `ManualProviderModel` variants of it.
//! - Functions that throw in TypeScript return `Result<_, ProviderConfigError>`:
//!   `ModelConfigRules::resolve` (clearing the manual leaves re-parses the configuration),
//!   `set_exact` and the `to_*_json` encoders.
//! - `new RegExp(`^(?:${pattern})$`)` is a `zc_regex::JsRegex`, compiled once per pattern and
//!   cached; a pattern the dialect cannot compile never matches (every pattern of a rule passed
//!   the same compile check in its schema, so the TypeScript would not throw there either).
//! - `new URL(value)` is `zc_net::url::Url` (the WHATWG parser of the port).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_net::url::Url;
use zc_regex::JsRegex;
use zc_shared::model_config::{
    EnumOptionSpecData, LimitOptionSpecData, complete_enum_option_spec_data_schema,
    complete_limit_option_spec_data_schema, complete_model_config_data_schema,
    complete_model_input_format_data_schema, complete_model_option_specs_data_schema,
    complete_model_output_format_data_schema, complete_model_properties_data_schema,
};

use super::manual_model_config::clear_manual_model_config;
use super::provider_config::json_of;
use super::rule_data_schema::{
    BuiltinModelConfigRulesData, PersonalModelConfigRulesData, builtin_model_config_rules_schema,
    manual_provider_model_config_rule_schema, personal_model_config_rules_schema,
    provider_model_config_rule_schema,
};
use super::schema_validation::{ProviderConfigError, validate_config_schema};
use crate::config_overlay::{ConfigOverlay, ConfigValidationIssue, overlay_config, overlay_maybe};

/// The complete reasoning level spec.
pub type EnumOptionSpec = EnumOptionSpecData;

/// The complete output token limit spec.
pub type LimitOptionSpec = LimitOptionSpecData;

/// The type inferred from `enumOptionSpecDataSchema`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnumOptionSpecConfigInput {
    /// The levels from the weakest to the strongest.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub values: Maybe<Vec<String>>,
    /// The option map source.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub map: Maybe<String>,
}

/// A sparse reasoning level spec.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnumOptionSpecConfig {
    /// The levels from the weakest to the strongest.
    pub values: Maybe<Vec<String>>,
    /// The option map source.
    pub map: Maybe<String>,
}

impl EnumOptionSpecConfig {
    /// `new EnumOptionSpecConfig(input)`.
    pub fn new(input: EnumOptionSpecConfigInput) -> Self {
        EnumOptionSpecConfig {
            values: input.values,
            map: input.map,
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> EnumOptionSpecConfigInput {
        EnumOptionSpecConfigInput {
            values: self.values.clone(),
            map: self.map.clone(),
        }
    }
}

impl ConfigOverlay for EnumOptionSpecConfig {
    fn overlay(&self, next: &Self) -> Self {
        EnumOptionSpecConfig {
            values: overlay_maybe(&self.values, &next.values),
            map: overlay_maybe(&self.map, &next.map),
        }
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        validate_config_schema(
            &complete_enum_option_spec_data_schema(),
            &json_of(&self.to_json()),
            path,
            true,
        )
    }
}

/// The type inferred from `limitOptionSpecDataSchema`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitOptionSpecConfigInput {
    /// The largest value.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub max: Maybe<i64>,
    /// The option map source.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub map: Maybe<String>,
}

/// A sparse output token limit spec.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LimitOptionSpecConfig {
    /// The largest value.
    pub max: Maybe<i64>,
    /// The option map source.
    pub map: Maybe<String>,
}

impl LimitOptionSpecConfig {
    /// `new LimitOptionSpecConfig(input)`.
    pub fn new(input: LimitOptionSpecConfigInput) -> Self {
        LimitOptionSpecConfig {
            max: input.max,
            map: input.map,
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> LimitOptionSpecConfigInput {
        LimitOptionSpecConfigInput {
            max: self.max,
            map: self.map.clone(),
        }
    }
}

impl ConfigOverlay for LimitOptionSpecConfig {
    fn overlay(&self, next: &Self) -> Self {
        LimitOptionSpecConfig {
            max: overlay_maybe(&self.max, &next.max),
            map: overlay_maybe(&self.map, &next.map),
        }
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        validate_config_schema(
            &complete_limit_option_spec_data_schema(),
            &json_of(&self.to_json()),
            path,
            true,
        )
    }
}

/// The type inferred from `modelPropertiesDataSchema`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPropertiesConfigInput {
    /// The model needs the MFJS tool schema.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub requires_mfjs_tool_schema: Maybe<bool>,
    /// The context window in tokens.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub context_window: Maybe<i64>,
    /// The input formats.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub input_format: Maybe<ModelInputFormatConfigInput>,
    /// The output formats.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub output_format: Maybe<ModelOutputFormatConfigInput>,
    /// Tool calls are supported.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub supports_tool_call: Maybe<bool>,
    /// JSON Schema output is supported.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub supports_json_schema_output: Maybe<bool>,
    /// The provider's own web search is supported.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub supports_native_web_search: Maybe<bool>,
    /// System messages in the middle of a conversation are supported.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub supports_mid_conversation_system: Maybe<bool>,
}

/// The type inferred from `modelInputFormatDataSchema`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInputFormatConfigInput {
    /// Text input.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub supports_text: Maybe<bool>,
    /// Image input.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub supports_image: Maybe<bool>,
    /// Video input.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub supports_video: Maybe<bool>,
    /// Audio input.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub supports_audio: Maybe<bool>,
    /// PDF input.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub supports_pdf: Maybe<bool>,
}

/// The sparse input formats of a model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelInputFormatConfig {
    /// Text input.
    pub supports_text: Maybe<bool>,
    /// Image input.
    pub supports_image: Maybe<bool>,
    /// Video input.
    pub supports_video: Maybe<bool>,
    /// Audio input.
    pub supports_audio: Maybe<bool>,
    /// PDF input.
    pub supports_pdf: Maybe<bool>,
}

impl ModelInputFormatConfig {
    /// `new ModelInputFormatConfig(input)`.
    pub fn new(input: ModelInputFormatConfigInput) -> Self {
        ModelInputFormatConfig {
            supports_text: input.supports_text,
            supports_image: input.supports_image,
            supports_video: input.supports_video,
            supports_audio: input.supports_audio,
            supports_pdf: input.supports_pdf,
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> ModelInputFormatConfigInput {
        ModelInputFormatConfigInput {
            supports_text: self.supports_text,
            supports_image: self.supports_image,
            supports_video: self.supports_video,
            supports_audio: self.supports_audio,
            supports_pdf: self.supports_pdf,
        }
    }
}

impl ConfigOverlay for ModelInputFormatConfig {
    fn overlay(&self, next: &Self) -> Self {
        ModelInputFormatConfig {
            supports_text: overlay_maybe(&self.supports_text, &next.supports_text),
            supports_image: overlay_maybe(&self.supports_image, &next.supports_image),
            supports_video: overlay_maybe(&self.supports_video, &next.supports_video),
            supports_audio: overlay_maybe(&self.supports_audio, &next.supports_audio),
            supports_pdf: overlay_maybe(&self.supports_pdf, &next.supports_pdf),
        }
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        validate_config_schema(
            &complete_model_input_format_data_schema(),
            &json_of(&self.to_json()),
            path,
            false,
        )
    }
}

/// The type inferred from `modelOutputFormatDataSchema`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOutputFormatConfigInput {
    /// Text output.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub supports_text: Maybe<bool>,
}

/// The sparse output formats of a model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelOutputFormatConfig {
    /// Text output.
    pub supports_text: Maybe<bool>,
}

impl ModelOutputFormatConfig {
    /// `new ModelOutputFormatConfig(input)`.
    pub fn new(input: ModelOutputFormatConfigInput) -> Self {
        ModelOutputFormatConfig {
            supports_text: input.supports_text,
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> ModelOutputFormatConfigInput {
        ModelOutputFormatConfigInput {
            supports_text: self.supports_text,
        }
    }
}

impl ConfigOverlay for ModelOutputFormatConfig {
    fn overlay(&self, next: &Self) -> Self {
        ModelOutputFormatConfig {
            supports_text: overlay_maybe(&self.supports_text, &next.supports_text),
        }
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        validate_config_schema(
            &complete_model_output_format_data_schema(),
            &json_of(&self.to_json()),
            path,
            false,
        )
    }
}

/// The sparse properties of a model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelPropertiesConfig {
    /// The model needs the MFJS tool schema.
    pub requires_mfjs_tool_schema: Maybe<bool>,
    /// The context window in tokens.
    pub context_window: Maybe<i64>,
    /// The input formats.
    pub input_format: Maybe<ModelInputFormatConfig>,
    /// The output formats.
    pub output_format: Maybe<ModelOutputFormatConfig>,
    /// Tool calls are supported.
    pub supports_tool_call: Maybe<bool>,
    /// JSON Schema output is supported.
    pub supports_json_schema_output: Maybe<bool>,
    /// The provider's own web search is supported.
    pub supports_native_web_search: Maybe<bool>,
    /// System messages in the middle of a conversation are supported.
    pub supports_mid_conversation_system: Maybe<bool>,
}

impl ModelPropertiesConfig {
    /// `new ModelPropertiesConfig(input)`.
    pub fn new(input: ModelPropertiesConfigInput) -> Self {
        ModelPropertiesConfig {
            requires_mfjs_tool_schema: input.requires_mfjs_tool_schema,
            context_window: input.context_window,
            input_format: input.input_format.map(ModelInputFormatConfig::new),
            output_format: input.output_format.map(ModelOutputFormatConfig::new),
            supports_tool_call: input.supports_tool_call,
            supports_json_schema_output: input.supports_json_schema_output,
            supports_native_web_search: input.supports_native_web_search,
            supports_mid_conversation_system: input.supports_mid_conversation_system,
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> ModelPropertiesConfigInput {
        ModelPropertiesConfigInput {
            requires_mfjs_tool_schema: self.requires_mfjs_tool_schema,
            context_window: self.context_window,
            input_format: self
                .input_format
                .as_ref()
                .map(ModelInputFormatConfig::to_json),
            output_format: self
                .output_format
                .as_ref()
                .map(ModelOutputFormatConfig::to_json),
            supports_tool_call: self.supports_tool_call,
            supports_json_schema_output: self.supports_json_schema_output,
            supports_native_web_search: self.supports_native_web_search,
            supports_mid_conversation_system: self.supports_mid_conversation_system,
        }
    }
}

impl ConfigOverlay for ModelPropertiesConfig {
    fn overlay(&self, next: &Self) -> Self {
        ModelPropertiesConfig {
            requires_mfjs_tool_schema: overlay_maybe(
                &self.requires_mfjs_tool_schema,
                &next.requires_mfjs_tool_schema,
            ),
            context_window: overlay_maybe(&self.context_window, &next.context_window),
            input_format: overlay_config(&self.input_format, &next.input_format),
            output_format: overlay_config(&self.output_format, &next.output_format),
            supports_tool_call: overlay_maybe(&self.supports_tool_call, &next.supports_tool_call),
            supports_json_schema_output: overlay_maybe(
                &self.supports_json_schema_output,
                &next.supports_json_schema_output,
            ),
            supports_native_web_search: overlay_maybe(
                &self.supports_native_web_search,
                &next.supports_native_web_search,
            ),
            supports_mid_conversation_system: overlay_maybe(
                &self.supports_mid_conversation_system,
                &next.supports_mid_conversation_system,
            ),
        }
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        validate_config_schema(
            &complete_model_properties_data_schema(),
            &json_of(&self.to_json()),
            path,
            false,
        )
    }
}

/// The type inferred from `modelOptionSpecsDataSchema`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOptionSpecsConfigInput {
    /// The reasoning level spec.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub reasoning_level: Maybe<EnumOptionSpecConfigInput>,
    /// The output token limit spec.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub max_output_tokens: Maybe<LimitOptionSpecConfigInput>,
}

/// The sparse option specs of a model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelOptionSpecsConfig {
    /// The reasoning level spec.
    pub reasoning_level: Maybe<EnumOptionSpecConfig>,
    /// The output token limit spec.
    pub max_output_tokens: Maybe<LimitOptionSpecConfig>,
}

impl ModelOptionSpecsConfig {
    /// `new ModelOptionSpecsConfig(input)`.
    pub fn new(input: ModelOptionSpecsConfigInput) -> Self {
        ModelOptionSpecsConfig {
            reasoning_level: input.reasoning_level.map(EnumOptionSpecConfig::new),
            max_output_tokens: input.max_output_tokens.map(LimitOptionSpecConfig::new),
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> ModelOptionSpecsConfigInput {
        ModelOptionSpecsConfigInput {
            reasoning_level: self
                .reasoning_level
                .as_ref()
                .map(EnumOptionSpecConfig::to_json),
            max_output_tokens: self
                .max_output_tokens
                .as_ref()
                .map(LimitOptionSpecConfig::to_json),
        }
    }
}

impl ConfigOverlay for ModelOptionSpecsConfig {
    fn overlay(&self, next: &Self) -> Self {
        ModelOptionSpecsConfig {
            reasoning_level: overlay_config(&self.reasoning_level, &next.reasoning_level),
            max_output_tokens: overlay_config(&self.max_output_tokens, &next.max_output_tokens),
        }
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        validate_config_schema(
            &complete_model_option_specs_data_schema(),
            &json_of(&self.to_json()),
            path,
            true,
        )
    }
}

/// The constructor input of [`ModelConfig`] (the object with properties and option specs as
/// classes); the struct itself.
pub type ModelConfigInput = ModelConfig;

/// The type inferred from `modelConfigDataSchema`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelConfigObject {
    /// Whether the model is enabled.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub enabled: Maybe<bool>,
    /// The properties.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub properties: Maybe<ModelPropertiesConfigInput>,
    /// The option specs.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub option_specs: Maybe<ModelOptionSpecsConfigInput>,
}

/// The configuration of one model (a sparse layer or the overlaid result).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelConfig {
    /// Whether the model is enabled.
    pub enabled: Maybe<bool>,
    /// The properties.
    pub properties: Maybe<ModelPropertiesConfig>,
    /// The option specs.
    pub option_specs: Maybe<ModelOptionSpecsConfig>,
}

impl ModelConfig {
    /// The empty configuration.
    pub fn empty() -> Self {
        ModelConfig::default()
    }

    /// The configuration of parsed data.
    pub fn from_data(config: &ModelConfigObject) -> Self {
        ModelConfig {
            enabled: config.enabled,
            properties: config.properties.clone().map(ModelPropertiesConfig::new),
            option_specs: config.option_specs.clone().map(ModelOptionSpecsConfig::new),
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> ModelConfigObject {
        ModelConfigObject {
            enabled: self.enabled,
            properties: self.properties.as_ref().map(ModelPropertiesConfig::to_json),
            option_specs: self
                .option_specs
                .as_ref()
                .map(ModelOptionSpecsConfig::to_json),
        }
    }
}

impl ConfigOverlay for ModelConfig {
    fn overlay(&self, next: &Self) -> Self {
        ModelConfig {
            enabled: overlay_maybe(&self.enabled, &next.enabled),
            properties: overlay_config(&self.properties, &next.properties),
            option_specs: overlay_config(&self.option_specs, &next.option_specs),
        }
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        validate_config_schema(
            &complete_model_config_data_schema(),
            &json_of(&self.to_json()),
            path,
            false,
        )
    }
}

/// A rule for one model of one provider (smart or manual).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderModelConfigRule {
    /// The provider.
    pub provider_id: String,
    /// The model.
    pub model_id: String,
    /// The configuration the rule overlays.
    pub config: ModelConfig,
}

/// A manual rule for one model of one provider (same identity as the smart one).
pub type ManualProviderModelConfigRule = ProviderModelConfigRule;

/// A rule for one model of one provider template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateModelConfigRule {
    /// The template.
    pub template_id: String,
    /// The model.
    pub model_id: String,
    /// The configuration the rule overlays.
    pub config: ModelConfig,
}

/// A rule by a pattern over the model id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelMatchConfigRule {
    /// The pattern over the model id.
    pub model_match: String,
    /// The configuration the rule overlays.
    pub config: ModelConfig,
}

/// A rule by model id and API type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelApiMatchConfigRule {
    /// The pattern over the model id.
    pub model_match: String,
    /// The configuration the rule overlays.
    pub config: ModelConfig,
    /// The pattern over the API type.
    pub api_type_match: String,
}

/// A rule by model id, base URL and API type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSiteMatchConfigRule {
    /// The pattern over the model id.
    pub model_match: String,
    /// The configuration the rule overlays.
    pub config: ModelConfig,
    /// The pattern over the normalized base URL.
    pub base_url_match: String,
    /// The pattern over the API type.
    pub api_type_match: Option<String>,
}

/// The `type` only names the source layer of an in-memory execution rule and is never written
/// to a configuration file; grouping can no longer guess from which fields are present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelConfigRule {
    /// `"provider-model"`
    ProviderModel(ProviderModelConfigRule),
    /// `"manual-provider-model"`
    ManualProviderModel(ManualProviderModelConfigRule),
    /// `"template-model"`
    TemplateModel(TemplateModelConfigRule),
    /// `"model"`
    Model(ModelMatchConfigRule),
    /// `"model-api"`
    ModelApi(ModelApiMatchConfigRule),
    /// `"provider-site"`
    ProviderSite(ProviderSiteMatchConfigRule),
}

impl ModelConfigRule {
    /// The rule's `type`.
    pub fn type_str(&self) -> &'static str {
        match self {
            ModelConfigRule::ProviderModel(_) => "provider-model",
            ModelConfigRule::ManualProviderModel(_) => "manual-provider-model",
            ModelConfigRule::TemplateModel(_) => "template-model",
            ModelConfigRule::Model(_) => "model",
            ModelConfigRule::ModelApi(_) => "model-api",
            ModelConfigRule::ProviderSite(_) => "provider-site",
        }
    }

    /// The configuration the rule overlays.
    pub fn config(&self) -> &ModelConfig {
        match self {
            ModelConfigRule::ProviderModel(rule) | ModelConfigRule::ManualProviderModel(rule) => {
                &rule.config
            }
            ModelConfigRule::TemplateModel(rule) => &rule.config,
            ModelConfigRule::Model(rule) => &rule.config,
            ModelConfigRule::ModelApi(rule) => &rule.config,
            ModelConfigRule::ProviderSite(rule) => &rule.config,
        }
    }

    /// The identity of an exact rule (`provider-model` / `manual-provider-model`).
    pub fn as_exact(&self) -> Option<&ProviderModelConfigRule> {
        match self {
            ModelConfigRule::ProviderModel(rule) | ModelConfigRule::ManualProviderModel(rule) => {
                Some(rule)
            }
            _ => None,
        }
    }

    /// True for a `manual-provider-model` rule.
    pub fn is_manual(&self) -> bool {
        matches!(self, ModelConfigRule::ManualProviderModel(_))
    }

    /// The identity fields of the rule followed by its configuration, in the key order of its
    /// rule schema (`{ ...identity, config: config.toJSON() }`).
    fn to_data(&self) -> Value {
        let mut data = Map::new();
        let mut put = |key: &str, value: Value| {
            data.insert(key.to_string(), value);
        };
        let config = json_of(&self.config().to_json());
        match self {
            ModelConfigRule::ProviderModel(rule) | ModelConfigRule::ManualProviderModel(rule) => {
                put("modelId", Value::String(rule.model_id.clone()));
                put("config", config);
                put("providerId", Value::String(rule.provider_id.clone()));
            }
            ModelConfigRule::TemplateModel(rule) => {
                put("templateId", Value::String(rule.template_id.clone()));
                put("modelId", Value::String(rule.model_id.clone()));
                put("config", config);
            }
            ModelConfigRule::Model(rule) => {
                put("modelMatch", Value::String(rule.model_match.clone()));
                put("config", config);
            }
            ModelConfigRule::ModelApi(rule) => {
                put("modelMatch", Value::String(rule.model_match.clone()));
                put("config", config);
                put("apiTypeMatch", Value::String(rule.api_type_match.clone()));
            }
            ModelConfigRule::ProviderSite(rule) => {
                put("modelMatch", Value::String(rule.model_match.clone()));
                put("config", config);
                put("baseUrlMatch", Value::String(rule.base_url_match.clone()));
                if let Some(api_type_match) = &rule.api_type_match {
                    put("apiTypeMatch", Value::String(api_type_match.clone()));
                }
            }
        }
        Value::Object(data)
    }
}

/// What a rule resolution matches against.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelConfigRuleResolutionInput {
    /// The provider.
    pub provider_id: String,
    /// The template of the provider.
    pub template_id: Option<String>,
    /// The model.
    pub model_id: String,
    /// The API type of the provider.
    pub api_type: Option<String>,
    /// The base URL of the provider.
    pub base_url: Option<String>,
}

/// The ordered model configuration rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelConfigRules {
    rules: Vec<ModelConfigRule>,
}

impl ModelConfigRules {
    /// `new ModelConfigRules(rules)`.
    pub fn new(rules: Vec<ModelConfigRule>) -> Self {
        ModelConfigRules { rules }
    }

    /// No rule.
    pub fn empty() -> Self {
        ModelConfigRules::default()
    }

    /// Built-in keeps its layers and the order inside each group; personal only contributes the
    /// ordinary and manual exact rules.
    pub fn compose_effective(builtin: &ModelConfigRules, personal: &ModelConfigRules) -> Self {
        let mut rules = builtin.rules.clone();
        rules.extend(
            personal
                .rules
                .iter()
                .filter(|rule| rule.as_exact().is_some())
                .cloned(),
        );
        ModelConfigRules { rules }
    }

    /// The rules in order.
    pub fn rules(&self) -> &[ModelConfigRule] {
        &self.rules
    }

    /// The configuration that the matching rules produce, overlaid in order.
    pub fn resolve(
        &self,
        input: &ModelConfigRuleResolutionInput,
    ) -> Result<ModelConfig, ProviderConfigError> {
        let mut result = ModelConfig::empty();
        let base_url = input
            .base_url
            .as_deref()
            .and_then(normalize_base_url_for_rule_match);
        for rule in &self.rules {
            match rule {
                ModelConfigRule::ProviderModel(exact)
                | ModelConfigRule::ManualProviderModel(exact) => {
                    if exact.provider_id != input.provider_id || exact.model_id != input.model_id {
                        continue;
                    }
                    // A manual rule demands every editable leaf, so it can overlay directly;
                    // the system leaves keep coming from the rules of the current identity.
                    // Clearing the whole baseline would lose the system mapping and force the UI
                    // to copy the hidden configuration of the old model into the personal rule.
                    let base = if rule.is_manual() {
                        ModelConfig::from_data(&clear_manual_model_config(&result.to_json())?)
                    } else {
                        result
                    };
                    result = base.overlay(&exact.config);
                }
                ModelConfigRule::TemplateModel(template) => {
                    if input.template_id.as_deref() == Some(template.template_id.as_str())
                        && template.model_id == input.model_id
                    {
                        result = result.overlay(&template.config);
                    }
                }
                ModelConfigRule::Model(matched) => {
                    // Only the matching of recommended rules is relaxed; the model id of the
                    // real request is unchanged.
                    if matches_rule(&matched.model_match, &input.model_id, true) {
                        result = result.overlay(&matched.config);
                    }
                }
                ModelConfigRule::ModelApi(matched) => {
                    if !matches_rule(&matched.model_match, &input.model_id, true) {
                        continue;
                    }
                    let api_matches = input.api_type.as_deref().is_some_and(|api_type| {
                        matches_rule(&matched.api_type_match, api_type, false)
                    });
                    if api_matches {
                        result = result.overlay(&matched.config);
                    }
                }
                ModelConfigRule::ProviderSite(matched) => {
                    if !matches_rule(&matched.model_match, &input.model_id, true) {
                        continue;
                    }
                    if let Some(api_type_match) = &matched.api_type_match {
                        let api_matches = input
                            .api_type
                            .as_deref()
                            .is_some_and(|api_type| matches_rule(api_type_match, api_type, false));
                        if !api_matches {
                            continue;
                        }
                    }
                    let site_matches = base_url.as_deref().is_some_and(|base_url| {
                        matches_rule(&matched.base_url_match, base_url, false)
                    });
                    if site_matches {
                        result = result.overlay(&matched.config);
                    }
                }
            }
        }
        Ok(result)
    }

    /// Sets the exact rule of one model; `use_recommended_config` decides between the smart and
    /// the manual form (absent: keep the form of the existing rule).
    pub fn set_exact(
        &self,
        provider_id: &str,
        model_id: &str,
        config: ModelConfig,
        use_recommended_config: Option<bool>,
    ) -> Result<ModelConfigRules, ProviderConfigError> {
        let previous = self.get_exact_rule(provider_id, model_id);
        let manual = match use_recommended_config {
            None => previous.is_some_and(ModelConfigRule::is_manual),
            Some(recommended) => !recommended,
        };
        // Saving reuses the whole rule schema instead of a second "complete but ignoring
        // enabled" check.
        let mut data = Map::new();
        data.insert(
            "providerId".to_string(),
            Value::String(provider_id.to_string()),
        );
        data.insert("modelId".to_string(), Value::String(model_id.to_string()));
        data.insert("config".to_string(), json_of(&config.to_json()));
        let schema = if manual {
            manual_provider_model_config_rule_schema()
        } else {
            provider_model_config_rule_schema()
        };
        schema.parse(&Value::Object(data))?;
        let identity = ProviderModelConfigRule {
            provider_id: provider_id.to_string(),
            model_id: model_id.to_string(),
            config,
        };
        let replacement = if manual {
            ModelConfigRule::ManualProviderModel(identity)
        } else {
            ModelConfigRule::ProviderModel(identity)
        };
        let mut result: Vec<ModelConfigRule> = Vec::new();
        let mut replaced = false;
        for rule in &self.rules {
            if is_exact_for(rule, provider_id, model_id) {
                if !replaced {
                    result.push(replacement.clone());
                }
                replaced = true;
            } else {
                result.push(rule.clone());
            }
        }
        if !replaced {
            result.push(replacement);
        }
        Ok(ModelConfigRules::new(result))
    }

    /// Removes the exact rules of one model.
    pub fn delete_exact(&self, provider_id: &str, model_id: &str) -> ModelConfigRules {
        ModelConfigRules::new(
            self.rules
                .iter()
                .filter(|rule| !is_exact_for(rule, provider_id, model_id))
                .cloned()
                .collect(),
        )
    }

    /// Moves the exact rules of a model to a new model id.
    pub fn rename_exact_model(
        &self,
        provider_id: &str,
        current_model_id: &str,
        next_model_id: &str,
    ) -> ModelConfigRules {
        if current_model_id == next_model_id {
            return self.clone();
        }
        ModelConfigRules::new(
            self.rules
                .iter()
                .map(|rule| match rule {
                    ModelConfigRule::ProviderModel(exact)
                        if exact.provider_id == provider_id
                            && exact.model_id == current_model_id =>
                    {
                        ModelConfigRule::ProviderModel(ProviderModelConfigRule {
                            model_id: next_model_id.to_string(),
                            ..exact.clone()
                        })
                    }
                    ModelConfigRule::ManualProviderModel(exact)
                        if exact.provider_id == provider_id
                            && exact.model_id == current_model_id =>
                    {
                        ModelConfigRule::ManualProviderModel(ProviderModelConfigRule {
                            model_id: next_model_id.to_string(),
                            ..exact.clone()
                        })
                    }
                    other => other.clone(),
                })
                .collect(),
        )
    }

    /// Removes every exact rule of a provider.
    pub fn delete_exact_for_provider(&self, provider_id: &str) -> ModelConfigRules {
        ModelConfigRules::new(
            self.rules
                .iter()
                .filter(|rule| {
                    rule.as_exact()
                        .is_none_or(|exact| exact.provider_id != provider_id)
                })
                .cloned()
                .collect(),
        )
    }

    /// The exact configurations of one model overlaid in order.
    pub fn get_exact(&self, provider_id: &str, model_id: &str) -> Option<ModelConfig> {
        let mut result: Option<ModelConfig> = None;
        for rule in &self.rules {
            if !is_exact_for(rule, provider_id, model_id) {
                continue;
            }
            result = Some(match result {
                Some(current) => current.overlay(rule.config()),
                None => rule.config().clone(),
            });
        }
        result
    }

    /// The last exact rule of one model (a `ProviderModel` or `ManualProviderModel` variant).
    pub fn get_exact_rule(&self, provider_id: &str, model_id: &str) -> Option<&ModelConfigRule> {
        self.rules
            .iter()
            .rev()
            .find(|rule| is_exact_for(rule, provider_id, model_id))
    }

    /// The rules of the ZCode Built-in configuration file.
    pub fn to_zcode_builtin_json(
        &self,
    ) -> Result<BuiltinModelConfigRulesData, ProviderConfigError> {
        let mut data = Map::new();
        data.insert("modelRules".to_string(), self.collect("model"));
        data.insert("modelApiRules".to_string(), self.collect("model-api"));
        data.insert(
            "providerSiteRules".to_string(),
            self.collect("provider-site"),
        );
        data.insert(
            "templateModelRules".to_string(),
            self.collect("template-model"),
        );
        data.insert(
            "builtinProviderModelRules".to_string(),
            self.collect("provider-model"),
        );
        let parsed = builtin_model_config_rules_schema().parse(&Value::Object(data))?;
        Ok(zc_schema::typed::from_value(parsed)?)
    }

    /// The rules of the personal configuration file.
    pub fn to_personal_json(&self) -> Result<PersonalModelConfigRulesData, ProviderConfigError> {
        // Complete rules are checked again at the encoding boundary, so an incomplete manual
        // value that was constructed directly is never written to the file.
        let mut data = Map::new();
        data.insert(
            "providerModelRules".to_string(),
            self.collect("provider-model"),
        );
        data.insert(
            "manualProviderModelRules".to_string(),
            self.collect("manual-provider-model"),
        );
        let parsed = personal_model_config_rules_schema().parse(&Value::Object(data))?;
        Ok(zc_schema::typed::from_value(parsed)?)
    }

    /// `toJSON()`: the Built-in form plus the manual rules.
    pub fn to_json(&self) -> Result<Value, ProviderConfigError> {
        let mut value = json_of(&self.to_zcode_builtin_json()?);
        if let Value::Object(map) = &mut value {
            map.insert(
                "manualProviderModelRules".to_string(),
                self.collect("manual-provider-model"),
            );
        }
        Ok(value)
    }

    fn collect(&self, type_: &str) -> Value {
        Value::Array(
            self.rules
                .iter()
                .filter(|rule| rule.type_str() == type_)
                .map(ModelConfigRule::to_data)
                .collect(),
        )
    }
}

fn is_exact_for(rule: &ModelConfigRule, provider_id: &str, model_id: &str) -> bool {
    rule.as_exact()
        .is_some_and(|exact| exact.provider_id == provider_id && exact.model_id == model_id)
}

type RegexCache = Mutex<HashMap<(String, bool), Option<Arc<JsRegex>>>>;

fn compiled_rule(pattern: &str, ignore_case: bool) -> Option<Arc<JsRegex>> {
    static CACHE: OnceLock<RegexCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (pattern.to_string(), ignore_case);
    if let Some(found) = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&key)
    {
        return found.clone();
    }
    let compiled = JsRegex::new(
        &format!("^(?:{pattern})$"),
        if ignore_case { "i" } else { "" },
    )
    .ok()
    .map(Arc::new);
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(key, compiled.clone());
    compiled
}

fn matches_rule(pattern: &str, value: &str, ignore_case: bool) -> bool {
    compiled_rule(pattern, ignore_case).is_some_and(|regex| regex.is_match(value))
}

fn normalize_base_url_for_rule_match(value: &str) -> Option<String> {
    // Host case, the default port and trailing slashes must not change which configuration
    // matches; the URL parser keeps the case of path and query.
    let parsed = Url::parse(value).ok()?;
    let suffix = format!("{}{}", parsed.search(), parsed.hash());
    let serialized = parsed.href();
    let endpoint = &serialized[..serialized.len() - suffix.len()];
    Some(format!("{}{suffix}", endpoint.trim_end_matches('/')))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config(value: Value) -> ModelConfig {
        ModelConfig::from_data(&serde_json::from_value(value).expect("model config data decodes"))
    }

    fn input(model_id: &str, base_url: Option<&str>) -> ModelConfigRuleResolutionInput {
        ModelConfigRuleResolutionInput {
            provider_id: "p".to_string(),
            template_id: Some("t".to_string()),
            model_id: model_id.to_string(),
            api_type: Some("openai-chat-completions".to_string()),
            base_url: base_url.map(str::to_string),
        }
    }

    #[test]
    fn base_urls_are_normalized_for_matching() {
        let cases = [
            (
                "HTTPS://Example.COM:443/v1/",
                Some("https://example.com/v1"),
            ),
            ("https://example.com", Some("https://example.com")),
            (
                "https://example.com/A//?q=1#h",
                Some("https://example.com/A?q=1#h"),
            ),
            ("not a url", None),
        ];
        for (raw, expected) in cases {
            assert_eq!(
                normalize_base_url_for_rule_match(raw).as_deref(),
                expected,
                "{raw}"
            );
        }
    }

    #[test]
    fn rules_overlay_in_order_and_match_case_insensitively() {
        let rules = ModelConfigRules::new(vec![
            ModelConfigRule::Model(ModelMatchConfigRule {
                model_match: "glm-.*".to_string(),
                config: config(json!({"enabled": true, "properties": {"contextWindow": 1000}})),
            }),
            ModelConfigRule::ProviderSite(ProviderSiteMatchConfigRule {
                model_match: ".*".to_string(),
                config: config(json!({"properties": {"contextWindow": 2000}})),
                base_url_match: "https://example\\.com/v1".to_string(),
                api_type_match: Some("openai-.*".to_string()),
            }),
            ModelConfigRule::TemplateModel(TemplateModelConfigRule {
                template_id: "t".to_string(),
                model_id: "GLM-5".to_string(),
                config: config(json!({"properties": {"supportsToolCall": true}})),
            }),
        ]);
        let resolved = rules
            .resolve(&input("GLM-5", Some("https://EXAMPLE.com/v1/")))
            .expect("resolution succeeds");
        assert_eq!(
            serde_json::to_value(resolved.to_json()).expect("config encodes"),
            json!({"enabled": true, "properties": {"contextWindow": 2000, "supportsToolCall": true}})
        );
        let elsewhere = rules
            .resolve(&input("glm-5", Some("https://other.example/v1")))
            .expect("resolution succeeds");
        assert_eq!(
            serde_json::to_value(elsewhere.to_json()).expect("config encodes"),
            json!({"enabled": true, "properties": {"contextWindow": 1000}})
        );
    }

    #[test]
    fn set_exact_replaces_in_place_and_keeps_the_manual_form() {
        let rules = ModelConfigRules::empty()
            .set_exact("p", "m", config(json!({"enabled": true})), None)
            .expect("a smart rule saves");
        assert_eq!(rules.rules().len(), 1);
        assert_eq!(rules.rules()[0].type_str(), "provider-model");
        let renamed = rules.rename_exact_model("p", "m", "n");
        assert!(renamed.get_exact("p", "n").is_some());
        assert!(renamed.get_exact("p", "m").is_none());
        let error = rules
            .set_exact("p", "m", config(json!({"enabled": true})), Some(false))
            .expect_err("an incomplete manual rule is refused");
        assert!(matches!(error, ProviderConfigError::Schema(_)));
        assert!(rules.delete_exact_for_provider("p").rules().is_empty());
    }

    #[test]
    fn personal_json_follows_the_rule_schema_key_order() {
        let rules = ModelConfigRules::empty()
            .set_exact("p", "m", config(json!({"enabled": false})), None)
            .expect("a smart rule saves");
        assert_eq!(
            serde_json::to_string(&rules.to_personal_json().expect("rules encode"))
                .expect("rules serialize"),
            r#"{"providerModelRules":[{"modelId":"m","config":{"enabled":false},"providerId":"p"}],"manualProviderModelRules":[]}"#
        );
    }
}
