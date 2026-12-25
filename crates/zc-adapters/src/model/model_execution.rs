//! Port of `apps/zcode-cli/packages/adapters/src/model/model-execution.ts` (1,111 lines): the
//! AI SDK model execution: provider factories, request authentication, the transport stack and
//! the provider business-error detection at the fetch boundary.
//!
//! Differences from the TypeScript:
//! - `LanguageModelFactory` is applied at once: `create_language_model` returns the model of
//!   the snapshot's model id (the TypeScript always calls the factory immediately).
//! - A provider kind whose SDK provider is not available in `zc_aisdk` (the `openai` Responses
//!   and `anthropic` kinds, see the `WAITS ON` gates) fails with the error the original throws
//!   for a provider API type it cannot build: `Unsupported Provider API type: <type>`.
//! - A thrown adapter error crosses the SDK as `AiError::Custom`: [`ProviderBusinessError`] and
//!   [`ThrownErrorRecord`] (an error that is only its JSON record, such as the TLS validation
//!   error of `failure_tls`). [`thrown_error_record`] gives the JSON record of any `AiError`.
//! - `typeof globalThis.fetch` of the network layer is `network::proxy_fetch::NetworkFetch`;
//!   it is bridged to the SDK's `Fetch` seam the way `zc_aisdk::fetch::NetFetch` bridges the
//!   `zc_net` client. A TLS failure of the network layer becomes the record of the Node
//!   `TypeError("fetch failed")` with the TLS `cause.code`, which `normalize_model_tls_failure`
//!   turns into the TLS validation error.
//! - Reading a body twice (`response.clone()`) is a read of the first bytes followed by a body
//!   that replays them before the rest (`PrefixedBody`).
//! - `withoutRequestVerificationHeaders` of the shared request-security edition removes no
//!   header in this edition (`zc_shared::request_security_edition::verification_policy`), so
//!   the static headers pass through unchanged.
//! - Account features (docs/PORTING.md section 7) are not ported: for a `zhipu-account` access
//!   `applyModelRequestAuth` does not strip the static authentication headers and no
//!   `apiKeyId` reaches the endpoint routing fetch; the request goes on with the configured
//!   headers and key, overlaid by the request auth when one is given.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_aisdk::compat_provider::{OpenAICompatibleProviderSettings, create_openai_compatible};
use zc_aisdk::error::AiError;
use zc_aisdk::fetch::{FetchFailed, FetchRequest, FetchResponse, ResponseBody, SharedFetch};
use zc_aisdk::types::LanguageModel;
use zc_contracts::Logger;
use zc_contracts::interfaces::provider_endpoint_routing_port::ProviderEndpointRoutingPort;
use zc_contracts::model::index::{ModelId, ModelProviderId};
use zc_contracts::model::invocation_context::ModelRequestAuth;
use zc_net::fetch::{FetchBody, FetchRequest as NetFetchRequest, RedirectMode};
use zc_net::headers::Headers;
use zc_net::url::address_for_message;
use zc_option_map::option_maps::{
    CompiledModelOptionMaps, ModelOptionMapSpec, ModelOptionMapSpecs, ModelOptionValues,
    compile_model_option_maps,
};
use zc_provider::config::provider_config::{ProviderAccessConfig, ProviderApiType};
use zc_provider::resolver::RegistryProviderConfig;
use zc_rt::{CancelToken, SystemClock};
use zc_shared::openrouter_attribution::with_open_router_attribution_headers;

use super::failure_tls::normalize_model_tls_failure;
use super::model_option_map_fetch::{
    CreateModelOptionMapFetchInput, RawRequestBodyCapture, create_model_option_map_fetch,
};
use super::model_request_headers::{
    HeaderRecord, merge_model_request_headers, without_model_query_source_header,
};
use super::provider_endpoint_routing_fetch::{
    CreateProviderEndpointRoutingFetchOptions, create_provider_endpoint_routing_fetch,
};
use super::request_security::{
    CreateExecutionOptions, HeaderLengths, ModelRequestSecurityPort, ModelRequestSecurityState,
    ProtectTransportInput, ProtectTransportProviderConfig, presence,
};
use super::request_security_edition::index::create_model_request_security_state;
use crate::network::proxy_fetch::{
    NetworkFetch, NetworkFetchError, NetworkProxyFetchOptions, create_network_proxy_fetch,
};

/// `AiSdkProviderKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AiSdkProviderKind {
    /// `"openai"` (the Responses API).
    OpenAI,
    /// `"anthropic"`.
    Anthropic,
    /// `"openai-compatible"`.
    OpenAICompatible,
}

impl AiSdkProviderKind {
    /// The TypeScript string.
    pub fn as_str(self) -> &'static str {
        match self {
            AiSdkProviderKind::OpenAI => "openai",
            AiSdkProviderKind::Anthropic => "anthropic",
            AiSdkProviderKind::OpenAICompatible => "openai-compatible",
        }
    }
}

/// `EnvRecord`.
pub type EnvRecord = zc_shared::runtime_env::EnvRecord;

/// `AiSdkProviderConfig`. Its debug text says of the API key only whether it is there, cuts the
/// address and names the values of the headers by their lengths.
#[derive(Clone)]
struct AiSdkProviderConfig {
    access: ProviderAccessConfig,
    kind: AiSdkProviderKind,
    api_key: Option<String>,
    base_url: String,
    headers: Option<HeaderRecord>,
    provider_options: Option<Map<String, Value>>,
    name: Option<String>,
}

impl std::fmt::Debug for AiSdkProviderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiSdkProviderConfig")
            .field("access", &self.access)
            .field("kind", &self.kind)
            .field("api_key", &presence(&self.api_key))
            .field("base_url", &address_for_message(&self.base_url))
            .field("headers", &self.headers.as_deref().map(HeaderLengths))
            .field("provider_options", &self.provider_options)
            .field("name", &self.name)
            .finish()
    }
}

/// `AiSdkModelExecutionConfig`.
#[derive(Clone, Default)]
pub struct AiSdkModelExecutionConfig {
    /// The default source headers of the execution environment; not part of the persisted
    /// provider configuration.
    pub default_headers: Option<HeaderRecord>,
    /// `endpointRoutingPort`.
    pub endpoint_routing_port: Option<Arc<dyn ProviderEndpointRoutingPort>>,
    /// `env`.
    pub env: Option<EnvRecord>,
    /// `network`.
    pub network: Option<AiSdkNetworkConfig>,
}

/// `AiSdkModelExecutionOptions`.
#[derive(Clone, Default)]
pub struct AiSdkModelExecutionOptions {
    /// `requestSecurityState`.
    pub request_security_state: Option<Arc<dyn ModelRequestSecurityState>>,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `transport`.
    pub transport: Option<NetworkFetch>,
}

/// `AiSdkNetworkConfig`. Its debug text cuts the proxy's address: a user name and a password can
/// stand in it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AiSdkNetworkConfig {
    /// `caCertFile`.
    pub ca_cert_file: Option<String>,
    /// `httpProxy`.
    pub http_proxy: Option<String>,
    /// `noProxy`.
    pub no_proxy: Option<String>,
}

impl std::fmt::Debug for AiSdkNetworkConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let http_proxy = self.http_proxy.as_deref().map(address_for_message);
        f.debug_struct("AiSdkNetworkConfig")
            .field("ca_cert_file", &self.ca_cert_file)
            .field("http_proxy", &http_proxy)
            .field("no_proxy", &self.no_proxy)
            .finish()
    }
}

/// `AiSdkResolvedModel`.
#[derive(Clone)]
pub struct AiSdkResolvedModel {
    /// `baseURL`.
    pub base_url: Option<String>,
    /// `headers`.
    pub headers: Option<HeaderRecord>,
    /// `providerId`.
    pub provider_id: ModelProviderId,
    /// `modelId`.
    pub model_id: ModelId,
    /// `model`.
    pub model: Arc<dyn LanguageModel>,
    /// `providerKind`.
    pub provider_kind: AiSdkProviderKind,
    /// `providerOptions`.
    pub provider_options: Option<Map<String, Value>>,
    /// `rawRequestBodyCapture`.
    pub raw_request_body_capture: Option<RawRequestBodyCapture>,
    /// `requestObservations`.
    pub request_observations: Option<Arc<dyn ModelRequestSecurityPort>>,
}

/// The option values of one request (`resolveRequest`'s input).
#[derive(Debug, Clone, Default)]
pub struct ResolveRequestInput {
    /// `options`.
    pub options: Option<ModelOptionValues>,
    /// `requestAuth`.
    pub request_auth: Option<ModelRequestAuth>,
}

/// `AiSdkBoundModelResolution`.
#[derive(Clone)]
pub struct AiSdkBoundModelResolution {
    /// The base model, built without request options; requests go through
    /// [`AiSdkBoundModelResolution::resolve_request`].
    pub resolved: AiSdkResolvedModel,
    execution: AiSdkModelExecution,
    snapshot: AiSdkModelSnapshot,
    option_maps: CompiledModelOptionMaps,
}

impl AiSdkBoundModelResolution {
    /// `resolveRequest({ options, requestAuth })`.
    pub fn resolve_request(
        &self,
        options: ModelOptionValues,
        request_auth: Option<&ModelRequestAuth>,
    ) -> Result<AiSdkResolvedModel, AiError> {
        self.execution.resolve_snapshot(
            &self.snapshot,
            request_auth,
            Some(&self.option_maps),
            Some(&options),
        )
    }
}

