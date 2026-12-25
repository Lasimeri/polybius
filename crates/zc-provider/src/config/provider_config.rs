//! Port of `packages/provider/src/config/provider-config.ts`: the provider configuration and its
//! access, API, template and map classes, with their overlay and serialization.
//!
//! Differences from the TypeScript:
//! - A class with `readonly` fields and `Object.freeze` is a struct with `pub` fields (ownership
//!   is the freeze); `new X(input)` is `X::new(XInput)`, returning `Result` only where the
//!   TypeScript constructor throws (`ProviderConfig`: blank model id; the two maps: duplicate
//!   key). `toJSON()` is `to_json()`, returning the serde struct of the inferred type with the
//!   TypeScript key order; the classes themselves do not implement `Serialize`.
//! - `x?: T | null` is `zc_json::Maybe<T>` (absent inherits, `null` is an explicit value).
//! - `ProviderAccessConfig` (a union of two classes) is an enum; `ProviderConfigMap`'s
//!   constructor, which takes rules or `[id, config]` pairs, is [`ProviderConfigMap::new`] (rules)
//!   and [`ProviderConfigMap::from_entries`] (pairs).
//! - Header records (`Record<string, string>`) are `serde_json::Map` (insertion order).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::Maybe;
use zc_json::number::is_js_whitespace;

use super::ids::{ModelId, ProviderId, ProviderTemplateId};
use super::provider_data_schema::{
    complete_api_key_access_data_schema, complete_provider_api_data_schema,
    complete_provider_config_data_schema, complete_zhipu_account_access_data_schema,
};
use super::rule_data_schema::ProviderConfigRuleData;
use super::schema_validation::{ProviderConfigError, validate_config_schema};
use crate::config_overlay::{
    ConfigOverlay, ConfigValidationIssue, overlay_config, overlay_maybe, overlay_value,
};

/// A plain serde struct as JSON; the structs of this file only hold strings, booleans, lists and
/// string-keyed maps.
pub(crate) fn json_of<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("configuration data serializes to JSON")
}

/// The wire protocol of a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderApiType {
    /// `"anthropic-messages"`
    #[serde(rename = "anthropic-messages")]
    AnthropicMessages,
    /// `"openai-chat-completions"`
    #[serde(rename = "openai-chat-completions")]
    OpenaiChatCompletions,
    /// `"openai-responses"`
    #[serde(rename = "openai-responses")]
    OpenaiResponses,
}

impl ProviderApiType {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderApiType::AnthropicMessages => "anthropic-messages",
            ProviderApiType::OpenaiChatCompletions => "openai-chat-completions",
            ProviderApiType::OpenaiResponses => "openai-responses",
        }
    }
}

/// The family a provider belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderGroup {
    /// `"standard-personal"`
    #[serde(rename = "standard-personal")]
    StandardPersonal,
    /// `"zai-family"`
    #[serde(rename = "zai-family")]
    ZaiFamily,
    /// `"bigmodel-family"`
    #[serde(rename = "bigmodel-family")]
    BigmodelFamily,
}

/// The access class of a Zhipu account (data only; the port has no account behaviour).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZhipuAccountMode {
    /// `"start-plan"`
    #[serde(rename = "start-plan")]
    StartPlan,
    /// `"individual-coding-plan"`
    #[serde(rename = "individual-coding-plan")]
    IndividualCodingPlan,
    /// `"team-coding-plan"`
    #[serde(rename = "team-coding-plan")]
    TeamCodingPlan,
    /// `"off-peak"`
    #[serde(rename = "off-peak")]
    OffPeak,
    /// `"highspeed"`
    #[serde(rename = "highspeed")]
    Highspeed,
}

/// The `type` of an API key access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ApiKeyAccessType {
    /// `"api-key"`
    #[default]
    #[serde(rename = "api-key")]
    ApiKey,
    /// `"zhipu-coding-plan-api-key"`
    #[serde(rename = "zhipu-coding-plan-api-key")]
    ZhipuCodingPlanApiKey,
}

impl ApiKeyAccessType {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            ApiKeyAccessType::ApiKey => "api-key",
            ApiKeyAccessType::ZhipuCodingPlanApiKey => "zhipu-coding-plan-api-key",
        }
    }
}

/// The `type` of an account access: the literal `"zhipu-account"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ZhipuAccountAccessType {
    /// `"zhipu-account"`
    #[default]
    #[serde(rename = "zhipu-account")]
    ZhipuAccount,
}

/// The account a Zhipu account access belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZhipuAccountType {
    /// `"zai"`
    #[serde(rename = "zai")]
    Zai,
    /// `"bigmodel"`
    #[serde(rename = "bigmodel")]
    Bigmodel,
}

/// An address for a debug text: cut, without user name, password and query.
pub(crate) fn cut_address(address: &Maybe<String>) -> Maybe<String> {
    address
        .as_ref()
        .map(|text| zc_net::url::address_for_message(text))
}

/// The debug text of an access by API key: of the key only whether it is there, the address cut.
fn debug_api_key_access(
    f: &mut std::fmt::Formatter<'_>,
    name: &str,
    type_: &dyn std::fmt::Debug,
    api_key: &Maybe<String>,
    api_key_management_url: &Maybe<String>,
) -> std::fmt::Result {
    let api_key = match api_key {
        Maybe::Value(_) => "present",
        Maybe::Null | Maybe::Absent => "absent",
    };
    f.debug_struct(name)
        .field("type_", type_)
        .field("api_key", &api_key)
        .field(
            "api_key_management_url",
            &cut_address(api_key_management_url),
        )
        .finish()
}

/// The constructor input of [`ApiKeyAccessConfig`]: the object without a required `type`. Its
/// debug text holds no key.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ApiKeyAccessConfigInput {
    /// The access type (`api-key` when absent).
    pub type_: Option<ApiKeyAccessType>,
    /// The API key.
    pub api_key: Maybe<String>,
    /// Where the user manages the key.
    pub api_key_management_url: Maybe<String>,
}

impl std::fmt::Debug for ApiKeyAccessConfigInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (key, url) = (&self.api_key, &self.api_key_management_url);
        debug_api_key_access(f, "ApiKeyAccessConfigInput", &self.type_, key, url)
    }
}

