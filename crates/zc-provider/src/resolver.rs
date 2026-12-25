//! Port of `packages/provider/src/resolver.ts`: the resolver that overlays the Built-in, account,
//! template and personal layers into the settings view and the registry providers, with the
//! registry's proof of complete configuration types.
//!
//! Differences from the TypeScript:
//! - The intersection types `RegistryProviderConfig = ProviderConfig & complete data` and
//!   `RegistryModelConfig` are structs holding the configuration class and the complete data
//!   decoded from it ([`RegistryProviderConfig::complete`]); they are only built by
//!   [`create_registry_provider_config`] / [`create_registry_model_config`] after validation.
//! - `RegistryConfigResult<T>` is `Result<T, Vec<ConfigValidationIssue>>`.
//! - `resolve` returns `Result`: resolving the model rules re-parses a manual configuration, and
//!   the TypeScript throws when the registry completeness check disagrees.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_shared::model_config::{ModelOptionSpecsData, ModelPropertiesData};

use crate::account_provider_state::AccountProviderStates;
use crate::config::model_config::{ModelConfig, ModelConfigRuleResolutionInput, ModelConfigRules};
use crate::config::provider_config::{
    ApiKeyAccessType, ProviderApiType, ProviderConfig, ProviderConfigMap, ProviderGroup,
    ProviderLogoRef, ProviderTemplateMap, ProviderVisibility, ZhipuAccountAccessType,
    ZhipuAccountMode, ZhipuAccountType, json_of,
};
use crate::config::schema_validation::ProviderConfigError;
use crate::config_overlay::{ConfigOverlay, ConfigValidationIssue, ConfigValidationIssueCode};
use crate::owned_order::resolve_owned_order;

/// The complete API key access of a registry provider. Its debug text says only that the key is
/// there, and cuts the address.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryApiKeyAccessObject {
    /// The access type.
    #[serde(rename = "type")]
    pub type_: ApiKeyAccessType,
    /// The API key (present and not blank).
    pub api_key: String,
    /// Where the user manages the key.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub api_key_management_url: Maybe<String>,
}

impl std::fmt::Debug for RegistryApiKeyAccessObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let url = crate::config::provider_config::cut_address(&self.api_key_management_url);
        f.debug_struct("RegistryApiKeyAccessObject")
            .field("type_", &self.type_)
            .field("api_key", &"present")
            .field("api_key_management_url", &url)
            .finish()
    }
}

/// The complete account access of a registry provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryZhipuAccountAccessObject {
    /// `"zhipu-account"`.
    #[serde(rename = "type")]
    pub type_: ZhipuAccountAccessType,
    /// The account.
    pub account_type: ZhipuAccountType,
    /// The access class.
    pub mode: ZhipuAccountMode,
    /// Whether the account holds the entitlement.
    pub entitled: bool,
}

/// `RegistryProviderAccessConfig`: the complete access of a registry provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RegistryProviderAccessObject {
    /// `api-key` or `zhipu-coding-plan-api-key`.
    ApiKey(RegistryApiKeyAccessObject),
    /// `zhipu-account`.
    ZhipuAccount(RegistryZhipuAccountAccessObject),
}

impl RegistryProviderAccessObject {
    /// `access.type`.
    pub fn type_str(&self) -> &'static str {
        match self {
            RegistryProviderAccessObject::ApiKey(access) => access.type_.as_str(),
            RegistryProviderAccessObject::ZhipuAccount(_) => "zhipu-account",
        }
    }
}

/// The complete API of a registry provider. Its debug text cuts the address and names the values
/// of the headers by their lengths.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryProviderApiObject {
    /// The wire protocol.
    #[serde(rename = "type")]
    pub type_: ProviderApiType,
    /// The base URL (a valid URL).
    pub base_url: String,
    /// Extra request headers.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub headers: Maybe<Map<String, Value>>,
}

impl std::fmt::Debug for RegistryProviderApiObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let headers = self.headers.as_ref();
        f.debug_struct("RegistryProviderApiObject")
            .field("type_", &self.type_)
            .field(
                "base_url",
                &zc_net::url::address_for_message(&self.base_url),
            )
            .field(
                "headers",
                &headers.map(crate::config::provider_config::HeaderLengths),
            )
            .finish()
    }
}