/// `ProviderFetch` (`typeof globalThis.fetch`).
type ProviderFetch = SharedFetch;

/// `ProviderCode`: a provider's own error code.
#[derive(Debug, Clone, PartialEq)]
pub enum ProviderCode {
    /// A number.
    Number(f64),
    /// A string.
    Text(String),
}

impl ProviderCode {
    /// The JSON value.
    pub fn to_json(&self) -> Value {
        match self {
            ProviderCode::Number(value) => {
                zc_json::number::canonical(*value).map_or(Value::Null, Value::Number)
            }
            ProviderCode::Text(text) => Value::String(text.clone()),
        }
    }
}

/// `ProviderBusinessErrorFetchOptions`.
#[derive(Clone)]
pub struct ProviderBusinessErrorFetchOptions {
    /// `caCertFile`.
    pub ca_cert_file: Option<String>,
    /// `endpointRoutingPort`.
    pub endpoint_routing_port: Option<Arc<dyn ProviderEndpointRoutingPort>>,
    /// `env`.
    pub env: Option<EnvRecord>,
    /// `providerId`.
    pub provider_id: String,
    /// `providerKind`.
    pub provider_kind: AiSdkProviderKind,
    /// `fetch`: the transport to wrap. When absent, the network proxy fetch of the options.
    pub fetch: Option<ProviderFetch>,
    /// `httpProxy`.
    pub http_proxy: Option<String>,
    /// `noProxy`.
    pub no_proxy: Option<String>,
}

/// `ProviderBusinessErrorOptions`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProviderBusinessErrorOptions {
    /// `providerCode`.
    pub provider_code: Option<ProviderCode>,
    /// `providerId`.
    pub provider_id: String,
    /// `providerKind`.
    pub provider_kind: Option<AiSdkProviderKind>,
    /// `providerMessage`.
    pub provider_message: Option<String>,
    /// `providerRequestId`.
    pub provider_request_id: Option<String>,
    /// `responseBodySummary`.
    pub response_body_summary: Option<Map<String, Value>>,
    /// `responseHeaders`.
    pub response_headers: Option<HeaderRecord>,
    /// `responseStatus`.
    pub response_status: Option<u16>,
    /// `statusCode`.
    pub status_code: Option<u16>,
}

/// `ProviderBusinessError`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderBusinessError {
    /// `providerCode`.
    pub provider_code: Option<ProviderCode>,
    /// `providerId`.
    pub provider_id: String,
    /// `providerKind`.
    pub provider_kind: AiSdkProviderKind,
    /// `providerMessage` (also the `message`).
    pub provider_message: String,
    /// `providerRequestId`.
    pub provider_request_id: Option<String>,
    /// `responseBodySummary`.
    pub response_body_summary: Option<Map<String, Value>>,
    /// `responseHeaders`.
    pub response_headers: Option<HeaderRecord>,
    /// `responseStatus`.
    pub response_status: Option<u16>,
    /// `statusCode`.
    pub status_code: Option<u16>,
}

impl ProviderBusinessError {
    /// `code`.
    pub const CODE: &'static str = "PROVIDER_BUSINESS_ERROR";
    /// `name`.
    pub const NAME: &'static str = "ProviderBusinessError";

    /// `new ProviderBusinessError(options)`.
    pub fn new(options: ProviderBusinessErrorOptions) -> Self {
        let provider_message = options
            .provider_message
            .as_deref()
            .and_then(normalize_provider_message)
            .unwrap_or_else(|| "Provider returned a business error.".to_string());
        ProviderBusinessError {
            provider_code: options.provider_code,
            provider_id: options.provider_id,
            provider_kind: options
                .provider_kind
                .unwrap_or(AiSdkProviderKind::OpenAICompatible),
            provider_message,
            provider_request_id: options.provider_request_id,
            response_body_summary: options.response_body_summary,
            response_headers: options.response_headers,
            response_status: options.response_status,
            status_code: options.status_code,
        }
    }

    /// The JSON record of the thrown error (`name`, `message`, then its own fields in the
    /// order the class declares them; absent fields are left out).
    pub fn to_json(&self) -> Value {
        let mut record = Map::new();
        record.insert("name".into(), json!(Self::NAME));
        record.insert("message".into(), json!(self.provider_message));
        record.insert("code".into(), json!(Self::CODE));
        record.insert("isProviderBusinessError".into(), json!(true));
        if let Some(code) = &self.provider_code {
            record.insert("providerCode".into(), code.to_json());
        }
        record.insert("providerId".into(), json!(self.provider_id));
        record.insert("providerKind".into(), json!(self.provider_kind.as_str()));
        record.insert("providerMessage".into(), json!(self.provider_message));
        if let Some(id) = &self.provider_request_id {
            record.insert("providerRequestId".into(), json!(id));
        }
        if let Some(summary) = &self.response_body_summary {
            record.insert("responseBodySummary".into(), Value::Object(summary.clone()));
        }
        if let Some(headers) = &self.response_headers {
            record.insert("responseHeaders".into(), header_record_json(headers));
        }
        if let Some(status) = self.response_status {
            record.insert("responseStatus".into(), json!(status));
        }
        if let Some(status) = self.status_code {
            record.insert("statusCode".into(), json!(status));
        }
        Value::Object(record)
    }
}

impl std::fmt::Display for ProviderBusinessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.provider_message)
    }
}

impl std::error::Error for ProviderBusinessError {}

/// `isProviderBusinessError`: over the JSON record of a thrown error.
pub fn is_provider_business_error(error: &Value) -> bool {
    error.get("isProviderBusinessError") == Some(&Value::Bool(true))
        && error.get("name").and_then(Value::as_str) == Some(ProviderBusinessError::NAME)
}

/// An error that is only its JSON record (`{ name, message, ... }`), thrown by a fetch wrapper.
#[derive(Debug, Clone, PartialEq)]
pub struct ThrownErrorRecord(pub Value);

impl std::fmt::Display for ThrownErrorRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.get("message").and_then(Value::as_str).unwrap_or(""))
    }
}

impl std::error::Error for ThrownErrorRecord {}

/// The JSON record of a thrown error: the adapter's own errors keep their fields; any other
/// error is `AiError::to_json`.
pub fn thrown_error_record(error: &AiError) -> Value {
    if let Some(business) = error.downcast_custom::<ProviderBusinessError>() {
        return business.to_json();
    }
    if let Some(record) = error.downcast_custom::<ThrownErrorRecord>() {
        return record.0.clone();
    }
    error.to_json()
}

const MAX_BUSINESS_ERROR_BODY_CHARS: usize = 64_000;
const MAX_PROVIDER_MESSAGE_CHARS: usize = 1_000;
const PROVIDER_BUSINESS_ERROR_BODY_CLEANUP_TIMEOUT_MS: u64 = 1_000;
const PROVIDER_BUSINESS_ERROR_WRAPPER_CODE: &str = "PROVIDER_BUSINESS_ERROR";
const AUTHORIZATION_HEADER_NAME: &str = "Authorization";

struct ExecutionInner {
    env: EnvRecord,
    default_headers: HeaderRecord,
    network: AiSdkNetworkConfig,
    endpoint_routing_port: Option<Arc<dyn ProviderEndpointRoutingPort>>,
    base_transport: Option<NetworkFetch>,
    provider_transports: std::sync::Mutex<Vec<(String, ProviderFetch)>>,
    request_security: Arc<dyn ModelRequestSecurityPort>,
}

/// `AiSdkModelExecution`.
#[derive(Clone)]
pub struct AiSdkModelExecution {
    inner: Arc<ExecutionInner>,
}

/// The input of [`AiSdkModelExecution::bind_model`].
#[derive(Debug, Clone)]
pub struct BindModelInput {
    /// `providerId`.
    pub provider_id: String,
    /// `modelId`.
    pub model_id: String,
    /// `providerConfig`.
    pub provider_config: RegistryProviderConfig,
    /// `supportsJsonSchemaOutput`.
    pub supports_json_schema_output: bool,
    /// `optionSpecs.reasoningLevel.map`.
    pub reasoning_level_map: String,
    /// `optionSpecs.maxOutputTokens.map`.
    pub max_output_tokens_map: String,
}

impl AiSdkModelExecution {
    /// `new AiSdkModelExecution(config, options)`.
    pub fn new(config: AiSdkModelExecutionConfig, options: AiSdkModelExecutionOptions) -> Self {
        let state = options
            .request_security_state
            .unwrap_or_else(create_model_request_security_state);
        let request_security = state.create_execution(CreateExecutionOptions {
            logger: options.logger.clone(),
        });
        AiSdkModelExecution {
            inner: Arc::new(ExecutionInner {
                env: config.env.unwrap_or_else(zc_shared::port_env::process_env),
                default_headers: config.default_headers.unwrap_or_default(),
                network: config.network.unwrap_or_default(),
                endpoint_routing_port: config.endpoint_routing_port,
                base_transport: options.transport,
                provider_transports: std::sync::Mutex::new(Vec::new()),
                request_security,
            }),
        }
    }