/// The type inferred from `apiKeyAccessDataSchema`. Its debug text holds no key.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyAccessConfigObject {
    /// The access type.
    #[serde(rename = "type")]
    pub type_: ApiKeyAccessType,
    /// The API key.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub api_key: Maybe<String>,
    /// Where the user manages the key.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub api_key_management_url: Maybe<String>,
}

impl std::fmt::Debug for ApiKeyAccessConfigObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (key, url) = (&self.api_key, &self.api_key_management_url);
        debug_api_key_access(f, "ApiKeyAccessConfigObject", &self.type_, key, url)
    }
}

/// An access by API key. Its debug text holds no key.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKeyAccessConfig {
    /// The access type.
    pub type_: ApiKeyAccessType,
    /// The API key.
    pub api_key: Maybe<String>,
    /// Where the user manages the key.
    pub api_key_management_url: Maybe<String>,
}

impl std::fmt::Debug for ApiKeyAccessConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (key, url) = (&self.api_key, &self.api_key_management_url);
        debug_api_key_access(f, "ApiKeyAccessConfig", &self.type_, key, url)
    }
}

impl Default for ApiKeyAccessConfig {
    fn default() -> Self {
        ApiKeyAccessConfig::new(ApiKeyAccessConfigInput::default())
    }
}

impl ApiKeyAccessConfig {
    /// `new ApiKeyAccessConfig(input)`.
    pub fn new(input: ApiKeyAccessConfigInput) -> Self {
        ApiKeyAccessConfig {
            type_: input.type_.unwrap_or(ApiKeyAccessType::ApiKey),
            api_key: input.api_key,
            api_key_management_url: input.api_key_management_url,
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> ApiKeyAccessConfigObject {
        ApiKeyAccessConfigObject {
            type_: self.type_,
            api_key: self.api_key.clone(),
            api_key_management_url: self.api_key_management_url.clone(),
        }
    }
}

impl From<ApiKeyAccessConfigObject> for ApiKeyAccessConfig {
    fn from(object: ApiKeyAccessConfigObject) -> Self {
        ApiKeyAccessConfig::new(ApiKeyAccessConfigInput {
            type_: Some(object.type_),
            api_key: object.api_key,
            api_key_management_url: object.api_key_management_url,
        })
    }
}

impl ConfigOverlay for ApiKeyAccessConfig {
    fn overlay(&self, next: &Self) -> Self {
        ApiKeyAccessConfig::new(ApiKeyAccessConfigInput {
            type_: Some(next.type_),
            api_key: overlay_maybe(&self.api_key, &next.api_key),
            api_key_management_url: overlay_maybe(
                &self.api_key_management_url,
                &next.api_key_management_url,
            ),
        })
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        validate_config_schema(
            &complete_api_key_access_data_schema(),
            &json_of(&self.to_json()),
            path,
            false,
        )
    }
}

/// The constructor input of [`ZhipuAccountAccessConfig`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZhipuAccountAccessConfigInput {
    /// The account the access belongs to.
    pub account_type: Maybe<ZhipuAccountType>,
    /// The access class.
    pub mode: Maybe<ZhipuAccountMode>,
    /// Whether the account holds the entitlement.
    pub entitled: Maybe<bool>,
}

/// The type inferred from `zhipuAccountAccessDataSchema`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZhipuAccountAccessConfigObject {
    /// `"zhipu-account"`.
    #[serde(rename = "type")]
    pub type_: ZhipuAccountAccessType,
    /// The account the access belongs to.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub account_type: Maybe<ZhipuAccountType>,
    /// The access class.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub mode: Maybe<ZhipuAccountMode>,
    /// Whether the account holds the entitlement.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub entitled: Maybe<bool>,
}

/// An access through a Zhipu account (data only).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZhipuAccountAccessConfig {
    /// The account the access belongs to.
    pub account_type: Maybe<ZhipuAccountType>,
    /// The access class.
    pub mode: Maybe<ZhipuAccountMode>,
    /// Whether the account holds the entitlement.
    pub entitled: Maybe<bool>,
}

impl ZhipuAccountAccessConfig {
    /// The access type, always `"zhipu-account"`.
    pub const TYPE: &'static str = "zhipu-account";

    /// `new ZhipuAccountAccessConfig(input)`.
    pub fn new(input: ZhipuAccountAccessConfigInput) -> Self {
        ZhipuAccountAccessConfig {
            account_type: input.account_type,
            mode: input.mode,
            entitled: input.entitled,
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> ZhipuAccountAccessConfigObject {
        ZhipuAccountAccessConfigObject {
            type_: ZhipuAccountAccessType::ZhipuAccount,
            account_type: self.account_type,
            mode: self.mode,
            entitled: self.entitled,
        }
    }
}

impl From<ZhipuAccountAccessConfigObject> for ZhipuAccountAccessConfig {
    fn from(object: ZhipuAccountAccessConfigObject) -> Self {
        ZhipuAccountAccessConfig::new(ZhipuAccountAccessConfigInput {
            account_type: object.account_type,
            mode: object.mode,
            entitled: object.entitled,
        })
    }
}

impl ConfigOverlay for ZhipuAccountAccessConfig {
    fn overlay(&self, next: &Self) -> Self {
        ZhipuAccountAccessConfig::new(ZhipuAccountAccessConfigInput {
            account_type: overlay_maybe(&self.account_type, &next.account_type),
            mode: overlay_maybe(&self.mode, &next.mode),
            entitled: overlay_maybe(&self.entitled, &next.entitled),
        })
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        validate_config_schema(
            &complete_zhipu_account_access_data_schema(),
            &json_of(&self.to_json()),
            path,
            false,
        )
    }
}

/// The access of a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderAccessConfig {
    /// `api-key` or `zhipu-coding-plan-api-key`.
    ApiKey(ApiKeyAccessConfig),
    /// `zhipu-account`.
    ZhipuAccount(ZhipuAccountAccessConfig),
}

impl ProviderAccessConfig {
    /// `access.type`.
    pub fn type_str(&self) -> &'static str {
        match self {
            ProviderAccessConfig::ApiKey(access) => access.type_.as_str(),
            ProviderAccessConfig::ZhipuAccount(_) => ZhipuAccountAccessConfig::TYPE,
        }
    }