/// The type inferred from `completeProviderConfigDataSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryProviderConfigObject {
    /// The provider family.
    pub group: ProviderGroup,
    /// The logo.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub logo: Maybe<ProviderLogoRef>,
    /// The access.
    pub access: RegistryProviderAccessObject,
    /// The API.
    pub api: RegistryProviderApiObject,
    /// The Built-in members.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub builtin_model_ids: Maybe<Vec<String>>,
    /// The personal members.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub personal_model_ids: Maybe<Vec<String>>,
    /// The member order.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub model_order: Maybe<Vec<String>>,
    /// Whether the provider is shown.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub visibility: Maybe<ProviderVisibility>,
}

/// A provider configuration proven complete.
#[derive(Debug, Clone, PartialEq)]
pub struct RegistryProviderConfig {
    config: ProviderConfig,
    complete: RegistryProviderConfigObject,
}

impl RegistryProviderConfig {
    /// The configuration class.
    pub fn config(&self) -> &ProviderConfig {
        &self.config
    }

    /// The complete data of the configuration.
    pub fn complete(&self) -> &RegistryProviderConfigObject {
        &self.complete
    }
}

/// The registry form of a provider configuration (`null` headers and member lists are left
/// out, an explicit `null` logo or visibility is kept, as the TypeScript spreads them).
pub fn serialize_registry_provider_config(
    config: &RegistryProviderConfig,
) -> RegistryProviderConfigObject {
    let complete = &config.complete;
    let present = |ids: &Maybe<Vec<String>>| match ids {
        Maybe::Value(ids) => Maybe::Value(ids.clone()),
        Maybe::Absent | Maybe::Null => Maybe::Absent,
    };
    RegistryProviderConfigObject {
        group: complete.group,
        logo: complete.logo.clone(),
        access: complete.access.clone(),
        api: RegistryProviderApiObject {
            type_: complete.api.type_,
            base_url: complete.api.base_url.clone(),
            headers: match &complete.api.headers {
                Maybe::Value(headers) => Maybe::Value(headers.clone()),
                Maybe::Absent | Maybe::Null => Maybe::Absent,
            },
        },
        builtin_model_ids: present(&complete.builtin_model_ids),
        personal_model_ids: present(&complete.personal_model_ids),
        model_order: present(&complete.model_order),
        visibility: complete.visibility,
    }
}

/// The type inferred from `completeModelConfigDataSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryModelConfigObject {
    /// Whether the model is enabled.
    pub enabled: bool,
    /// The complete properties.
    pub properties: ModelPropertiesData,
    /// The complete option specs.
    pub option_specs: ModelOptionSpecsData,
}

/// A model configuration proven complete.
#[derive(Debug, Clone, PartialEq)]
pub struct RegistryModelConfig {
    config: ModelConfig,
    complete: RegistryModelConfigObject,
}

impl RegistryModelConfig {
    /// The configuration class.
    pub fn config(&self) -> &ModelConfig {
        &self.config
    }

    /// The complete data of the configuration.
    pub fn complete(&self) -> &RegistryModelConfigObject {
        &self.complete
    }
}

/// The registry form of a model configuration.
pub fn serialize_registry_model_config(config: &RegistryModelConfig) -> RegistryModelConfigObject {
    config.complete.clone()
}

/// The registry's complete-type proof, or the issues that refuse it.
pub type RegistryConfigResult<T> = Result<T, Vec<ConfigValidationIssue>>;

fn decode_complete<T: serde::de::DeserializeOwned>(
    value: Value,
    path: &[String],
) -> RegistryConfigResult<T> {
    serde_json::from_value(value).map_err(|error| {
        vec![ConfigValidationIssue {
            code: ConfigValidationIssueCode::InvalidConfig,
            path: path.to_vec(),
            message: error.to_string(),
        }]
    })
}