    /// Fixes the static provider facts of one model at creation time (`bindModel`).
    ///
    /// Request-time authentication overrides only the API key and headers; a later registry
    /// update never silently switches the endpoint, protocol, provider options or SDK factory of
    /// a model already created.
    pub fn bind_model(&self, input: BindModelInput) -> Result<AiSdkBoundModelResolution, AiError> {
        let snapshot = self.capture_model_snapshot(&input)?;
        let option_maps = compile_model_option_maps(&ModelOptionMapSpecs {
            reasoning_level: ModelOptionMapSpec {
                map: input.reasoning_level_map.clone(),
            },
            max_output_tokens: ModelOptionMapSpec {
                map: input.max_output_tokens_map.clone(),
            },
        })
        .map_err(|error| AiError::Message(error.to_string()))?;
        // Only the base model that sends no request is built here; a real request must bind the
        // complete options through resolve_request.
        let resolved = self.resolve_snapshot(&snapshot, None, None, None)?;
        Ok(AiSdkBoundModelResolution {
            resolved,
            execution: self.clone(),
            snapshot,
            option_maps,
        })
    }

    fn capture_model_snapshot(
        &self,
        input: &BindModelInput,
    ) -> Result<AiSdkModelSnapshot, AiError> {
        let mut configured_provider =
            to_ai_sdk_provider_config(&input.provider_id, &input.provider_config)?;
        // After a refactor the model SDK received only the user's headers and lost the version
        // and site attribution; they are restored at the shared binding boundary, without
        // depending on signing, without each business adding them again, and without changing
        // the provider or a bound model's configuration.
        let attribution = with_open_router_attribution_headers(
            self.inner.default_headers.clone(),
            Some(&configured_provider.base_url),
        );
        configured_provider.headers = Some(merge_model_request_headers(&[
            Some(&attribution),
            configured_provider.headers.as_ref(),
        ]));
        let api_key = resolve_api_key(&configured_provider);
        if let Some(key) = api_key.filter(|key| !key.is_empty()) {
            configured_provider.api_key = Some(key);
        }
        Ok(AiSdkModelSnapshot {
            provider_config: configured_provider,
            provider_id: input.provider_id.clone(),
            model_id: input.model_id.clone(),
            supports_json_schema_output: input.supports_json_schema_output,
        })
    }

    fn resolve_snapshot(
        &self,
        snapshot: &AiSdkModelSnapshot,
        request_auth: Option<&ModelRequestAuth>,
        option_maps: Option<&CompiledModelOptionMaps>,
        option_values: Option<&ModelOptionValues>,
    ) -> Result<AiSdkResolvedModel, AiError> {
        let provider_config = apply_model_request_auth(&snapshot.provider_config, request_auth);
        // The provider facts of model creation are frozen in this binding. A factory cached by
        // provider id would make a model created after a configuration update reuse the old
        // endpoint, headers and API key.
        let raw_request_body_capture = RawRequestBodyCapture::default();
        // apiKeyId belongs to the zhipu-account access only (not ported, docs/PORTING.md
        // section 7): no id reaches the routing fetch.
        let model = self.create_language_model(
            &snapshot.provider_id,
            &provider_config,
            option_maps,
            option_values,
            &raw_request_body_capture,
            snapshot.supports_json_schema_output,
            None,
            &snapshot.model_id,
        )?;
        Ok(AiSdkResolvedModel {
            base_url: Some(provider_config.base_url.clone()),
            headers: provider_config.headers.clone(),
            provider_id: snapshot.provider_id.clone(),
            model_id: snapshot.model_id.clone(),
            model,
            provider_kind: provider_config.kind,
            provider_options: provider_config.provider_options.clone(),
            raw_request_body_capture: Some(raw_request_body_capture),
            request_observations: Some(Arc::clone(&self.inner.request_security)),
        })
    }

    /// `createFactory(...)(modelId)`.
    #[allow(clippy::too_many_arguments)] // the TypeScript signature plus the model id
    fn create_language_model(
        &self,
        provider_id: &str,
        provider_config: &AiSdkProviderConfig,
        option_maps: Option<&CompiledModelOptionMaps>,
        option_values: Option<&ModelOptionValues>,
        raw_request_body_capture: &RawRequestBodyCapture,
        supports_json_schema_output: bool,
        api_key_id: Option<String>,
        model_id: &str,
    ) -> Result<Arc<dyn LanguageModel>, AiError> {
        let api_key = resolve_api_key(provider_config);
        // The SDK merges the factory's default headers; the static source header must be
        // removed here so that an absent one is really omitted.
        let headers = without_model_query_source_header(provider_config.headers.as_ref());
        let network_transport = self.resolve_provider_transport(provider_id);
        // The id belongs to the current attempt and must not enter the transport cached per
        // provider, or a switched account would reuse it.
        let provider_transport = match &self.inner.endpoint_routing_port {
            Some(port) => {
                create_provider_endpoint_routing_fetch(CreateProviderEndpointRoutingFetchOptions {
                    fetch: network_transport,
                    routing_port: Arc::clone(port),
                    api_key_id,
                })
            }
            None => network_transport,
        };
        let request_transport =
            self.inner
                .request_security
                .protect_transport(ProtectTransportInput {
                    provider_id: provider_id.to_string(),
                    provider_config: ProtectTransportProviderConfig {
                        access: provider_config.access.clone(),
                        base_url: provider_config.base_url.clone(),
                        api_key: provider_config.api_key.clone(),
                        headers: provider_config.headers.clone(),
                    },
                    transport: provider_transport,
                });
        let fetch = create_provider_business_error_fetch(ProviderBusinessErrorFetchOptions {
            ca_cert_file: None,
            endpoint_routing_port: None,
            env: None,
            provider_id: provider_id.to_string(),
            provider_kind: provider_config.kind,
            fetch: Some(request_transport),
            http_proxy: None,
            no_proxy: None,
        });
        let option_fetch = match (option_maps, option_values) {
            (Some(maps), Some(values)) => {
                create_model_option_map_fetch(CreateModelOptionMapFetchInput {
                    capture: Some(raw_request_body_capture.clone()),
                    fetch,
                    maps: maps.clone(),
                    values: values.clone(),
                })
            }
            _ => fetch,
        };

        match provider_config.kind {
            AiSdkProviderKind::OpenAI => {
                let provider = zc_aisdk::openai_provider::create_openai(
                    zc_aisdk::openai_provider::OpenAIProviderSettings {
                        api_key: api_key.clone(),
                        base_url: Some(provider_config.base_url.clone()),
                        fetch: Some(
                            super::openai_responses_json_compat::create_openai_responses_json_compat_fetch(
                                option_fetch,
                            ),
                        ),
                        headers: Some(to_header_list(&headers)),
                        ..Default::default()
                    },
                );
                Ok(Arc::new(provider.responses(model_id)))
            }
            AiSdkProviderKind::Anthropic => {
                // `createAnthropic` throws for an API key together with an auth token; the
                // adapter never passes a token, so the factory's `Err` is that error only.
                let provider = zc_aisdk::anthropic_provider::create_anthropic(
                    zc_aisdk::anthropic_provider::AnthropicProviderSettings {
                        api_key: api_key.clone(),
                        base_url: normalize_anthropic_base_url(Some(&provider_config.base_url)),
                        fetch: Some(
                            super::anthropic_stream_compat::create_anthropic_compat_fetch(
                                option_fetch,
                            ),
                        ),
                        headers: with_anthropic_authorization_header(
                            api_key.as_deref(),
                            Some(&headers),
                        )
                        .map(|headers| to_header_list(&headers)),
                        ..Default::default()
                    },
                )?;
                Ok(Arc::new(provider.language_model(model_id)))
            }
            AiSdkProviderKind::OpenAICompatible => {
                let provider = create_openai_compatible(OpenAICompatibleProviderSettings {
                    name: provider_config
                        .name
                        .clone()
                        .unwrap_or_else(|| provider_id.to_string()),
                    base_url: provider_config.base_url.clone(),
                    api_key,
                    fetch: Some(option_fetch),
                    headers: Some(to_header_list(&headers)),
                    // The streamed usage of OpenAI Compatible must be requested explicitly;
                    // usage is part of the execution result.
                    include_usage: Some(true),
                    // Without this the SDK defaults to false and silently downgrades a declared
                    // schema to a JSON object; the binding's frozen model fact is used, never a
                    // second capability lookup per vendor or live registry.
                    supports_structured_outputs: Some(supports_json_schema_output),
                    runtime_user_agent: None,
                });
                Ok(Arc::new(provider.chat_model(model_id)))
            }
        }
    }

    fn resolve_provider_transport(&self, provider_id: &str) -> ProviderFetch {
        let mut transports = self
            .inner
            .provider_transports
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some((_, current)) = transports.iter().find(|(id, _)| id == provider_id) {
            return Arc::clone(current);
        }
        let network_transport = create_provider_proxy_fetch(ProviderProxyFetchOptions {
            ca_cert_file: self.inner.network.ca_cert_file.clone(),
            env: Some(self.inner.env.clone()),
            fetch: self.inner.base_transport.clone(),
            http_proxy: self.inner.network.http_proxy.clone(),
            no_proxy: self.inner.network.no_proxy.clone(),
        });
        transports.push((provider_id.to_string(), Arc::clone(&network_transport)));
        network_transport
    }
}