    /// `access.toJSON()`.
    pub fn to_json(&self) -> ProviderAccessConfigObject {
        match self {
            ProviderAccessConfig::ApiKey(access) => {
                ProviderAccessConfigObject::ApiKey(access.to_json())
            }
            ProviderAccessConfig::ZhipuAccount(access) => {
                ProviderAccessConfigObject::ZhipuAccount(access.to_json())
            }
        }
    }

    /// The account access, when this is one.
    pub fn as_zhipu_account(&self) -> Option<&ZhipuAccountAccessConfig> {
        match self {
            ProviderAccessConfig::ZhipuAccount(access) => Some(access),
            ProviderAccessConfig::ApiKey(_) => None,
        }
    }

    /// The API key access, when this is one.
    pub fn as_api_key(&self) -> Option<&ApiKeyAccessConfig> {
        match self {
            ProviderAccessConfig::ApiKey(access) => Some(access),
            ProviderAccessConfig::ZhipuAccount(_) => None,
        }
    }
}

impl From<ProviderAccessConfigObject> for ProviderAccessConfig {
    fn from(object: ProviderAccessConfigObject) -> Self {
        match object {
            ProviderAccessConfigObject::ApiKey(access) => {
                ProviderAccessConfig::ApiKey(access.into())
            }
            ProviderAccessConfigObject::ZhipuAccount(access) => {
                ProviderAccessConfig::ZhipuAccount(access.into())
            }
        }
    }
}

/// The type inferred from `providerAccessDataSchema` (discriminated by `type`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProviderAccessConfigObject {
    /// `api-key` or `zhipu-coding-plan-api-key`.
    ApiKey(ApiKeyAccessConfigObject),
    /// `zhipu-account`.
    ZhipuAccount(ZhipuAccountAccessConfigObject),
}

impl ProviderAccessConfigObject {
    /// `access.type`.
    pub fn type_str(&self) -> &'static str {
        match self {
            ProviderAccessConfigObject::ApiKey(access) => access.type_.as_str(),
            ProviderAccessConfigObject::ZhipuAccount(_) => ZhipuAccountAccessConfig::TYPE,
        }
    }
}

/// Something with an access `type` (the TypeScript constraint `{ readonly type: string }`).
pub trait AccessTyped {
    /// The access type.
    fn access_type(&self) -> &str;
}

impl AccessTyped for ProviderAccessConfig {
    fn access_type(&self) -> &str {
        self.type_str()
    }
}

impl AccessTyped for ProviderAccessConfigObject {
    fn access_type(&self) -> &str {
        self.type_str()
    }
}

/// The manual key editing and saving share one capability check, so a coding plan key is not
/// written as an ordinary API key.
pub fn is_api_key_access<T: AccessTyped + ?Sized>(access: Option<&T>) -> bool {
    matches!(
        access.map(AccessTyped::access_type),
        Some("api-key" | "zhipu-coding-plan-api-key")
    )
}

/// Whether a provider is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderVisibility {
    /// `"visible"`
    #[serde(rename = "visible")]
    Visible,
    /// `"hidden"`
    #[serde(rename = "hidden")]
    Hidden,
}

/// The `type` of a logo reference: the literal `"builtin"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ProviderLogoType {
    /// `"builtin"`
    #[default]
    #[serde(rename = "builtin")]
    Builtin,
}

/// A reference to a logo the app ships.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderLogoRef {
    /// `"builtin"`.
    #[serde(rename = "type")]
    pub type_: ProviderLogoType,
    /// The key of the logo.
    pub key: String,
}

/// The length of a text that can hold a secret, for a debug text.
struct Length(usize);

impl std::fmt::Debug for Length {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

/// The names of headers with the length of each value, for a debug text. A value that is no text
/// counts as its JSON.
pub(crate) struct HeaderLengths<'a>(pub(crate) &'a Map<String, Value>);

impl std::fmt::Debug for HeaderLengths<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let lengths = self.0.iter().map(|(name, value)| {
            let length = match value {
                Value::String(text) => text.len(),
                other => other.to_string().len(),
            };
            (name, Length(length))
        });
        f.debug_map().entries(lengths).finish()
    }
}

/// The type inferred from `providerApiDataSchema`: the sparse API of a provider. Its debug text
/// cuts the address and names the values of the headers by their lengths.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderApiConfigInput {
    /// The wire protocol.
    #[serde(rename = "type", default, skip_serializing_if = "Maybe::is_absent")]
    pub type_: Maybe<ProviderApiType>,
    /// The base URL.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub base_url: Maybe<String>,
    /// Extra request headers (string values, insertion order).
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub headers: Maybe<Map<String, Value>>,
}

impl std::fmt::Debug for ProviderApiConfigInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderApiConfigInput")
            .field("type_", &self.type_)
            .field("base_url", &cut_address(&self.base_url))
            .field("headers", &self.headers.as_ref().map(HeaderLengths))
            .finish()
    }
}

/// The API of a provider. Its debug text cuts the address and names the values of the headers by
/// their lengths.
#[derive(Clone, Default, PartialEq)]
pub struct ProviderApiConfig {
    /// The wire protocol.
    pub type_: Maybe<ProviderApiType>,
    /// The base URL.
    pub base_url: Maybe<String>,
    /// Extra request headers.
    pub headers: Maybe<Map<String, Value>>,
}

impl std::fmt::Debug for ProviderApiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderApiConfig")
            .field("type_", &self.type_)
            .field("base_url", &cut_address(&self.base_url))
            .field("headers", &self.headers.as_ref().map(HeaderLengths))
            .finish()
    }
}