/// Proves a provider configuration complete (`path` defaults to `["provider"]`).
pub fn create_registry_provider_config(
    config: &ProviderConfig,
    path: Option<&[String]>,
) -> RegistryConfigResult<RegistryProviderConfig> {
    let default_path = ["provider".to_string()];
    let path = path.unwrap_or(&default_path);
    let issues = config.validate_complete(path);
    if !issues.is_empty() {
        return Err(issues);
    }
    let complete = decode_complete(json_of(&config.to_json()), path)?;
    Ok(RegistryProviderConfig {
        config: config.clone(),
        complete,
    })
}

/// Proves a model configuration complete (`path` defaults to `["model"]`).
pub fn create_registry_model_config(
    config: &ModelConfig,
    path: Option<&[String]>,
) -> RegistryConfigResult<RegistryModelConfig> {
    let default_path = ["model".to_string()];
    let path = path.unwrap_or(&default_path);
    let issues = config.validate_complete(path);
    if !issues.is_empty() {
        return Err(issues);
    }
    let complete = decode_complete(json_of(&config.to_json()), path)?;
    Ok(RegistryModelConfig {
        config: config.clone(),
        complete,
    })
}

/// The layers the resolver overlays.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProviderConfigResolverInput {
    /// The Built-in providers.
    pub zcode_builtin_providers: ProviderConfigMap,
    /// The Built-in templates.
    pub zcode_builtin_provider_templates: Option<ProviderTemplateMap>,
    /// The personal providers.
    pub personal_providers: ProviderConfigMap,
    /// The Built-in model rules.
    pub zcode_builtin_model_rules: ModelConfigRules,
    /// The personal model rules.
    pub personal_models: ModelConfigRules,
    /// The account overlays.
    pub account_providers: ProviderConfigMap,
    /// The live account states.
    pub account_states: Option<AccountProviderStates>,
    /// The user's provider order.
    pub personal_provider_order: Option<Vec<String>>,
}

/// Which layer owns a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ResolvedModelSource {
    /// `"builtin"`
    #[serde(rename = "builtin")]
    Builtin,
    /// `"personal"`
    #[serde(rename = "personal")]
    Personal,
}

/// A model of the settings view (`kind: "candidate"`).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedProviderModelCandidate {
    /// The model.
    pub model_id: String,
    /// Which layer owns the model.
    pub source: ResolvedModelSource,
    /// The effective configuration.
    pub config: ModelConfig,
    /// The configuration from the Built-in rules only.
    pub effective_builtin_config: ModelConfig,
    /// What keeps the model from the registry.
    pub issues: Vec<ConfigValidationIssue>,
    /// The model is enabled.
    pub enabled: bool,
    /// The model can execute.
    pub executable: bool,
    /// The model can be selected.
    pub selectable: bool,
}

impl ResolvedProviderModelCandidate {
    /// `kind`.
    pub const KIND: &'static str = "candidate";
}

/// A model of the settings view.
pub type ResolvedProviderModel = ResolvedProviderModelCandidate;

/// A provider of the settings view.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedProvider {
    /// The template of the provider.
    pub template_id: Option<String>,
    /// The instance name.
    pub provider_name: Maybe<String>,
    /// The provider is enabled.
    pub enabled: bool,
    /// The provider.
    pub provider_id: String,
    /// The effective configuration.
    pub config: ProviderConfig,
    /// The template's configuration.
    pub template_config: Option<ProviderConfig>,
    /// The configuration of the Built-in layers alone.
    pub effective_builtin_config: Option<ProviderConfig>,
    /// What keeps the provider from the registry.
    pub provider_issues: Vec<ConfigValidationIssue>,
    /// The models.
    pub models: Vec<ResolvedProviderModel>,
}

/// An executable model of the registry.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderModel {
    /// The model.
    pub model_id: String,
    /// The complete configuration.
    pub config: RegistryModelConfig,
}

/// An executable provider of the registry.
#[derive(Debug, Clone, PartialEq)]
pub struct Provider {
    /// The template of the provider.
    pub template_id: Option<String>,
    /// The instance name.
    pub provider_name: Maybe<String>,
    /// The provider.
    pub provider_id: String,
    /// The complete configuration.
    pub config: RegistryProviderConfig,
    /// The executable models.
    pub models: Vec<ProviderModel>,
}