fn resolve_api_key(provider_config: &AiSdkProviderConfig) -> Option<String> {
    provider_config.api_key.clone()
}

/// The `Record<string, string>` headers as the SDK's header list.
fn to_header_list(headers: &HeaderRecord) -> zc_aisdk::types::HeaderList {
    headers
        .iter()
        .map(|(name, value)| (name.clone(), Some(value.clone())))
        .collect()
}

#[derive(Debug, Clone)]
struct AiSdkModelSnapshot {
    supports_json_schema_output: bool,
    provider_config: AiSdkProviderConfig,
    provider_id: ModelProviderId,
    model_id: ModelId,
}

fn to_ai_sdk_provider_config(
    provider_id: &str,
    config: &RegistryProviderConfig,
) -> Result<AiSdkProviderConfig, AiError> {
    let complete = config.complete();
    let access = config
        .config()
        .access
        .clone()
        .value()
        .ok_or_else(|| AiError::Message("Provider access is not configured.".into()))?;
    let api_key = match &access {
        ProviderAccessConfig::ApiKey(api_key_access) => api_key_access
            .api_key
            .clone()
            .value()
            .filter(|key| !key.is_empty()),
        ProviderAccessConfig::ZhipuAccount(_) => None,
    };
    let headers = complete.api.headers.clone().value().map(|headers| {
        headers
            .into_iter()
            .map(|(name, value)| {
                let text = match value {
                    Value::String(text) => text,
                    other => zc_json::stringify::to_string(&other),
                };
                (name, text)
            })
            .collect::<HeaderRecord>()
    });
    let mut provider_options = Map::new();
    provider_options.insert("apiFormat".into(), json!(complete.api.type_.as_str()));
    let (kind, name) = match complete.api.type_ {
        ProviderApiType::AnthropicMessages => (AiSdkProviderKind::Anthropic, None),
        ProviderApiType::OpenaiResponses => (AiSdkProviderKind::OpenAI, None),
        ProviderApiType::OpenaiChatCompletions => (
            AiSdkProviderKind::OpenAICompatible,
            Some(provider_id.to_string()),
        ),
    };
    Ok(AiSdkProviderConfig {
        access,
        kind,
        api_key,
        base_url: complete.api.base_url.clone(),
        headers,
        provider_options: Some(provider_options),
        name,
    })
}

fn apply_model_request_auth(
    provider_config: &AiSdkProviderConfig,
    request_auth: Option<&ModelRequestAuth>,
) -> AiSdkProviderConfig {
    let Some(request_auth) = request_auth else {
        return provider_config.clone();
    };
    // `withoutRequestVerificationHeaders` removes nothing in this edition. The zhipu-account
    // stripping of static authentication headers is an account feature (not ported): the
    // static headers stay.
    let static_headers = provider_config.headers.clone().unwrap_or_default();
    let mut applied = provider_config.clone();
    if let Some(key) = request_auth.api_key.as_ref().filter(|key| !key.is_empty()) {
        applied.api_key = Some(key.clone());
    }
    applied.headers = Some(merge_model_request_headers(&[
        Some(&static_headers),
        request_auth.headers.as_ref(),
    ]));
    applied
}

/// Anthropic-compatible gateways read both `x-api-key` and a Bearer `Authorization`; an
/// explicitly configured `Authorization` keeps priority.
fn with_anthropic_authorization_header(
    api_key: Option<&str>,
    headers: Option<&HeaderRecord>,
) -> Option<HeaderRecord> {
    let Some(api_key) = api_key.filter(|key| !key.is_empty()) else {
        return headers.cloned();
    };
    if has_header(headers, AUTHORIZATION_HEADER_NAME) {
        return headers.cloned();
    }
    let mut merged = vec![(
        AUTHORIZATION_HEADER_NAME.to_string(),
        format!("Bearer {api_key}"),
    )];
    merged.extend(headers.cloned().unwrap_or_default());
    Some(merged)
}

fn has_header(headers: Option<&HeaderRecord>, name: &str) -> bool {
    headers.is_some_and(|headers| {
        headers
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case(name))
    })
}

fn normalize_anthropic_base_url(base_url: Option<&str>) -> Option<String> {
    let trimmed = base_url.map(str::trim).filter(|s| !s.is_empty())?;
    match zc_net::url::Url::parse(trimmed) {
        Ok(url) => {
            let href = url.href();
            let tail = format!("{}{}{}", url.pathname(), url.search(), url.hash());
            let prefix = href.strip_suffix(&tail).unwrap_or(&href);
            let pathname = url.pathname().trim_end_matches('/');
            let new_path = if pathname.to_lowercase().ends_with("/v1") {
                pathname.to_string()
            } else {
                // Anthropic's AI SDK provider appends /messages to baseURL, so explicit gateway
                // roots must include the /v1 API prefix at the adapter boundary.
                format!("{pathname}/v1")
            };
            Some(format!("{prefix}{new_path}{}{}", url.search(), url.hash()))
        }
        Err(_) => {
            let without_trailing_slash = trimmed.trim_end_matches('/');
            Some(if without_trailing_slash.to_lowercase().ends_with("/v1") {
                without_trailing_slash.to_string()
            } else {
                format!("{without_trailing_slash}/v1")
            })
        }
    }
}

struct BusinessErrorFetch {
    base: ProviderFetch,
    options: ProviderBusinessErrorFetchOptions,
}

impl zc_aisdk::fetch::Fetch for BusinessErrorFetch {
    fn fetch(&self, request: FetchRequest, cancel: &CancelToken) -> Result<FetchResponse, AiError> {
        let mut response = match self.base.fetch(request, cancel) {
            Ok(response) => response,
            Err(error) => return Err(normalize_tls_error(error)),
        };

        // A zcode-plan security rejection (3007) and similar cases return HTTP 403 with JSON but
        // not always `Content-Type: application/json`. Reading the body only when a heuristic
        // matched would hand the 403 to the SDK unchanged; a streamed request could then end
        // as an empty completion and core would report a suspicious empty answer.
        if !response.ok()
            && let Some(error) =
                detect_provider_business_error(&mut response, &self.options, cancel)
        {
            consume_business_error_response_body_best_effort(&mut response, cancel);
            return Err(AiError::custom(error));
        }

        if response_may_contain_sse_business_error(&response) {
            return Ok(create_provider_business_error_sse_response(
                response,
                &self.options,
            ));
        }

        if let Some(error) = detect_provider_business_error(&mut response, &self.options, cancel) {
            consume_business_error_response_body_best_effort(&mut response, cancel);
            return Err(AiError::custom(error));
        }
        Ok(response)
    }
}

/// `throw normalizeModelTlsFailure(error)` over a thrown `AiError`.
fn normalize_tls_error(error: AiError) -> AiError {
    if matches!(error, AiError::Cancelled(_)) {
        return error;
    }
    let record = thrown_error_record(&error);
    let normalized = normalize_model_tls_failure(record.clone());
    if normalized == record {
        error
    } else {
        AiError::custom(ThrownErrorRecord(normalized))
    }
}

/// `createProviderBusinessErrorFetch`.
pub fn create_provider_business_error_fetch(
    options: ProviderBusinessErrorFetchOptions,
) -> SharedFetch {
    let network_fetch = match &options.fetch {
        Some(fetch) => Arc::clone(fetch),
        None => create_provider_proxy_fetch(ProviderProxyFetchOptions {
            ca_cert_file: options.ca_cert_file.clone(),
            env: options.env.clone(),
            fetch: None,
            http_proxy: options.http_proxy.clone(),
            no_proxy: options.no_proxy.clone(),
        }),
    };
    let base = match &options.endpoint_routing_port {
        Some(port) => {
            create_provider_endpoint_routing_fetch(CreateProviderEndpointRoutingFetchOptions {
                fetch: network_fetch,
                routing_port: Arc::clone(port),
                api_key_id: None,
            })
        }
        None => network_fetch,
    };
    Arc::new(BusinessErrorFetch { base, options })
}

/// The business-error body is bounded by the 64 KB limit; the original branch is read to its
/// end so that the connection can be reused, and a body that never ends is cut by the cleanup
/// limit. A cleanup failure never replaces the provider error already parsed.
fn consume_business_error_response_body_best_effort(
    response: &mut FetchResponse,
    cancel: &CancelToken,
) {
    let clock = SystemClock::new();
    let (deadline, _timer) = cancel.with_deadline(
        &clock,
        Duration::from_millis(PROVIDER_BUSINESS_ERROR_BODY_CLEANUP_TIMEOUT_MS),
    );
    let mut buf = vec![0u8; 16 * 1024];
    while let Ok(count) = response.body.read(&mut buf, &deadline) {
        if count == 0 {
            break;
        }
    }
}

/// `ProviderProxyFetchOptions`.
struct ProviderProxyFetchOptions {
    ca_cert_file: Option<String>,
    env: Option<EnvRecord>,
    fetch: Option<NetworkFetch>,
    http_proxy: Option<String>,
    no_proxy: Option<String>,
}