impl ProviderApiConfig {
    /// `new ProviderApiConfig(input)`.
    pub fn new(input: ProviderApiConfigInput) -> Self {
        ProviderApiConfig {
            type_: input.type_,
            base_url: input.base_url,
            headers: input.headers,
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> ProviderApiConfigInput {
        ProviderApiConfigInput {
            type_: self.type_,
            base_url: self.base_url.clone(),
            headers: self.headers.clone(),
        }
    }
}

impl ConfigOverlay for ProviderApiConfig {
    fn overlay(&self, next: &Self) -> Self {
        ProviderApiConfig::new(ProviderApiConfigInput {
            type_: overlay_maybe(&self.type_, &next.type_),
            base_url: overlay_maybe(&self.base_url, &next.base_url),
            headers: overlay_maybe(&self.headers, &next.headers),
        })
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        // The old check only tested that `type` was not empty, and an untrusted JS value could
        // get past the enum; admission and saving share the schema.
        validate_config_schema(
            &complete_provider_api_data_schema(),
            &json_of(&self.to_json()),
            path,
            false,
        )
    }
}

/// The constructor input of [`ProviderConfig`]: the object with access and API as classes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProviderConfigInput {
    /// The provider family.
    pub group: Maybe<ProviderGroup>,
    /// The logo.
    pub logo: Maybe<ProviderLogoRef>,
    /// The access.
    pub access: Maybe<ProviderAccessConfig>,
    /// The API.
    pub api: Maybe<ProviderApiConfig>,
    /// The members the Built-in configuration owns.
    pub builtin_model_ids: Maybe<Vec<ModelId>>,
    /// The members the user owns.
    pub personal_model_ids: Maybe<Vec<ModelId>>,
    /// The user's order of the members.
    pub model_order: Maybe<Vec<ModelId>>,
    /// Whether the provider is shown.
    pub visibility: Maybe<ProviderVisibility>,
}

/// The type inferred from `providerConfigDataSchema`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfigObject {
    /// The provider family.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub group: Maybe<ProviderGroup>,
    /// The logo.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub logo: Maybe<ProviderLogoRef>,
    /// The access.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub access: Maybe<ProviderAccessConfigObject>,
    /// The API.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub api: Maybe<ProviderApiConfigInput>,
    /// The members the Built-in configuration owns.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub builtin_model_ids: Maybe<Vec<ModelId>>,
    /// The members the user owns.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub personal_model_ids: Maybe<Vec<ModelId>>,
    /// The user's order of the members.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub model_order: Maybe<Vec<ModelId>>,
    /// Whether the provider is shown.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub visibility: Maybe<ProviderVisibility>,
}

/// The configuration of one provider (a sparse layer or the overlaid result).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProviderConfig {
    /// The provider family.
    pub group: Maybe<ProviderGroup>,
    /// The logo.
    pub logo: Maybe<ProviderLogoRef>,
    /// The access.
    pub access: Maybe<ProviderAccessConfig>,
    /// The API.
    pub api: Maybe<ProviderApiConfig>,
    /// The members the Built-in configuration owns (trimmed, never blank).
    pub builtin_model_ids: Maybe<Vec<ModelId>>,
    /// The members the user owns (trimmed, never blank).
    pub personal_model_ids: Maybe<Vec<ModelId>>,
    /// The user's order of the members (trimmed, never blank).
    pub model_order: Maybe<Vec<ModelId>>,
    /// Whether the provider is shown.
    pub visibility: Maybe<ProviderVisibility>,
}

impl ProviderConfig {
    /// `new ProviderConfig(input)`: fails when a model id is blank.
    pub fn new(input: ProviderConfigInput) -> Result<Self, ProviderConfigError> {
        Ok(ProviderConfig {
            group: input.group,
            logo: input.logo,
            access: input.access,
            api: input.api,
            builtin_model_ids: freeze_model_ids(input.builtin_model_ids)?,
            personal_model_ids: freeze_model_ids(input.personal_model_ids)?,
            model_order: freeze_model_ids(input.model_order)?,
            visibility: input.visibility,
        })
    }

    /// The empty configuration (`new ProviderConfig()`).
    pub fn empty() -> Self {
        ProviderConfig::default()
    }

    /// `access.type`, when an access is set.
    pub fn access_type(&self) -> Option<&'static str> {
        self.access.value_ref().map(ProviderAccessConfig::type_str)
    }

    /// The account access, when the access is one.
    pub fn zhipu_account_access(&self) -> Option<&ZhipuAccountAccessConfig> {
        self.access
            .value_ref()
            .and_then(ProviderAccessConfig::as_zhipu_account)
    }

    /// Replaces the Built-in members.
    pub fn with_builtin_model_ids(
        &self,
        builtin_model_ids: &[ModelId],
    ) -> Result<ProviderConfig, ProviderConfigError> {
        Ok(self.overlay(&ProviderConfig::new(ProviderConfigInput {
            builtin_model_ids: Maybe::Value(builtin_model_ids.to_vec()),
            ..ProviderConfigInput::default()
        })?))
    }

    /// Replaces the personal members.
    pub fn with_personal_model_ids(
        &self,
        model_ids: &[ModelId],
    ) -> Result<ProviderConfig, ProviderConfigError> {
        Ok(self.overlay(&ProviderConfig::new(ProviderConfigInput {
            personal_model_ids: Maybe::Value(model_ids.to_vec()),
            ..ProviderConfigInput::default()
        })?))
    }

    /// Replaces the member order.
    pub fn with_model_order(
        &self,
        model_order: &[ModelId],
    ) -> Result<ProviderConfig, ProviderConfigError> {
        Ok(self.overlay(&ProviderConfig::new(ProviderConfigInput {
            model_order: Maybe::Value(model_order.to_vec()),
            ..ProviderConfigInput::default()
        })?))
    }

    /// The same configuration without its group.
    pub fn without_group(&self) -> ProviderConfig {
        ProviderConfig {
            group: Maybe::Absent,
            ..self.clone()
        }
    }

    /// Saving ordinary provider fields does not own membership changes; members only change
    /// through explicit domain operations.
    pub fn with_model_membership_from(&self, source: Option<&ProviderConfig>) -> ProviderConfig {
        ProviderConfig {
            group: self.group,
            logo: self.logo.clone(),
            access: self.access.clone(),
            api: self.api.clone(),
            builtin_model_ids: source
                .map(|source| source.builtin_model_ids.clone())
                .unwrap_or_default(),
            personal_model_ids: source
                .map(|source| source.personal_model_ids.clone())
                .unwrap_or_default(),
            model_order: source
                .map(|source| source.model_order.clone())
                .unwrap_or_default(),
            visibility: self.visibility,
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> ProviderConfigObject {
        ProviderConfigObject {
            group: self.group,
            logo: self.logo.clone(),
            access: self.access.as_ref().map(ProviderAccessConfig::to_json),
            api: self.api.as_ref().map(ProviderApiConfig::to_json),
            builtin_model_ids: self.builtin_model_ids.clone(),
            personal_model_ids: self.personal_model_ids.clone(),
            model_order: self.model_order.clone(),
            visibility: self.visibility,
        }
    }
}

impl ConfigOverlay for ProviderConfig {
    fn overlay(&self, next: &Self) -> Self {
        ProviderConfig {
            group: overlay_maybe(&self.group, &next.group),
            logo: overlay_maybe(&self.logo, &next.logo),
            access: overlay_provider_access(&self.access, &next.access),
            api: overlay_config(&self.api, &next.api),
            builtin_model_ids: overlay_maybe(&self.builtin_model_ids, &next.builtin_model_ids),
            personal_model_ids: overlay_maybe(&self.personal_model_ids, &next.personal_model_ids),
            model_order: overlay_maybe(&self.model_order, &next.model_order),
            visibility: overlay_maybe(&self.visibility, &next.visibility),
        }
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        // Field presence no longer stands in for value checks, and optional display or
        // membership fields do not become required for execution.
        validate_config_schema(
            &complete_provider_config_data_schema(),
            &json_of(&self.to_json()),
            path,
            false,
        )
    }
}

/// The type inferred from `providerTemplateNameMapDataSchema`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderTemplateNameMap {
    /// The Simplified Chinese name.
    #[serde(rename = "zh-CN", default, skip_serializing_if = "Option::is_none")]
    pub zh_cn: Option<String>,
    /// The English name.
    #[serde(rename = "en-US", default, skip_serializing_if = "Option::is_none")]
    pub en_us: Option<String>,
    /// The Persian name.
    #[serde(rename = "fa-IR", default, skip_serializing_if = "Option::is_none")]
    pub fa_ir: Option<String>,
}