/// What a resolution produces.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderConfigResolution {
    /// The Built-in providers with account and template layers.
    pub effective_builtin_providers: ProviderConfigMap,
    /// Every provider with every layer.
    pub effective_providers: ProviderConfigMap,
    /// The settings view.
    pub resolved_providers: Vec<ResolvedProvider>,
    /// The registry providers.
    pub registry_providers: Vec<Provider>,
    /// Every issue.
    pub issues: Vec<ConfigValidationIssue>,
}

/// The layer resolver.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProviderConfigResolver;

impl ProviderConfigResolver {
    /// A resolver.
    pub fn new() -> Self {
        ProviderConfigResolver
    }

    /// Overlays the layers.
    pub fn resolve(
        &self,
        input: &ProviderConfigResolverInput,
    ) -> Result<ProviderConfigResolution, ProviderConfigError> {
        let account_providers = ProviderConfigMap::from_entries(
            input
                .account_providers
                .entries()
                .into_iter()
                .filter(|(provider_id, _)| input.zcode_builtin_providers.has(provider_id))
                .map(|(provider_id, config)| (provider_id, config.without_group())),
        )?;
        let concrete_builtin_providers = input.zcode_builtin_providers.overlay(&account_providers);
        let provider_templates = input.zcode_builtin_provider_templates.as_ref();
        let template_of = |template_id: &Maybe<String>| -> Option<ProviderConfig> {
            let template_id = template_id.value_ref().filter(|id| !id.is_empty())?;
            provider_templates
                .and_then(|templates| templates.get(template_id))
                .map(|template| template.config.clone())
        };
        let effective_builtin_providers =
            concrete_builtin_providers.map_configs(|concrete, _, rule| {
                match template_of(&rule.template_id) {
                    Some(template) => template.overlay(concrete),
                    None => concrete.clone(),
                }
            });
        let personal_providers = input
            .personal_providers
            .map_configs(|config, provider_id, _| {
                if effective_builtin_providers.has(provider_id) {
                    config.without_group()
                } else {
                    config.clone()
                }
            });
        let template_personal_providers =
            personal_providers.map_configs(|personal, provider_id, rule| {
                if effective_builtin_providers.has(provider_id) {
                    return personal.clone();
                }
                match template_of(&rule.template_id) {
                    Some(template) => template.overlay(personal),
                    None => personal.clone(),
                }
            });
        let effective_providers = effective_builtin_providers.overlay(&template_personal_providers);
        let effective_model_rules = ModelConfigRules::compose_effective(
            &input.zcode_builtin_model_rules,
            &input.personal_models,
        );
        let mut issues: Vec<ConfigValidationIssue> = Vec::new();
        let mut resolved_providers: Vec<ResolvedProvider> = Vec::new();
        let mut registry_providers: Vec<Provider> = Vec::new();

        for provider_id in resolve_provider_order(input, &effective_providers) {
            let Some(rule) = effective_providers.get_rule(&provider_id) else {
                continue;
            };
            let config = &rule.config;
            let provider_name = rule.provider_name.clone();
            // Accounts no longer support a global switch; an old override must not disable an
            // account that has no switch forever, while its other qualifications are still
            // checked.
            let enabled = config.zhipu_account_access().is_some() || rule.enabled.unwrap_or(true);
            let provider_path = vec!["providers".to_string(), provider_id.clone()];
            let registry_provider_result =
                create_registry_provider_config(config, Some(&provider_path));
            let mut provider_issues: Vec<ConfigValidationIssue> = match &registry_provider_result {
                Ok(_) => Vec::new(),
                Err(issues) => issues.clone(),
            };
            let template_id: Option<String> = rule.template_id.clone().value();
            let template_config = template_id
                .as_deref()
                .filter(|id| !id.is_empty())
                .and_then(|id| provider_templates.and_then(|templates| templates.get(id)))
                .map(|template| template.config.clone());
            if let Some(id) = template_id.as_deref().filter(|id| !id.is_empty())
                && template_config.is_none()
            {
                let mut path = provider_path.clone();
                path.push("templateId".to_string());
                provider_issues.push(ConfigValidationIssue {
                    code: ConfigValidationIssueCode::MissingTemplate,
                    path,
                    message: format!("Provider Template 不存在: {id}"),
                });
            }
            issues.extend(provider_issues.iter().cloned());
            let builtin_model_ids = config
                .builtin_model_ids
                .value_ref()
                .cloned()
                .unwrap_or_default();
            let personal_model_ids = config
                .personal_model_ids
                .value_ref()
                .cloned()
                .unwrap_or_default();
            let builtin_ids_in_order = unique_in_order(&builtin_model_ids);
            let builtin_ids: HashSet<&str> =
                builtin_ids_in_order.iter().map(String::as_str).collect();
            let personal_ids_in_order: Vec<String> = unique_in_order(&personal_model_ids)
                .into_iter()
                .filter(|model_id| !builtin_ids.contains(model_id.as_str()))
                .collect();
            let model_order = config.model_order.value_ref().cloned().unwrap_or_default();
            let ordered_model_ids =
                resolve_owned_order(&builtin_ids_in_order, &personal_ids_in_order, &model_order);
            let access_entitled = config
                .zhipu_account_access()
                .is_none_or(|access| access.entitled == Maybe::Value(true));
            // Account entitlement and the current connection are two things. A non-current
            // account keeps its settings display but publishes no model to the ordinary
            // registry. Off-Peak does not define `current` and keeps its own scheduling,
            // hiding and authentication rules.
            let account_current = input
                .account_states
                .as_ref()
                .and_then(|states| states.get(&provider_id))
                .and_then(|state| state.current)
                != Some(false);
            let provider_executable =
                enabled && access_entitled && account_current && provider_issues.is_empty();
            let api_type = config
                .api
                .value_ref()
                .and_then(|api| api.type_.value_ref())
                .map(|api_type| api_type.as_str().to_string());
            let base_url = config
                .api
                .value_ref()
                .and_then(|api| api.base_url.value_ref())
                .cloned();
            let hidden = config.visibility == Maybe::Value(ProviderVisibility::Hidden);
            let mut models: Vec<ResolvedProviderModel> = Vec::new();
            for model_id in ordered_model_ids {
                let resolution_input = ModelConfigRuleResolutionInput {
                    provider_id: provider_id.clone(),
                    template_id: template_id.clone(),
                    model_id: model_id.clone(),
                    api_type: api_type.clone(),
                    base_url: base_url.clone(),
                };
                let model_config = effective_model_rules.resolve(&resolution_input)?;
                let effective_builtin_config =
                    input.zcode_builtin_model_rules.resolve(&resolution_input)?;
                let mut model_path = provider_path.clone();
                model_path.push("models".to_string());
                model_path.push(model_id.clone());
                let model_issues =
                    match create_registry_model_config(&model_config, Some(&model_path)) {
                        Ok(_) => Vec::new(),
                        Err(issues) => issues,
                    };
                issues.extend(model_issues.iter().cloned());
                let model_enabled = model_config.enabled == Maybe::Value(true);
                let executable = provider_executable && model_enabled && model_issues.is_empty();
                let selectable = executable && !hidden;
                models.push(ResolvedProviderModelCandidate {
                    source: if builtin_ids.contains(model_id.as_str()) {
                        ResolvedModelSource::Builtin
                    } else {
                        ResolvedModelSource::Personal
                    },
                    model_id,
                    config: model_config,
                    effective_builtin_config,
                    issues: model_issues,
                    enabled: model_enabled,
                    executable,
                    selectable,
                });
            }

            resolved_providers.push(ResolvedProvider {
                provider_id: provider_id.clone(),
                enabled,
                provider_name: provider_name.clone(),
                template_id: template_id.clone(),
                config: config.clone(),
                template_config,
                effective_builtin_config: effective_builtin_providers.get(&provider_id).cloned(),
                provider_issues: provider_issues.clone(),
                models: models.clone(),
            });

            let Ok(registry_provider_config) = registry_provider_result else {
                continue;
            };
            if !provider_issues.is_empty() {
                continue;
            }
            let mut valid_models: Vec<ProviderModel> = Vec::new();
            for model in models.iter().filter(|model| model.executable) {
                let mut model_path = provider_path.clone();
                model_path.push("models".to_string());
                model_path.push(model.model_id.clone());
                let Ok(config) = create_registry_model_config(&model.config, Some(&model_path))
                else {
                    return Err(ProviderConfigError::Failed(format!(
                        "Registry Model 完整性结果不一致: {provider_id}/{}",
                        model.model_id
                    )));
                };
                valid_models.push(ProviderModel {
                    model_id: model.model_id.clone(),
                    config,
                });
            }
            if valid_models.is_empty() {
                continue;
            }
            registry_providers.push(Provider {
                provider_id: provider_id.clone(),
                provider_name,
                template_id,
                config: registry_provider_config,
                models: valid_models,
            });
        }

        Ok(ProviderConfigResolution {
            effective_builtin_providers,
            effective_providers,
            resolved_providers,
            registry_providers,
            issues,
        })
    }
}