/// Node's global fetch does not read HTTP_PROXY / http_proxy. Model providers and the MCP HTTP
/// transport share one proxy-aware fetch, so the egress rules cannot drift apart.
fn create_provider_proxy_fetch(options: ProviderProxyFetchOptions) -> ProviderFetch {
    let network = create_network_proxy_fetch(NetworkProxyFetchOptions {
        ca_cert_file: options.ca_cert_file,
        env: options.env,
        fetch: options.fetch,
        http_proxy: options.http_proxy,
        no_proxy: options.no_proxy,
    });
    Arc::new(NetworkTransportFetch { network })
}

/// The network layer's fetch as the SDK's `Fetch`.
struct NetworkTransportFetch {
    network: NetworkFetch,
}

struct NetworkBody {
    body: zc_net::body::Body,
}

impl ResponseBody for NetworkBody {
    fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> Result<usize, AiError> {
        self.body
            .read(buf, cancel)
            .map_err(|error| network_error(NetworkFetchError::Net(error)))
    }
}

fn network_error(error: NetworkFetchError) -> AiError {
    match error {
        NetworkFetchError::Net(zc_net::error::NetError::Cancelled(reason)) => {
            AiError::Cancelled(reason)
        }
        NetworkFetchError::Net(net @ zc_net::error::NetError::Tls { .. }) => {
            // Node: `TypeError("fetch failed", { cause })` whose cause carries the TLS code.
            AiError::custom(ThrownErrorRecord(json!({
                "name": "TypeError",
                "message": "fetch failed",
                "cause": { "name": "Error", "message": net.to_string(), "code": net.code() },
            })))
        }
        other => AiError::custom(FetchFailed {
            cause: other.to_string(),
        }),
    }
}

impl zc_aisdk::fetch::Fetch for NetworkTransportFetch {
    fn fetch(&self, request: FetchRequest, cancel: &CancelToken) -> Result<FetchResponse, AiError> {
        let mut net = NetFetchRequest::new(&request.method, &request.url);
        for (name, value) in &request.headers {
            net.headers.append(name.clone(), value.clone());
        }
        net.body = request.body.map(|text| FetchBody::Bytes(text.into_bytes()));
        net.redirect = RedirectMode::Follow;
        let response = (self.network)(net, cancel).map_err(network_error)?;
        Ok(FetchResponse {
            status: response.status,
            status_text: response.status_text.clone(),
            headers: response.headers.clone(),
            body: Box::new(NetworkBody {
                body: response.into_body(),
            }),
        })
    }
}

fn detect_provider_business_error(
    response: &mut FetchResponse,
    options: &ProviderBusinessErrorFetchOptions,
    cancel: &CancelToken,
) -> Option<ProviderBusinessError> {
    if !response_may_contain_business_json(response) {
        return None;
    }
    let text = read_limited_response_text(response, cancel)?;
    if text.trim().is_empty() {
        return None;
    }
    let body: Value = serde_json::from_str(&text).ok()?;
    let failure = read_provider_business_failure_from_body(&body)?;
    Some(ProviderBusinessError::new(ProviderBusinessErrorOptions {
        provider_code: failure.provider_code,
        provider_id: options.provider_id.clone(),
        provider_kind: Some(options.provider_kind),
        provider_message: failure.provider_message,
        provider_request_id: failure.provider_request_id,
        response_body_summary: Some(failure.response_body_summary),
        // A ProviderBusinessError of the fetch layer bypasses APICallError; without the response
        // headers retry-after / retry-after-ms would be lost before the retry computation.
        response_headers: Some(response.header_record()),
        response_status: Some(response.status),
        status_code: failure.status_code,
    }))
}

/// A business failure read from a body.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderBusinessFailure {
    /// `providerCode`.
    pub provider_code: Option<ProviderCode>,
    /// `providerMessage`.
    pub provider_message: Option<String>,
    /// `providerRequestId`.
    pub provider_request_id: Option<String>,
    /// `responseBodySummary`.
    pub response_body_summary: Map<String, Value>,
    /// `statusCode`.
    pub status_code: Option<u16>,
}

/// Reads a zcode-plan style business error from an HTTP JSON body (also used by the failure
/// classifier on the APICallError path).
pub fn read_provider_business_failure_from_body(body: &Value) -> Option<ProviderBusinessFailure> {
    let record = body.as_object()?;
    let provider_code = read_provider_code(record);
    let provider_message = read_provider_message(record);
    let failed_by_success = record.get("success") == Some(&Value::Bool(false));
    let failed_by_code = is_non_zero_provider_code(provider_code.as_ref());
    if !failed_by_success && !failed_by_code {
        return None;
    }
    Some(ProviderBusinessFailure {
        status_code: provider_code_to_status_code(provider_code.as_ref()),
        provider_code,
        provider_message,
        provider_request_id: read_provider_request_id(record),
        response_body_summary: summarize_provider_business_body(record),
    })
}

/// `providerCode ?? error.providerCode ?? error_code ?? error.error_code ?? code ?? error.code`:
/// the outer `code` of a second wrap is ZCode's own PROVIDER_BUSINESS_ERROR; the real upstream
/// code is in providerCode, and `code` is read only without one.
fn read_provider_code(record: &Map<String, Value>) -> Option<ProviderCode> {
    let error_record = record.get("error").and_then(Value::as_object);
    let from_error = |key: &str| error_record.and_then(|error| to_provider_code(error.get(key)));
    to_provider_code(record.get("providerCode"))
        .or_else(|| from_error("providerCode"))
        .or_else(|| to_provider_code(record.get("error_code")))
        .or_else(|| from_error("error_code"))
        .or_else(|| to_provider_code(record.get("code")))
        .or_else(|| from_error("code"))
}

fn response_may_contain_business_json(response: &FetchResponse) -> bool {
    // Every non-2xx body is parsed for a business code (403/3007, 429/3002, ...), without
    // guessing from Content-Type.
    if !response.ok() {
        return true;
    }
    let content_type = response
        .headers
        .get("content-type")
        .map(str::to_lowercase)
        .unwrap_or_default();
    if content_type.contains("event-stream") {
        return false;
    }
    if content_type.contains("json") {
        return true;
    }
    parse_content_length(response.headers.get("content-length"))
        .is_some_and(|length| length <= MAX_BUSINESS_ERROR_BODY_CHARS as f64)
}

/// Reads the body text when it is at most 64,000 UTF-16 units; the bytes read are replayed to
/// the next reader of the response (the TypeScript reads a `response.clone()`).
fn read_limited_response_text(
    response: &mut FetchResponse,
    cancel: &CancelToken,
) -> Option<String> {
    if parse_content_length(response.headers.get("content-length"))
        .is_some_and(|length| length > MAX_BUSINESS_ERROR_BODY_CHARS as f64)
    {
        return None;
    }
    let mut decoder = Utf8StreamDecoder::default();
    let mut read = Vec::new();
    let mut text = String::new();
    let mut buf = vec![0u8; 16 * 1024];
    let outcome = loop {
        match response.body.read(&mut buf, cancel) {
            Ok(0) => {
                text.push_str(&decoder.finish());
                break (zc_json::utf16::len(&text) <= MAX_BUSINESS_ERROR_BODY_CHARS).then_some(());
            }
            Ok(count) => {
                read.extend_from_slice(&buf[..count]);
                text.push_str(&decoder.decode(&buf[..count]));
                if zc_json::utf16::len(&text) > MAX_BUSINESS_ERROR_BODY_CHARS {
                    break None;
                }
            }
            Err(_) => break None,
        }
    };
    let inner = std::mem::replace(
        &mut response.body,
        Box::new(zc_aisdk::fetch::BytesBody::new(Vec::new())),
    );
    response.body = Box::new(PrefixedBody {
        prefix: read,
        position: 0,
        inner,
    });
    outcome.map(|()| text)
}

/// A body that replays bytes already read before the rest of the original body.
struct PrefixedBody {
    prefix: Vec<u8>,
    position: usize,
    inner: Box<dyn ResponseBody>,
}

impl ResponseBody for PrefixedBody {
    fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> Result<usize, AiError> {
        if self.position < self.prefix.len() {
            cancel.check()?;
            let rest = &self.prefix[self.position..];
            let count = rest.len().min(buf.len());
            buf[..count].copy_from_slice(&rest[..count]);
            self.position += count;
            return Ok(count);
        }
        self.inner.read(buf, cancel)
    }
}

/// `TextDecoder` with `{ stream: true }`: invalid sequences become U+FFFD, an incomplete
/// sequence at the end waits for the next chunk.
#[derive(Default)]
pub(crate) struct Utf8StreamDecoder {
    pending: Vec<u8>,
}

impl Utf8StreamDecoder {
    pub(crate) fn decode(&mut self, chunk: &[u8]) -> String {
        self.pending.extend_from_slice(chunk);
        let mut out = String::new();
        let mut start = 0;
        loop {
            match std::str::from_utf8(&self.pending[start..]) {
                Ok(valid) => {
                    out.push_str(valid);
                    start = self.pending.len();
                    break;
                }
                Err(error) => {
                    let valid_end = start + error.valid_up_to();
                    out.push_str(&String::from_utf8_lossy(&self.pending[start..valid_end]));
                    match error.error_len() {
                        Some(length) => {
                            out.push('\u{FFFD}');
                            start = valid_end + length;
                        }
                        None => {
                            start = valid_end;
                            break;
                        }
                    }
                }
            }
        }
        self.pending.drain(..start);
        out
    }