/// A locale that has a template name (`keyof ProviderTemplateNameMap`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderTemplateLocale {
    /// `"zh-CN"`
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// `"en-US"`
    #[serde(rename = "en-US")]
    EnUs,
    /// `"fa-IR"`
    #[serde(rename = "fa-IR")]
    FaIr,
}

impl ProviderTemplateNameMap {
    /// The name for `locale`.
    pub fn get(&self, locale: ProviderTemplateLocale) -> Option<&str> {
        match locale {
            ProviderTemplateLocale::ZhCn => self.zh_cn.as_deref(),
            ProviderTemplateLocale::EnUs => self.en_us.as_deref(),
            ProviderTemplateLocale::FaIr => self.fa_ir.as_deref(),
        }
    }
}

/// The constructor input of [`ProviderTemplate`].
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderTemplateInput {
    /// The template.
    pub template_id: ProviderTemplateId,
    /// The localized names.
    pub template_name_map: ProviderTemplateNameMap,
    /// The provider overlay the template stands for.
    pub config: ProviderConfig,
}

/// The type inferred from `providerTemplateDataSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTemplateObject {
    /// The template.
    pub template_id: ProviderTemplateId,
    /// The localized names.
    pub template_name_map: ProviderTemplateNameMap,
    /// The provider overlay.
    pub config: ProviderConfigObject,
}

/// A template is the domain shell of metadata and a provider overlay; it is not a provider.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderTemplate {
    /// The template.
    pub template_id: ProviderTemplateId,
    /// The localized names.
    pub template_name_map: ProviderTemplateNameMap,
    /// The provider overlay the template stands for.
    pub config: ProviderConfig,
}

impl ProviderTemplate {
    /// `new ProviderTemplate(input)`.
    pub fn new(input: ProviderTemplateInput) -> Self {
        ProviderTemplate {
            template_id: input.template_id,
            template_name_map: input.template_name_map,
            config: input.config,
        }
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> ProviderTemplateObject {
        ProviderTemplateObject {
            template_id: self.template_id.clone(),
            template_name_map: self.template_name_map.clone(),
            config: self.config.to_json(),
        }
    }
}

fn trimmed_non_empty(value: Option<&str>) -> Option<&str> {
    value
        .map(|text| text.trim_matches(is_js_whitespace))
        .filter(|text| !text.is_empty())
}

/// The display name of a template: the locale's name, then the English name, then the id.
pub fn resolve_provider_template_name(
    template_id: &str,
    template_name_map: &ProviderTemplateNameMap,
    locale: ProviderTemplateLocale,
) -> String {
    trimmed_non_empty(template_name_map.get(locale))
        .or_else(|| trimmed_non_empty(template_name_map.en_us.as_deref()))
        .unwrap_or(template_id)
        .to_string()
}

/// Built-in templates and real providers live in different identity spaces; a template never
/// enters the registry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProviderTemplateMap {
    values: Vec<(ProviderTemplateId, ProviderTemplate)>,
}

impl ProviderTemplateMap {
    /// `new ProviderTemplateMap(entries)`: fails on a repeated key.
    pub fn new(
        entries: impl IntoIterator<Item = (ProviderTemplateId, ProviderTemplate)>,
    ) -> Result<Self, ProviderConfigError> {
        let mut values: Vec<(ProviderTemplateId, ProviderTemplate)> = Vec::new();
        for (template_id, template) in entries {
            if values.iter().any(|(id, _)| *id == template_id) {
                return Err(ProviderConfigError::Failed(format!(
                    "重复 Provider Template key: {template_id}"
                )));
            }
            values.push((template_id, template));
        }
        Ok(ProviderTemplateMap { values })
    }

    /// The empty map.
    pub fn empty() -> Self {
        ProviderTemplateMap::default()
    }

    /// The template of `template_id`.
    pub fn get(&self, template_id: &str) -> Option<&ProviderTemplate> {
        self.values
            .iter()
            .find(|(id, _)| id == template_id)
            .map(|(_, template)| template)
    }

    /// Whether `template_id` is present.
    pub fn has(&self, template_id: &str) -> bool {
        self.get(template_id).is_some()
    }

    /// The ids in order.
    pub fn keys(&self) -> Vec<ProviderTemplateId> {
        self.values.iter().map(|(id, _)| id.clone()).collect()
    }