fn unique_in_order(model_ids: &[String]) -> Vec<String> {
    let mut seen: HashSet<&str> = HashSet::new();
    model_ids
        .iter()
        .filter(|model_id| seen.insert(model_id.as_str()))
        .cloned()
        .collect()
}

fn resolve_provider_order(
    input: &ProviderConfigResolverInput,
    effective_providers: &ProviderConfigMap,
) -> Vec<String> {
    let family_ids: Vec<String> = effective_providers
        .keys()
        .into_iter()
        .filter(|provider_id| {
            matches!(
                effective_providers
                    .get(provider_id)
                    .and_then(|config| config.group.value_ref()),
                Some(ProviderGroup::ZaiFamily | ProviderGroup::BigmodelFamily)
            )
        })
        .collect();
    let family_set: HashSet<&str> = family_ids.iter().map(String::as_str).collect();
    let builtin_ids: Vec<String> = input
        .zcode_builtin_providers
        .keys()
        .into_iter()
        .filter(|provider_id| !family_set.contains(provider_id.as_str()))
        .collect();
    let builtin_set: HashSet<&str> = builtin_ids.iter().map(String::as_str).collect();
    let personal_ids: Vec<String> = input
        .personal_providers
        .keys()
        .into_iter()
        .filter(|provider_id| {
            !builtin_set.contains(provider_id.as_str())
                && !family_set.contains(provider_id.as_str())
        })
        .collect();
    let requested = input.personal_provider_order.clone().unwrap_or_default();
    let mut order = family_ids.clone();
    order.extend(resolve_owned_order(&builtin_ids, &personal_ids, &requested));
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::{
        parse_personal_provider_config_map, parse_zcode_builtin_model_config_rules,
    };
    use serde_json::json;

    #[test]
    fn the_debug_texts_of_registry_providers_hold_no_secret() {
        let secret = "invented-secret-0123";
        let address = format!("https://u:{secret}@example.com/v1?key={secret}");
        let cut = "\"https://example.com/v1?...\"";
        let access = || RegistryApiKeyAccessObject {
            type_: ApiKeyAccessType::ApiKey,
            api_key: secret.to_string(),
            api_key_management_url: Maybe::Value(address.clone()),
        };
        let access_part = format!("api_key: \"present\", api_key_management_url: Value({cut})");
        let api = |base_url: &str, headers: Maybe<Map<String, Value>>| {
            format!(
                "{:?}",
                RegistryProviderApiObject {
                    type_: ProviderApiType::OpenaiChatCompletions,
                    base_url: base_url.to_string(),
                    headers,
                }
            )
        };
        let headers = Map::from_iter([("KEY".to_string(), json!(secret))]);
        let cases = [
            (
                "RegistryApiKeyAccessObject",
                format!("{:?}", access()),
                access_part.clone(),
            ),
            (
                "RegistryProviderAccessObject, the holder",
                format!("{:?}", RegistryProviderAccessObject::ApiKey(access())),
                access_part,
            ),
            (
                "RegistryProviderApiObject.base_url",
                api(&address, Maybe::Absent),
                format!("base_url: {cut}, headers: Absent"),
            ),
            (
                "RegistryProviderApiObject.headers",
                api("u", Maybe::Value(headers)),
                "base_url: \"u\", headers: Value({\"KEY\": 20 bytes})".to_string(),
            ),
        ];
        let failed: Vec<&str> = cases
            .iter()
            .filter(|(_, text, part)| text.contains(secret) || !text.contains(part.as_str()))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(
            failed.is_empty(),
            "{} of {} cases failed: {failed:#?}",
            failed.len(),
            cases.len()
        );
    }

    fn complete_model_rules() -> ModelConfigRules {
        parse_zcode_builtin_model_config_rules(&json!({
            "modelRules": [{
                "modelMatch": ".*",
                "config": {
                    "enabled": true,
                    "properties": {
                        "requiresMfjsToolSchema": false,
                        "contextWindow": 128000,
                        "inputFormat": {
                            "supportsText": true, "supportsImage": false, "supportsVideo": false,
                            "supportsAudio": false, "supportsPdf": false
                        },
                        "outputFormat": {"supportsText": true},
                        "supportsToolCall": true,
                        "supportsJsonSchemaOutput": false,
                        "supportsNativeWebSearch": false,
                        "supportsMidConversationSystem": true
                    },
                    "optionSpecs": {
                        "reasoningLevel": {"values": ["high"], "map": "{'reasoning': {'effort': reasoningLevel}}"},
                        "maxOutputTokens": {"max": 8192, "map": "{'max_tokens': maxOutputTokens}"}
                    }
                }
            }],
            "modelApiRules": [],
            "providerSiteRules": [],
            "templateModelRules": [],
            "builtinProviderModelRules": []
        }))
        .expect("model rules parse")
    }

    #[test]
    fn complete_personal_provider_reaches_the_registry() {
        let personal = parse_personal_provider_config_map(&json!({"providerRules": [
            {
                "providerId": "personal:a",
                "providerName": "A",
                "config": {
                    "group": "standard-personal",
                    "access": {"type": "api-key", "apiKey": "sk"},
                    "api": {"type": "openai-chat-completions", "baseUrl": "https://a.example/v1"},
                    "personalModelIds": ["m1", "m1", "m2"]
                }
            },
            {"providerId": "personal:b", "config": {"group": "standard-personal"}}
        ]}))
        .expect("personal providers parse");
        let resolution = ProviderConfigResolver::new()
            .resolve(&ProviderConfigResolverInput {
                personal_providers: personal,
                zcode_builtin_model_rules: complete_model_rules(),
                personal_provider_order: Some(vec!["personal:b".to_string()]),
                ..ProviderConfigResolverInput::default()
            })
            .expect("resolution succeeds");
        let order: Vec<&str> = resolution
            .resolved_providers
            .iter()
            .map(|provider| provider.provider_id.as_str())
            .collect();
        assert_eq!(order, ["personal:b", "personal:a"]);
        assert_eq!(resolution.registry_providers.len(), 1);
        let provider = &resolution.registry_providers[0];
        assert_eq!(provider.provider_id, "personal:a");
        assert_eq!(
            provider
                .models
                .iter()
                .map(|model| model.model_id.as_str())
                .collect::<Vec<_>>(),
            ["m1", "m2"]
        );
        let serialized = serialize_registry_provider_config(&provider.config);
        assert_eq!(
            serde_json::to_value(serialized).expect("registry config encodes"),
            json!({
                "group": "standard-personal",
                "access": {"type": "api-key", "apiKey": "sk"},
                "api": {"type": "openai-chat-completions", "baseUrl": "https://a.example/v1"},
                "personalModelIds": ["m1", "m1", "m2"]
            })
        );
        let incomplete = &resolution.resolved_providers[0];
        assert_eq!(
            incomplete
                .provider_issues
                .iter()
                .map(|issue| issue.path.join("."))
                .collect::<Vec<_>>(),
            ["providers.personal:b.access", "providers.personal:b.api"]
        );
    }
}