    pub(crate) fn finish(&mut self) -> String {
        let rest = std::mem::take(&mut self.pending);
        String::from_utf8_lossy(&rest).into_owned()
    }
}

fn parse_content_length(value: Option<&str>) -> Option<f64> {
    let value = value.filter(|v| !v.is_empty())?;
    let parsed = zc_json::number::parse_js_number(value);
    (parsed.is_finite() && parsed >= 0.0).then_some(parsed)
}

fn response_may_contain_sse_business_error(response: &FetchResponse) -> bool {
    response
        .headers
        .get("content-type")
        .is_some_and(|value| value.to_lowercase().contains("event-stream"))
}

fn create_provider_business_error_sse_response(
    response: FetchResponse,
    options: &ProviderBusinessErrorFetchOptions,
) -> FetchResponse {
    let mut headers = Headers::new();
    for (name, value) in response.headers.iter() {
        headers.append(name.to_string(), value.to_string());
    }
    headers.remove("content-length");
    headers.remove("content-encoding");
    let response_headers = response.header_record();
    FetchResponse {
        status: response.status,
        status_text: response.status_text.clone(),
        headers,
        body: Box::new(ProviderBusinessErrorSseBody {
            inner: response.body,
            decoder: Utf8StreamDecoder::default(),
            pending: String::new(),
            out: Vec::new(),
            out_position: 0,
            failure: None,
            ended: false,
            context: SseFailureContext {
                provider_id: options.provider_id.clone(),
                provider_kind: options.provider_kind,
                response_status: response.status,
                response_headers,
            },
        }),
    }
}

struct SseFailureContext {
    provider_id: String,
    provider_kind: AiSdkProviderKind,
    response_status: u16,
    response_headers: HeaderRecord,
}

/// `createProviderBusinessErrorSseTransform`: passes complete SSE frames through and errors the
/// stream at the first frame that reports a business failure.
struct ProviderBusinessErrorSseBody {
    inner: Box<dyn ResponseBody>,
    decoder: Utf8StreamDecoder,
    pending: String,
    out: Vec<u8>,
    out_position: usize,
    failure: Option<ProviderBusinessError>,
    ended: bool,
    context: SseFailureContext,
}

impl ProviderBusinessErrorSseBody {
    /// `emitCompleteProviderBusinessSseFrames`.
    fn emit_complete_frames(&mut self) {
        loop {
            let Some((index, separator)) = find_sse_frame_separator(&self.pending) else {
                return;
            };
            let frame = self.pending[..index].to_string();
            self.pending = self.pending[index + separator.len()..].to_string();
            if !self.emit_frame(&frame, separator) {
                self.pending.clear();
                return;
            }
        }
    }

    /// `emitProviderBusinessSseFrame`.
    fn emit_frame(&mut self, frame: &str, separator: &str) -> bool {
        if let Some(failure) = detect_provider_business_sse_frame_failure(frame) {
            // Some OpenAI-compatible providers report a business error only in an SSE error frame
            // of an HTTP 200; the original response headers are kept so that a rate limit's
            // retry-after reaches the retry backoff.
            self.failure = Some(ProviderBusinessError::new(ProviderBusinessErrorOptions {
                provider_code: failure.provider_code,
                provider_id: self.context.provider_id.clone(),
                provider_kind: Some(self.context.provider_kind),
                provider_message: failure.provider_message,
                provider_request_id: failure.provider_request_id,
                response_body_summary: Some(failure.response_body_summary),
                response_headers: Some(self.context.response_headers.clone()),
                response_status: Some(self.context.response_status),
                status_code: failure.status_code,
            }));
            // WHATWG `controller.error` resets the readable queue: every frame enqueued and not
            // yet read is dropped. `out` is filled only once the reader has taken all of it, so
            // it holds exactly the earlier frames of this same chunk (measured on the original,
            // lanes/t15/claims_probe.ts: the text frame before the error frame never arrives).
            self.out.clear();
            self.out_position = 0;
            return false;
        }
        self.out.extend_from_slice(frame.as_bytes());
        self.out.extend_from_slice(separator.as_bytes());
        true
    }
}

impl ResponseBody for ProviderBusinessErrorSseBody {
    fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> Result<usize, AiError> {
        let mut chunk = vec![0u8; buf.len().max(1)];
        loop {
            if self.out_position < self.out.len() {
                let rest = &self.out[self.out_position..];
                let count = rest.len().min(buf.len());
                buf[..count].copy_from_slice(&rest[..count]);
                self.out_position += count;
                if self.out_position == self.out.len() {
                    self.out.clear();
                    self.out_position = 0;
                }
                return Ok(count);
            }
            if let Some(failure) = &self.failure {
                return Err(AiError::custom(failure.clone()));
            }
            if self.ended {
                return Ok(0);
            }
            let count = self.inner.read(&mut chunk, cancel)?;
            if count == 0 {
                // flush
                let rest = self.decoder.finish();
                self.pending.push_str(&rest);
                self.emit_complete_frames();
                if self.failure.is_none() && !self.pending.is_empty() {
                    let frame = std::mem::take(&mut self.pending);
                    self.emit_frame(&frame, "");
                }
                self.ended = true;
                continue;
            }
            let text = self.decoder.decode(&chunk[..count]);
            self.pending.push_str(&text);
            self.emit_complete_frames();
        }
    }
}

/// `SSE_FRAME_SEPARATOR_PATTERN` (`/\r\n\r\n|\n\n|\r\r/`): the leftmost match.
fn find_sse_frame_separator(text: &str) -> Option<(usize, &'static str)> {
    let bytes = text.as_bytes();
    (0..bytes.len()).find_map(|index| {
        let rest = &bytes[index..];
        ["\r\n\r\n", "\n\n", "\r\r"]
            .into_iter()
            .find(|separator| rest.starts_with(separator.as_bytes()))
            .map(|separator| (index, separator))
    })
}

fn detect_provider_business_sse_frame_failure(frame: &str) -> Option<ProviderBusinessFailure> {
    let sse = read_sse_frame(frame);
    let data = sse.data.as_deref().map(str::trim)?;
    if data.is_empty() || data == "[DONE]" {
        return None;
    }
    let body = safe_parse_record(data)?;
    if let Some(business_failure) =
        read_provider_business_failure_from_body(&Value::Object(body.clone()))
    {
        return Some(ProviderBusinessFailure {
            provider_request_id: read_provider_request_id(&body),
            ..business_failure
        });
    }
    if sse.event.as_deref().map(str::to_lowercase).as_deref() != Some("error") {
        return None;
    }
    // A wrapper code never overrides the real providerCode.
    let provider_code = read_provider_code(&body);
    Some(ProviderBusinessFailure {
        status_code: provider_code_to_status_code(provider_code.as_ref()),
        provider_code,
        provider_message: read_provider_message(&body),
        provider_request_id: read_provider_request_id(&body),
        response_body_summary: summarize_provider_business_body(&body),
    })
}

struct SseFrame {
    data: Option<String>,
    event: Option<String>,
}

fn read_sse_frame(frame: &str) -> SseFrame {
    let mut data_lines: Vec<String> = Vec::new();
    let mut event = None;
    for raw_line in split_sse_lines(frame) {
        if let Some(value) = raw_line.strip_prefix("event:") {
            event = Some(trim_sse_field_value(value).to_string());
            continue;
        }
        let Some(value) = raw_line.strip_prefix("data:") else {
            continue;
        };
        data_lines.push(trim_sse_field_value(value).to_string());
    }
    SseFrame {
        data: (!data_lines.is_empty()).then(|| data_lines.join("\n")),
        event,
    }
}

/// `frame.split(/\r\n|\n|\r/)`.
fn split_sse_lines(frame: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let bytes = frame.as_bytes();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\r' => {
                lines.push(&frame[start..index]);
                index += if bytes.get(index + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = index;
            }
            b'\n' => {
                lines.push(&frame[start..index]);
                index += 1;
                start = index;
            }
            _ => index += 1,
        }
    }
    lines.push(&frame[start..]);
    lines
}

fn trim_sse_field_value(value: &str) -> &str {
    value.strip_prefix(' ').unwrap_or(value)
}

fn safe_parse_record(value: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str::<Value>(value) {
        Ok(Value::Object(record)) => Some(record),
        _ => None,
    }
}

fn is_non_zero_provider_code(value: Option<&ProviderCode>) -> bool {
    match value {
        None => false,
        Some(ProviderCode::Number(number)) => number.is_finite() && *number != 0.0,
        Some(ProviderCode::Text(text)) => {
            let normalized = text.trim();
            if normalized.is_empty() {
                return false;
            }
            let numeric = zc_json::number::parse_js_number(normalized);
            if numeric.is_finite() {
                numeric != 0.0
            } else {
                true
            }
        }
    }
}

fn provider_code_to_status_code(value: Option<&ProviderCode>) -> Option<u16> {
    match value? {
        ProviderCode::Number(number) if number.is_finite() => http_status_code(number.trunc()),
        ProviderCode::Number(_) => None,
        ProviderCode::Text(text) => {
            let normalized = text.trim();
            if normalized.is_empty() || !normalized.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            http_status_code(zc_json::number::parse_js_number(normalized))
        }
    }
}