    /// The pairs in order.
    pub fn entries(&self) -> Vec<(ProviderTemplateId, ProviderTemplate)> {
        self.values.clone()
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> Vec<ProviderTemplateObject> {
        self.values
            .iter()
            .map(|(_, template)| template.to_json())
            .collect()
    }
}

impl ConfigOverlay for ProviderTemplateMap {
    fn overlay(&self, next: &Self) -> Self {
        let mut values = self.values.clone();
        for (template_id, template) in &next.values {
            match values.iter_mut().find(|(id, _)| id == template_id) {
                Some(slot) => slot.1 = template.clone(),
                None => values.push((template_id.clone(), template.clone())),
            }
        }
        ProviderTemplateMap { values }
    }

    fn validate_complete(&self, _path: &[String]) -> Vec<ConfigValidationIssue> {
        Vec::new()
    }
}

fn freeze_model_ids(
    model_ids: Maybe<Vec<ModelId>>,
) -> Result<Maybe<Vec<ModelId>>, ProviderConfigError> {
    let Maybe::Value(model_ids) = model_ids else {
        return Ok(model_ids);
    };
    model_ids
        .iter()
        .map(|model_id| {
            let normalized = model_id.trim_matches(is_js_whitespace);
            if normalized.is_empty() {
                Err(ProviderConfigError::Failed("Model ID 不能为空".to_string()))
            } else {
                Ok(normalized.to_string())
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Maybe::Value)
}

/// A provider rule: identity, template reference and instance name around the configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderConfigRule {
    /// The provider.
    pub provider_id: ProviderId,
    /// The template the provider was created from.
    pub template_id: Maybe<ProviderTemplateId>,
    /// The instance name.
    pub provider_name: Maybe<String>,
    /// Whether the provider is enabled.
    pub enabled: Option<bool>,
    /// The configuration.
    pub config: ProviderConfig,
}

impl ProviderConfigRule {
    /// A rule with only an identity and a configuration.
    pub fn of(provider_id: impl Into<ProviderId>, config: ProviderConfig) -> Self {
        ProviderConfigRule {
            provider_id: provider_id.into(),
            template_id: Maybe::Absent,
            provider_name: Maybe::Absent,
            enabled: None,
            config,
        }
    }

    /// `objectWithoutUndefined({ ...rule, config: config.toJSON() })`.
    pub fn to_json(&self) -> ProviderConfigRuleData {
        ProviderConfigRuleData {
            provider_id: self.provider_id.clone(),
            template_id: self.template_id.clone(),
            provider_name: self.provider_name.clone(),
            enabled: self.enabled,
            config: self.config.to_json(),
        }
    }
}

/// The index only holds complete rules; `get` and `entries` are projections of the content, so
/// changing members cannot lose the outer identity and name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProviderConfigMap {
    values: Vec<ProviderConfigRule>,
}

impl ProviderConfigMap {
    /// `new ProviderConfigMap(rules)`: fails on a repeated provider id.
    pub fn new(
        rules: impl IntoIterator<Item = ProviderConfigRule>,
    ) -> Result<Self, ProviderConfigError> {
        let mut values: Vec<ProviderConfigRule> = Vec::new();
        for rule in rules {
            if values
                .iter()
                .any(|existing| existing.provider_id == rule.provider_id)
            {
                return Err(ProviderConfigError::Failed(format!(
                    "重复 Provider key: {}",
                    rule.provider_id
                )));
            }
            values.push(rule);
        }
        Ok(ProviderConfigMap { values })
    }

    /// `new ProviderConfigMap(entries)` with `[providerId, config]` pairs.
    pub fn from_entries(
        entries: impl IntoIterator<Item = (ProviderId, ProviderConfig)>,
    ) -> Result<Self, ProviderConfigError> {
        ProviderConfigMap::new(
            entries
                .into_iter()
                .map(|(provider_id, config)| ProviderConfigRule::of(provider_id, config)),
        )
    }

    /// The empty map.
    pub fn empty() -> Self {
        ProviderConfigMap::default()
    }

    /// Rules whose ids are unique by construction (a `Map` of the TypeScript).
    fn from_unique(values: Vec<ProviderConfigRule>) -> Self {
        ProviderConfigMap { values }
    }

    fn with_set(&self, rule: ProviderConfigRule) -> Vec<ProviderConfigRule> {
        let mut values = self.values.clone();
        match values
            .iter_mut()
            .find(|existing| existing.provider_id == rule.provider_id)
        {
            Some(slot) => *slot = rule,
            None => values.push(rule),
        }
        values
    }

    /// Replaces every configuration by `transform(config, provider id, rule)`.
    pub fn map_configs(
        &self,
        transform: impl Fn(&ProviderConfig, &str, &ProviderConfigRule) -> ProviderConfig,
    ) -> ProviderConfigMap {
        ProviderConfigMap::from_unique(
            self.values
                .iter()
                .map(|rule| ProviderConfigRule {
                    config: transform(&rule.config, &rule.provider_id, rule),
                    ..rule.clone()
                })
                .collect(),
        )
    }

    /// The listed ids first (unknown ones skipped), then the others in their order.
    pub fn reorder(&self, provider_ids: &[ProviderId]) -> ProviderConfigMap {
        let mut result: Vec<ProviderConfigRule> = Vec::new();
        for provider_id in provider_ids {
            if let Some(rule) = self.get_rule(provider_id)
                && !result.iter().any(|kept| kept.provider_id == *provider_id)
            {
                result.push(rule.clone());
            }
        }
        for rule in &self.values {
            if !result
                .iter()
                .any(|kept| kept.provider_id == rule.provider_id)
            {
                result.push(rule.clone());
            }
        }
        ProviderConfigMap::from_unique(result)
    }

    /// Sets the configuration of `provider_id`, keeping the identity fields of an existing rule.
    pub fn set(&self, provider_id: &str, config: ProviderConfig) -> ProviderConfigMap {
        let rule = match self.get_rule(provider_id) {
            Some(existing) => ProviderConfigRule {
                config,
                ..existing.clone()
            },
            None => ProviderConfigRule::of(provider_id, config),
        };
        self.set_rule(rule)
    }

    /// Sets a whole rule.
    pub fn set_rule(&self, rule: ProviderConfigRule) -> ProviderConfigMap {
        ProviderConfigMap::from_unique(self.with_set(rule))
    }