/// `isHttpStatusCode`: an integer from 100 to 599.
fn http_status_code(value: f64) -> Option<u16> {
    (value.fract() == 0.0 && (100.0..=599.0).contains(&value)).then_some(value as u16)
}

fn to_provider_code(value: Option<&Value>) -> Option<ProviderCode> {
    match value? {
        Value::Number(number) => number
            .as_f64()
            .filter(|n| n.is_finite())
            .map(ProviderCode::Number),
        Value::String(text) if !text.trim().is_empty() => {
            let normalized = text.trim();
            if normalized.to_uppercase() == PROVIDER_BUSINESS_ERROR_WRAPPER_CODE {
                None
            } else {
                Some(ProviderCode::Text(normalized.to_string()))
            }
        }
        _ => None,
    }
}

fn read_provider_message(record: &Map<String, Value>) -> Option<String> {
    let error_record = record.get("error").and_then(Value::as_object);
    let message = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .and_then(normalize_provider_message)
    };
    message(record.get("msg"))
        .or_else(|| message(record.get("message")))
        .or_else(|| message(error_record.and_then(|error| error.get("msg"))))
        .or_else(|| message(error_record.and_then(|error| error.get("message"))))
        .or_else(|| message(record.get("error")))
}

fn read_provider_request_id(record: &Map<String, Value>) -> Option<String> {
    let error_record = record.get("error").and_then(Value::as_object);
    let id = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .and_then(normalize_provider_id)
    };
    let from_error = |key: &str| id(error_record.and_then(|error| error.get(key)));
    id(record.get("request_id"))
        .or_else(|| id(record.get("requestId")))
        .or_else(|| id(record.get("id")))
        .or_else(|| from_error("request_id"))
        .or_else(|| from_error("requestId"))
        .or_else(|| from_error("id"))
}

/// `value.trim().replace(/\s+/g, " ")`, cut at 1,000 UTF-16 units plus `...`.
fn normalize_provider_message(value: &str) -> Option<String> {
    let mut normalized = String::new();
    let mut in_space = false;
    for c in value
        .trim_matches(zc_json::number::is_js_whitespace)
        .chars()
    {
        if zc_json::number::is_js_whitespace(c) {
            if !in_space {
                normalized.push(' ');
            }
            in_space = true;
        } else {
            normalized.push(c);
            in_space = false;
        }
    }
    if normalized.is_empty() {
        return None;
    }
    Some(truncate_provider_text(normalized))
}

fn normalize_provider_id(value: &str) -> Option<String> {
    let normalized = value.trim_matches(zc_json::number::is_js_whitespace);
    if normalized.is_empty() {
        return None;
    }
    Some(truncate_provider_text(normalized.to_string()))
}

fn truncate_provider_text(text: String) -> String {
    if zc_json::utf16::len(&text) > MAX_PROVIDER_MESSAGE_CHARS {
        format!(
            "{}...",
            zc_json::utf16::slice(&text, 0, MAX_PROVIDER_MESSAGE_CHARS as i64)
        )
    } else {
        text
    }
}

fn summarize_provider_business_body(record: &Map<String, Value>) -> Map<String, Value> {
    let mut summary = Map::new();
    summary.insert("keys".into(), first_keys(record));
    for key in [
        "success",
        "code",
        "error_code",
        "msg",
        "message",
        "request_id",
        "requestId",
    ] {
        copy_scalar(record, &mut summary, key);
    }
    if let Some(error_record) = record.get("error").and_then(Value::as_object) {
        let mut error_summary = Map::new();
        error_summary.insert("keys".into(), first_keys(error_record));
        for key in [
            "code",
            "error_code",
            "msg",
            "message",
            "request_id",
            "requestId",
            "type",
        ] {
            copy_scalar(error_record, &mut error_summary, key);
        }
        summary.insert("error".into(), Value::Object(error_summary));
    }
    summary
}

/// `Object.keys(record).slice(0, 20)` in JavaScript key order.
fn first_keys(record: &Map<String, Value>) -> Value {
    Value::Array(
        zc_json::stringify::js_entries(record)
            .into_iter()
            .take(20)
            .map(|(key, _)| Value::String(key.to_string()))
            .collect(),
    )
}

/// Copies a scalar (`undefined` included: an absent key is not copied, as `JSON` drops an
/// `undefined` value).
fn copy_scalar(source: &Map<String, Value>, target: &mut Map<String, Value>, key: &str) {
    if let Some(value @ (Value::Null | Value::String(_) | Value::Number(_) | Value::Bool(_))) =
        source.get(key)
    {
        target.insert(key.into(), value.clone());
    }
}

fn header_record_json(headers: &HeaderRecord) -> Value {
    let mut record = Map::new();
    for (name, value) in headers {
        record.insert(name.clone(), Value::String(value.clone()));
    }
    Value::Object(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_business_failures_and_status_codes() {
        let body = json!({"success": false, "code": "429", "msg": "  too   many\nrequests ", "request_id": "r1"});
        let failure = read_provider_business_failure_from_body(&body)
            .unwrap_or_else(|| panic!("success:false is a failure"));
        assert_eq!(
            failure.provider_code,
            Some(ProviderCode::Text("429".into()))
        );
        assert_eq!(failure.status_code, Some(429));
        assert_eq!(
            failure.provider_message.as_deref(),
            Some("too many requests")
        );
        assert_eq!(failure.provider_request_id.as_deref(), Some("r1"));
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(failure.response_body_summary)),
            r#"{"keys":["success","code","msg","request_id"],"success":false,"code":"429","msg":"  too   many\nrequests ","request_id":"r1"}"#
        );
        assert!(read_provider_business_failure_from_body(&json!({"code": 0})).is_none());
        let wrapped = json!({"code": "PROVIDER_BUSINESS_ERROR", "providerCode": 1302});
        let failure = read_provider_business_failure_from_body(&wrapped)
            .unwrap_or_else(|| panic!("providerCode 1302 is a failure"));
        assert_eq!(failure.provider_code, Some(ProviderCode::Number(1302.0)));
        assert_eq!(failure.status_code, None);
    }

    #[test]
    fn splits_sse_frames_at_the_leftmost_separator() {
        assert_eq!(find_sse_frame_separator("a\r\rb\n\n"), Some((1, "\r\r")));
        assert_eq!(
            find_sse_frame_separator("a\r\n\r\nb"),
            Some((1, "\r\n\r\n"))
        );
        let frame = read_sse_frame("event: error\r\ndata: {\"code\":1}");
        assert_eq!(frame.event.as_deref(), Some("error"));
        assert_eq!(frame.data.as_deref(), Some("{\"code\":1}"));
    }

    /// What the scripted server saw of one request.
    #[derive(Debug, Clone, PartialEq)]
    struct SeenRequest {
        path: String,
        headers: Vec<(String, Option<String>)>,
        body: String,
    }

    /// Serves `body` (with `content_type`) to every request on 127.0.0.1, runs `run` against
    /// the base URL, stops the server and returns what `run` returned and the requests seen.
    fn with_scripted_provider<T: Send + 'static>(
        content_type: &'static str,
        body: &'static str,
        header_names: &'static [&'static str],
        run: impl FnOnce(String) -> T + Send + 'static,
    ) -> (T, Vec<SeenRequest>) {
        let server = zc_net::server::Server::bind("127.0.0.1:0").expect("a local port binds");
        let base = format!("http://{}", server.local_addr());
        let seen: Arc<std::sync::Mutex<Vec<SeenRequest>>> = Arc::default();
        let server_seen = Arc::clone(&seen);
        let stop = CancelToken::new();
        let server_stop = stop.clone();
        let server_thread = zc_rt::registry::spawn("m1-scripted-provider", move || {
            let handler =
                move |request: &mut zc_net::server::IncomingRequest<'_>,
                      response: &mut zc_net::server::ResponseWriter<'_>| {
                    let path = request.path().to_string();
                    let headers = header_names
                        .iter()
                        .map(|name| (name.to_string(), request.header(name).map(str::to_string)))
                        .collect();
                    let bytes = request.read_body_all()?;
                    server_seen
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .push(SeenRequest {
                            path,
                            headers,
                            body: String::from_utf8_lossy(&bytes).into_owned(),
                        });
                    response
                        .status(200)
                        .header("content-type", content_type)
                        .send(body.as_bytes())
                };
            server.serve(handler, &server_stop)
        });
        let (done, result) = zc_rt::mailbox::mailbox();
        let client = zc_rt::registry::spawn("m1-scripted-client", move || {
            let _ = done.send(run(base));
        });
        let value = result
            .recv_timeout(Duration::from_secs(60), &CancelToken::new())
            .ok()
            .flatten();
        stop.cancel(zc_rt::CancelReason::Shutdown);
        let served = server_thread.join();
        let _ = client.join();
        assert!(served.is_ok(), "the server thread ends");
        let value = value.expect("the client ends within 60 s");
        let requests = seen.lock().unwrap_or_else(|p| p.into_inner()).clone();
        (value, requests)
    }

    fn scripted_execution() -> AiSdkModelExecution {
        AiSdkModelExecution::new(
            AiSdkModelExecutionConfig {
                env: Some(Default::default()),
                ..Default::default()
            },
            AiSdkModelExecutionOptions::default(),
        )
    }

    fn provider_config(kind: AiSdkProviderKind, base_url: String) -> AiSdkProviderConfig {
        AiSdkProviderConfig {
            access: ProviderAccessConfig::ApiKey(
                zc_provider::config::provider_config::ApiKeyAccessConfig::new(Default::default()),
            ),
            kind,
            api_key: Some("test-key".into()),
            base_url,
            headers: Some(vec![("X-Custom".into(), "c1".into())]),
            provider_options: None,
            name: None,
        }
    }

    #[test]
    fn the_debug_texts_of_provider_configurations_hold_no_secret() {
        let secret = "invented-secret-0123";
        let address = format!("https://u:{secret}@example.com/v1?key={secret}");
        let cut = "\"https://example.com/v1?...\"";
        let headers = Some(vec![("KEY".to_string(), secret.to_string())]);
        let plain = || provider_config(AiSdkProviderKind::OpenAI, "https://example.com".into());
        let keyed = AiSdkProviderConfig {
            api_key: Some(secret.to_string()),
            ..plain()
        };
        let access = plain().access;
        let transport = |base_url: &str, api_key: Option<&str>, headers: Option<HeaderRecord>| {
            format!(
                "{:?}",
                ProtectTransportProviderConfig {
                    access: access.clone(),
                    base_url: base_url.to_string(),
                    api_key: api_key.map(str::to_string),
                    headers,
                }
            )
        };
        let keyed_access = {
            use zc_provider::config::provider_config::{
                ApiKeyAccessConfig, ApiKeyAccessConfigInput,
            };
            ProviderAccessConfig::ApiKey(ApiKeyAccessConfig::new(ApiKeyAccessConfigInput {
                api_key: zc_json::Maybe::Value(secret.to_string()),
                ..ApiKeyAccessConfigInput::default()
            }))
        };
        let cases = [
            (
                "AiSdkProviderConfig.access",
                format!(
                    "{:?}",
                    AiSdkProviderConfig {
                        access: keyed_access,
                        ..plain()
                    }
                ),
                "type_: ApiKey, api_key: \"present\"".to_string(),
            ),
            (
                "AiSdkProviderConfig.api_key",
                format!("{keyed:?}"),
                "kind: OpenAI, api_key: \"present\"".to_string(),
            ),
            (
                "AiSdkProviderConfig.base_url",
                format!(
                    "{:?}",
                    AiSdkProviderConfig {
                        base_url: address.clone(),
                        ..plain()
                    }
                ),
                format!("base_url: {cut}"),
            ),
            (
                "AiSdkProviderConfig.headers",
                format!(
                    "{:?}",
                    AiSdkProviderConfig {
                        headers: headers.clone(),
                        ..plain()
                    }
                ),
                "headers: Some({\"KEY\": 20 bytes})".to_string(),
            ),
            (
                "AiSdkModelSnapshot, the holder",
                format!(
                    "{:?}",
                    AiSdkModelSnapshot {
                        supports_json_schema_output: false,
                        provider_config: keyed,
                        provider_id: "p".into(),
                        model_id: "m".into(),
                    }
                ),
                "api_key: \"present\"".to_string(),
            ),
            (
                "ProtectTransportProviderConfig.api_key",
                transport("u", Some(secret), None),
                "base_url: \"u\", api_key: \"present\", headers: None".to_string(),
            ),
            (
                "ProtectTransportProviderConfig.base_url",
                transport(&address, None, None),
                format!("base_url: {cut}, api_key: \"absent\""),
            ),
            (
                "ProtectTransportProviderConfig.headers",
                transport("u", None, headers),
                "headers: Some({\"KEY\": 20 bytes})".to_string(),
            ),
            (
                "AiSdkNetworkConfig.http_proxy",
                format!(
                    "{:?}",
                    AiSdkNetworkConfig {
                        http_proxy: Some(address.clone()),
                        ..AiSdkNetworkConfig::default()
                    }
                ),
                format!("ca_cert_file: None, http_proxy: Some({cut}), no_proxy: None"),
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

    /// The stream parts of one `do_stream` call as `type` / text pairs.
    fn stream_summary(model: Arc<dyn LanguageModel>) -> Result<Vec<(String, String)>, AiError> {
        use zc_aisdk::types::{CallOptions, Message, StreamPart, TextPart, UserPart};
        let cancel = CancelToken::new();
        let options = CallOptions {
            prompt: vec![Message::User {
                content: vec![UserPart::Text(TextPart {
                    text: "Hi".into(),
                    provider_options: None,
                })],
                provider_options: None,
            }],
            include_raw_chunks: Some(false),
            ..CallOptions::default()
        };
        let mut result = model.do_stream(options, &cancel)?;
        let mut parts = Vec::new();
        while let Some(part) = result.stream.next(&cancel)? {
            let text = match &part {
                StreamPart::TextDelta { delta, .. } => delta.clone(),
                StreamPart::Finish { finish_reason, .. } => {
                    finish_reason.unified.as_str().to_string()
                }
                _ => String::new(),
            };
            let kind = part.to_json()["type"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            parts.push((kind, text));
        }
        Ok(parts)
    }

    const ANTHROPIC_SSE: &str = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",",
        "\"model\":\"claude-test\",\"usage\":{\"input_tokens\":3,\"output_tokens\":1}}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,",
        "\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,",
        "\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":",
        "\"end_turn\"},\"usage\":{\"output_tokens\":2}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    );

    #[test]
    fn anthropic_kind_builds_the_messages_model_and_streams_from_a_scripted_server() {
        let (parts, requests) = with_scripted_provider(
            "text/event-stream",
            ANTHROPIC_SSE,
            &[
                "x-api-key",
                "authorization",
                "anthropic-version",
                "x-custom",
            ],
            |base| {
                let execution = scripted_execution();
                let config = provider_config(AiSdkProviderKind::Anthropic, base);
                let model = execution.create_language_model(
                    "anthropic-test",
                    &config,
                    None,
                    None,
                    &RawRequestBodyCapture::default(),
                    false,
                    None,
                    "claude-test",
                )?;
                assert_eq!(model.provider(), "anthropic.messages");
                stream_summary(model)
            },
        );
        let parts = parts.expect("the stream runs");
        let kinds: Vec<&str> = parts.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "stream-start",
                "response-metadata",
                "text-start",
                "text-delta",
                "text-end",
                "finish"
            ]
        );
        assert_eq!(parts[3].1, "hello");
        assert_eq!(parts[5].1, "stop");
        assert_eq!(requests.len(), 1);
        // normalizeAnthropicBaseUrl appends /v1; the SDK appends /messages.
        assert_eq!(requests[0].path, "/v1/messages");
        assert_eq!(
            requests[0].headers,
            vec![
                ("x-api-key".to_string(), Some("test-key".to_string())),
                (
                    "authorization".to_string(),
                    Some("Bearer test-key".to_string())
                ),
                (
                    "anthropic-version".to_string(),
                    Some("2023-06-01".to_string())
                ),
                ("x-custom".to_string(), Some("c1".to_string())),
            ]
        );
        assert_eq!(
            requests[0].body,
            r#"{"model":"claude-test","max_tokens":4096,"messages":[{"role":"user","content":[{"type":"text","text":"Hi"}]}],"stream":true}"#
        );
    }

    const OPENAI_RESPONSES_SSE: &str = concat!(
        "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":",
        "\"resp_1\",\"created_at\":1700000000,\"model\":\"gpt-test\"}}\n\n",
        "event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",",
        "\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\"}}\n\n",
        "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",",
        "\"item_id\":\"msg_1\",\"delta\":\"hello\"}\n\n",
        "event: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",",
        "\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_1\"}}\n\n",
        "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":",
        "{\"usage\":{\"input_tokens\":3,\"output_tokens\":2}}}\n\n",
    );

    #[test]
    fn openai_kind_builds_the_responses_model_and_streams_from_a_scripted_server() {
        let (parts, requests) = with_scripted_provider(
            "text/event-stream",
            OPENAI_RESPONSES_SSE,
            &["authorization", "x-custom"],
            |base| {
                let execution = scripted_execution();
                let config = provider_config(AiSdkProviderKind::OpenAI, format!("{base}/v1"));
                let model = execution.create_language_model(
                    "openai-test",
                    &config,
                    None,
                    None,
                    &RawRequestBodyCapture::default(),
                    false,
                    None,
                    "gpt-test",
                )?;
                assert_eq!(model.provider(), "openai.responses");
                stream_summary(model)
            },
        );
        let parts = parts.expect("the stream runs");
        let kinds: Vec<&str> = parts.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "stream-start",
                "response-metadata",
                "text-start",
                "text-delta",
                "text-end",
                "finish"
            ]
        );
        assert_eq!(parts[3].1, "hello");
        assert_eq!(parts[5].1, "stop");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path, "/v1/responses");
        assert_eq!(
            requests[0].headers,
            vec![
                (
                    "authorization".to_string(),
                    Some("Bearer test-key".to_string())
                ),
                ("x-custom".to_string(), Some("c1".to_string())),
            ]
        );
        assert_eq!(
            requests[0].body,
            r#"{"model":"gpt-test","input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],"stream":true}"#
        );
    }
}