    /// Removes `provider_id`.
    pub fn delete(&self, provider_id: &str) -> ProviderConfigMap {
        ProviderConfigMap::from_unique(
            self.values
                .iter()
                .filter(|rule| rule.provider_id != provider_id)
                .cloned()
                .collect(),
        )
    }

    /// The configuration of `provider_id`.
    pub fn get(&self, provider_id: &str) -> Option<&ProviderConfig> {
        self.get_rule(provider_id).map(|rule| &rule.config)
    }

    /// The rule of `provider_id`.
    pub fn get_rule(&self, provider_id: &str) -> Option<&ProviderConfigRule> {
        self.values
            .iter()
            .find(|rule| rule.provider_id == provider_id)
    }

    /// Whether `provider_id` is present.
    pub fn has(&self, provider_id: &str) -> bool {
        self.get_rule(provider_id).is_some()
    }

    /// The ids in order.
    pub fn keys(&self) -> Vec<ProviderId> {
        self.values
            .iter()
            .map(|rule| rule.provider_id.clone())
            .collect()
    }

    /// The rules in order.
    pub fn rules(&self) -> &[ProviderConfigRule] {
        &self.values
    }

    /// The `(id, configuration)` pairs in order.
    pub fn entries(&self) -> Vec<(ProviderId, ProviderConfig)> {
        self.values
            .iter()
            .map(|rule| (rule.provider_id.clone(), rule.config.clone()))
            .collect()
    }

    /// The number of providers.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// True when there is no provider.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// `toJSON()`.
    pub fn to_json(&self) -> Vec<ProviderConfigRuleData> {
        self.values
            .iter()
            .map(ProviderConfigRule::to_json)
            .collect()
    }
}

impl ConfigOverlay for ProviderConfigMap {
    fn overlay(&self, next: &Self) -> Self {
        let mut result = self.values.clone();
        for rule in &next.values {
            match result
                .iter_mut()
                .find(|current| current.provider_id == rule.provider_id)
            {
                Some(current) => {
                    *current = ProviderConfigRule {
                        provider_id: rule.provider_id.clone(),
                        template_id: overlay_maybe(&current.template_id, &rule.template_id),
                        provider_name: overlay_maybe(&current.provider_name, &rule.provider_name),
                        enabled: overlay_value(&current.enabled, &rule.enabled),
                        config: current.config.overlay(&rule.config),
                    };
                }
                None => result.push(rule.clone()),
            }
        }
        ProviderConfigMap::from_unique(result)
    }

    fn validate_complete(&self, path: &[String]) -> Vec<ConfigValidationIssue> {
        self.values
            .iter()
            .flat_map(|rule| {
                let mut provider_path = path.to_vec();
                provider_path.push(rule.provider_id.clone());
                rule.config.validate_complete(&provider_path)
            })
            .collect()
    }
}

fn overlay_provider_access(
    current: &Maybe<ProviderAccessConfig>,
    next: &Maybe<ProviderAccessConfig>,
) -> Maybe<ProviderAccessConfig> {
    match (current, next) {
        (_, Maybe::Absent) => current.clone(),
        (
            Maybe::Value(ProviderAccessConfig::ApiKey(current)),
            Maybe::Value(ProviderAccessConfig::ApiKey(next)),
        ) if current.type_ == next.type_ => {
            Maybe::Value(ProviderAccessConfig::ApiKey(current.overlay(next)))
        }
        (
            Maybe::Value(ProviderAccessConfig::ZhipuAccount(current)),
            Maybe::Value(ProviderAccessConfig::ZhipuAccount(next)),
        ) => Maybe::Value(ProviderAccessConfig::ZhipuAccount(current.overlay(next))),
        _ => next.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn api_key(key: &str) -> ProviderAccessConfig {
        ProviderAccessConfig::ApiKey(ApiKeyAccessConfig::new(ApiKeyAccessConfigInput {
            api_key: Maybe::Value(key.to_string()),
            ..ApiKeyAccessConfigInput::default()
        }))
    }

    #[test]
    fn the_debug_texts_of_provider_configurations_hold_no_secret() {
        let secret = "invented-secret-0123";
        let address = format!("https://u:{secret}@example.com/v1?key={secret}");
        let cut = "Value(\"https://example.com/v1?...\")";
        let input = || ApiKeyAccessConfigInput {
            type_: None,
            api_key: Maybe::Value(secret.to_string()),
            api_key_management_url: Maybe::Value(address.clone()),
        };
        let access = format!("api_key: \"present\", api_key_management_url: {cut}");
        let api = |base_url: Maybe<String>, headers: Maybe<Map<String, Value>>| {
            let type_ = Maybe::Absent;
            ProviderApiConfigInput {
                type_,
                base_url,
                headers,
            }
        };
        let own = |input: ProviderApiConfigInput| {
            let ProviderApiConfigInput {
                type_,
                base_url,
                headers,
            } = input;
            ProviderApiConfig {
                type_,
                base_url,
                headers,
            }
        };
        let with_address = || api(Maybe::Value(address.clone()), Maybe::Absent);
        let with_headers = || {
            let headers = Map::from_iter([("KEY".to_string(), json!(secret))]);
            api(Maybe::Absent, Maybe::Value(headers))
        };
        let base_url = format!("base_url: {cut}, headers: Absent");
        let headers = "headers: Value({\"KEY\": 20 bytes})".to_string();
        let cases = [
            (
                "ApiKeyAccessConfigInput",
                format!("{:?}", input()),
                access.clone(),
            ),
            (
                "ApiKeyAccessConfig",
                format!("{:?}", ApiKeyAccessConfig::new(input())),
                access.clone(),
            ),
            (
                "ApiKeyAccessConfigObject",
                format!("{:?}", ApiKeyAccessConfig::new(input()).to_json()),
                access,
            ),
            (
                "ProviderAccessConfig, the holder",
                format!("{:?}", api_key(secret)),
                "api_key: \"present\", api_key_management_url: Absent".to_string(),
            ),
            (
                "ProviderApiConfigInput.base_url",
                format!("{:?}", with_address()),
                base_url.clone(),
            ),
            (
                "ProviderApiConfigInput.headers",
                format!("{:?}", with_headers()),
                headers.clone(),
            ),
            (
                "ProviderApiConfig.base_url",
                format!("{:?}", own(with_address())),
                base_url,
            ),
            (
                "ProviderApiConfig.headers",
                format!("{:?}", own(with_headers())),
                headers,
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

    fn complete_config() -> ProviderConfig {
        ProviderConfig::new(ProviderConfigInput {
            group: Maybe::Value(ProviderGroup::StandardPersonal),
            access: Maybe::Value(api_key("sk-test")),
            api: Maybe::Value(ProviderApiConfig::new(ProviderApiConfigInput {
                type_: Maybe::Value(ProviderApiType::OpenaiChatCompletions),
                base_url: Maybe::Value("https://example.com/v1".to_string()),
                headers: Maybe::Absent,
            })),
            builtin_model_ids: Maybe::Value(vec![" m1 ".to_string()]),
            ..ProviderConfigInput::default()
        })
        .expect("a valid configuration constructs")
    }

    #[test]
    fn model_ids_are_trimmed_and_blank_ids_rejected() {
        assert_eq!(
            complete_config().builtin_model_ids,
            Maybe::Value(vec!["m1".to_string()])
        );
        let error = ProviderConfig::new(ProviderConfigInput {
            model_order: Maybe::Value(vec!["  ".to_string()]),
            ..ProviderConfigInput::default()
        })
        .expect_err("a blank model id is refused");
        assert_eq!(error.to_string(), "Model ID 不能为空");
    }

    #[test]
    fn to_json_skips_absent_fields_and_keeps_null() {
        let config = ProviderConfig {
            logo: Maybe::Null,
            ..complete_config()
        };
        assert_eq!(
            serde_json::to_string(&config.to_json()).expect("config encodes"),
            r#"{"group":"standard-personal","logo":null,"access":{"type":"api-key","apiKey":"sk-test"},"api":{"type":"openai-chat-completions","baseUrl":"https://example.com/v1"},"builtinModelIds":["m1"]}"#
        );
    }

    #[test]
    fn overlay_merges_access_of_the_same_type_and_replaces_other_types() {
        let base = complete_config();
        let next = ProviderConfig {
            access: Maybe::Value(ProviderAccessConfig::ApiKey(ApiKeyAccessConfig::new(
                ApiKeyAccessConfigInput {
                    api_key_management_url: Maybe::Value("https://example.com/keys".to_string()),
                    ..ApiKeyAccessConfigInput::default()
                },
            ))),
            ..ProviderConfig::empty()
        };
        let merged = base.overlay(&next);
        let access = merged
            .access
            .value_ref()
            .and_then(ProviderAccessConfig::as_api_key);
        assert_eq!(
            access.map(|access| access.api_key.clone()),
            Some(Maybe::Value("sk-test".to_string()))
        );
        let account = ProviderConfig {
            access: Maybe::Value(ProviderAccessConfig::ZhipuAccount(
                ZhipuAccountAccessConfig::default(),
            )),
            ..ProviderConfig::empty()
        };
        assert_eq!(base.overlay(&account).access_type(), Some("zhipu-account"));
        assert!(base.overlay(&account).validate_complete(&[]).len() > 1);
    }

    #[test]
    fn complete_validation_reports_missing_and_invalid_fields() {
        assert!(complete_config().validate_complete(&[]).is_empty());
        let issues = ProviderConfig::empty().validate_complete(&["p".to_string()]);
        let rendered: Vec<Value> = issues
            .iter()
            .map(|issue| json!([issue.code.as_str(), issue.path.join("."), issue.message]))
            .collect();
        assert_eq!(
            rendered,
            [
                json!(["required-field-missing", "p.group", "缺少必填配置 p.group"]),
                json!([
                    "required-field-missing",
                    "p.access",
                    "缺少必填配置 p.access"
                ]),
                json!(["required-field-missing", "p.api", "缺少必填配置 p.api"]),
            ]
        );
    }

    #[test]
    fn maps_keep_order_and_reject_duplicates() {
        let map = ProviderConfigMap::from_entries([
            ("b".to_string(), ProviderConfig::empty()),
            ("a".to_string(), ProviderConfig::empty()),
        ])
        .expect("unique ids construct");
        assert_eq!(map.reorder(&["a".to_string()]).keys(), ["a", "b"]);
        let next = ProviderConfigMap::from_entries([
            ("c".to_string(), ProviderConfig::empty()),
            ("b".to_string(), complete_config()),
        ])
        .expect("unique ids construct");
        let merged = map.overlay(&next);
        assert_eq!(merged.keys(), ["b", "a", "c"]);
        assert_eq!(merged.get("b"), Some(&complete_config()));
        let error = ProviderConfigMap::from_entries([
            ("a".to_string(), ProviderConfig::empty()),
            ("a".to_string(), ProviderConfig::empty()),
        ])
        .expect_err("a repeated id is refused");
        assert_eq!(error.to_string(), "重复 Provider key: a");
    }

    #[test]
    fn template_names_fall_back_to_english_then_id() {
        let names = ProviderTemplateNameMap {
            zh_cn: Some("  ".to_string()),
            en_us: Some(" OpenRouter ".to_string()),
            fa_ir: None,
        };
        assert_eq!(
            resolve_provider_template_name("t", &names, ProviderTemplateLocale::ZhCn),
            "OpenRouter"
        );
        assert_eq!(
            resolve_provider_template_name(
                "t",
                &ProviderTemplateNameMap::default(),
                ProviderTemplateLocale::FaIr
            ),
            "t"
        );
    }

    #[test]
    fn api_key_access_check_covers_both_key_types() {
        let plan = ProviderAccessConfig::ApiKey(ApiKeyAccessConfig::new(ApiKeyAccessConfigInput {
            type_: Some(ApiKeyAccessType::ZhipuCodingPlanApiKey),
            ..ApiKeyAccessConfigInput::default()
        }));
        assert!(is_api_key_access(Some(&plan)));
        assert!(!is_api_key_access(Some(
            &ProviderAccessConfig::ZhipuAccount(ZhipuAccountAccessConfig::default())
        )));
        assert!(!is_api_key_access::<ProviderAccessConfig>(None));
    }
}
