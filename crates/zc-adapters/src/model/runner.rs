//! Port of `apps/zcode-cli/packages/adapters/src/model/runner.ts` (408 lines): the AI SDK model
//! adapter. `createModel` binds a provider model once and returns an executable model handle
//! whose executor runs the streaming and generating runners.
//!
//! Differences from the TypeScript:
//! - The executor is [`AiSdkModelExecutor`], a type implementing `ModelExecutor`; the call-level
//!   context is the explicit `ModelInvocationContext` argument (the TypeScript reads it with
//!   `getCurrentModelInvocationContext()`).
//! - The account request auth refresh (`refreshRuntimeHeadersBeforeAttempt`, the off-peak and
//!   highspeed request auth, `assertSameBoundModel`, `hasRequestAuth`) is not ported
//!   (docs/PORTING.md section 7): every attempt uses the configured headers and key.
//! - The adapter takes a clock (`Date.now()`, the backoff sleep and the idle timer of the
//!   runners); `None` is the system clock.
//! - `createModel` returns the binding error instead of throwing it.
//! - The stream's errors cross the contracts `ModelEventStream` as `ModelProtocolError` with the
//!   adapter error's code, message and context (the contracts stream has one error type).

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use zc_aisdk::error::AiError;
use zc_contracts::Logger;
use zc_contracts::interfaces::provider_endpoint_routing_port::ProviderEndpointRoutingPort;
use zc_contracts::model::index::{
    ModelNetworkStatusEvent, ModelProtocolError, ModelRequestFailedStatusEvent, ModelStatusSink,
    ModelTextRequest,
};
use zc_contracts::model::invocation_context::{ModelInvocationContext, ModelRequestDependencies};
use zc_contracts::model::model::{
    Model, ModelEvent, ModelEventStream, ModelOptionSpecs, ModelOptions, ModelResult,
};
use zc_contracts::telemetry::index::{ModelApiCallObservation, ModelReasoningCallHint};
use zc_contracts::tools::tool_search::ToolSearchCapability;
use zc_option_map::option_maps::ModelOptionValues;
use zc_provider::resolver::{
    RegistryModelConfig, RegistryProviderAccessObject, RegistryProviderConfig,
};
use zc_rt::{CancelToken, Clock, SystemClock};

use super::errors::AiSdkModelAdapterError;
use super::model::{
    CreateModelOptions, ModelExecutionRequest, ModelExecutor, RequiredModelOptions, create_model,
};
use super::model_execution::{
    AiSdkBoundModelResolution, AiSdkModelExecution, AiSdkModelExecutionConfig,
    AiSdkModelExecutionOptions, AiSdkNetworkConfig, AiSdkProviderKind, BindModelInput, EnvRecord,
};
use super::model_request_headers::HeaderRecord;
use super::reasoning_history_normalization::{ReasoningTargetModel, normalize_reasoning_history};
use super::request_security::ModelRequestSecurityState;
use super::retry_budget::resolve_retry_options_for_budget;
pub use super::retry_policy::AiSdkModelRetryOptions;
use super::retry_policy::{ResolvedAiSdkModelRetryOptions, resolve_ai_sdk_model_retry_options};
use super::runner_generate::{RunGenerateTextInput, run_generate_text};
use super::runner_runtime::{
    AiSdkModelRuntime, AiSdkModelTextRequest, ResolvedAiSdkModel, default_runtime,
};
use super::runner_stream::{RunStreamText, RunStreamTextInput, run_stream_text};
use super::stream_idle_timeout::DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS;
use super::tool_search::{ToolSearchAccess, resolve_tool_search_capability};

pub use super::runner_normalization::{normalize_usage, to_model_stream_event};
pub use super::runner_runtime::{
    AiSdkGenerateTextOptions, AiSdkGenerateTextResult, AiSdkStreamTextOptions,
    AiSdkStreamTextResult,
};

/// `AiSdkModelAdapterOptions`.
#[derive(Clone, Default)]
pub struct AiSdkModelAdapterOptions {
    /// `defaultHeaders`.
    pub default_headers: Option<HeaderRecord>,
    /// `requestSecurityState`.
    pub request_security_state: Option<Arc<dyn ModelRequestSecurityState>>,
    /// `endpointRoutingPort`.
    pub endpoint_routing_port: Option<Arc<dyn ProviderEndpointRoutingPort>>,
    /// `network`.
    pub network: Option<AiSdkNetworkConfig>,
    /// `runtime`.
    pub runtime: Option<Arc<dyn AiSdkModelRuntime>>,
    /// `env` (`None` is the process environment).
    pub env: Option<EnvRecord>,
    /// `debugDir`.
    pub debug_dir: Option<String>,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `retry`.
    pub retry: Option<AiSdkModelRetryOptions>,
    /// `statusSink`.
    pub status_sink: Option<Arc<dyn ModelStatusSink>>,
    /// `streamIdleTimeoutMs`.
    pub stream_idle_timeout_ms: Option<f64>,
    /// `modelIoFullRetentionEnabled`.
    pub model_io_full_retention_enabled: Option<bool>,
    /// The clock of the runners (`None` is the system clock).
    pub clock: Option<Arc<dyn Clock>>,
}

/// `CreateAiSdkModelOptions`.
#[derive(Clone)]
pub struct CreateAiSdkModelOptions {
    /// `providerId`.
    pub provider_id: String,
    /// `modelId`.
    pub model_id: String,
    /// `providerConfig`.
    pub provider_config: RegistryProviderConfig,
    /// `modelConfig`.
    pub model_config: RegistryModelConfig,
    /// `displayName`.
    pub display_name: Option<String>,
    /// `options`.
    pub options: Option<ModelOptions>,
    /// `requestDependencies` (only the account request auth reads it; not ported).
    pub request_dependencies: Option<ModelRequestDependencies>,
}

/// Why [`AiSdkModelAdapter::create_model`] failed (the TypeScript throws these).
#[derive(Debug, Clone)]
pub enum CreateAiSdkModelError {
    /// The model execution could not bind the provider model.
    Execution(AiError),
    /// The model handle rejected its options.
    Protocol(ModelProtocolError),
}

impl fmt::Display for CreateAiSdkModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CreateAiSdkModelError::Execution(error) => write!(f, "{error}"),
            CreateAiSdkModelError::Protocol(error) => f.write_str(&error.message),
        }
    }
}

impl std::error::Error for CreateAiSdkModelError {}

/// The state the adapter shares with the executors it creates.
struct AdapterShared {
    runtime: Arc<dyn AiSdkModelRuntime>,
    env: EnvRecord,
    debug_dir: Option<String>,
    logger: Option<Arc<dyn Logger>>,
    retry: ResolvedAiSdkModelRetryOptions,
    status_sink: Mutex<Option<Arc<dyn ModelStatusSink>>>,
    stream_idle_timeout_ms: f64,
    model_io_full_retention_enabled: AtomicBool,
    clock: Arc<dyn Clock>,
}

impl AdapterShared {
    fn status_sink(&self) -> Option<Arc<dyn ModelStatusSink>> {
        self.status_sink
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

/// `AiSdkModelAdapter`.
pub struct AiSdkModelAdapter {
    execution: AiSdkModelExecution,
    shared: Arc<AdapterShared>,
}

impl AiSdkModelAdapter {
    /// `new AiSdkModelAdapter(options)`.
    pub fn new(options: AiSdkModelAdapterOptions) -> Self {
        let execution = AiSdkModelExecution::new(
            AiSdkModelExecutionConfig {
                default_headers: options.default_headers.clone(),
                endpoint_routing_port: options.endpoint_routing_port.clone(),
                env: options.env.clone(),
                network: options.network.clone(),
            },
            AiSdkModelExecutionOptions {
                request_security_state: options.request_security_state.clone(),
                logger: options.logger.clone(),
                transport: None,
            },
        );
        let env = options
            .env
            .clone()
            .unwrap_or_else(zc_shared::port_env::process_env);
        let retry_env = env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let retry = resolve_ai_sdk_model_retry_options(options.retry.as_ref(), &retry_env);
        AiSdkModelAdapter {
            execution,
            shared: Arc::new(AdapterShared {
                runtime: options.runtime.unwrap_or_else(default_runtime),
                env,
                debug_dir: options.debug_dir,
                logger: options.logger,
                retry,
                status_sink: Mutex::new(options.status_sink),
                stream_idle_timeout_ms: options
                    .stream_idle_timeout_ms
                    .unwrap_or(DEFAULT_MODEL_STREAM_IDLE_TIMEOUT_MS as f64),
                model_io_full_retention_enabled: AtomicBool::new(
                    options.model_io_full_retention_enabled.unwrap_or(false),
                ),
                clock: options
                    .clock
                    .unwrap_or_else(|| Arc::new(SystemClock::new())),
            }),
        }
    }

    /// `setModelIoFullRetentionEnabled`.
    pub fn set_model_io_full_retention_enabled(&self, enabled: bool) {
        self.shared
            .model_io_full_retention_enabled
            .store(enabled, Ordering::SeqCst);
    }

    /// The switch as it stands. The original has no such reader; its caller is the test of the app
    /// factory (`ZCodeAppModel` in crates/zc-bootstrap/src/app/create_app.rs).
    pub fn model_io_full_retention_enabled(&self) -> bool {
        self.shared
            .model_io_full_retention_enabled
            .load(Ordering::SeqCst)
    }

    /// `addStatusSink`.
    pub fn add_status_sink(&self, sink: Arc<dyn ModelStatusSink>) {
        let mut slot = self
            .shared
            .status_sink
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let combined: Arc<dyn ModelStatusSink> = match slot.take() {
            Some(current) if !Arc::ptr_eq(&current, &sink) => {
                // Several sinks run independently: one sink's failure must neither affect the
                // others nor block the original call chain (a Rust sink cannot fail).
                Arc::new(CombinedStatusSink { current, sink })
            }
            _ => sink,
        };
        *slot = Some(combined);
    }

    /// `createModel`.
    pub fn create_model(
        &self,
        options: CreateAiSdkModelOptions,
    ) -> Result<Box<dyn Model>, CreateAiSdkModelError> {
        let model_config = options.model_config.complete().clone();
        let option_specs: ModelOptionSpecs = model_config.option_specs.clone();
        let bound_resolution = self
            .execution
            .bind_model(BindModelInput {
                provider_id: options.provider_id.clone(),
                model_id: options.model_id.clone(),
                provider_config: options.provider_config.clone(),
                supports_json_schema_output: model_config.properties.supports_json_schema_output,
                reasoning_level_map: option_specs.reasoning_level.map.clone(),
                max_output_tokens_map: option_specs.max_output_tokens.map.clone(),
            })
            .map_err(CreateAiSdkModelError::Execution)?;
        let properties = model_config.properties;
        // An account access is not carried: the account features are not ported.
        let resolved = ResolvedAiSdkModel {
            resolved: bound_resolution.resolved.clone(),
            properties,
        };
        let provider = options.provider_config.complete();
        let mode = match &provider.access {
            RegistryProviderAccessObject::ZhipuAccount(access) => serde_json::to_value(access.mode)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string)),
            RegistryProviderAccessObject::ApiKey(_) => None,
        };
        let tool_search: ToolSearchCapability = resolve_tool_search_capability(
            provider.api.type_.as_str(),
            ToolSearchAccess {
                type_: provider.access.type_str(),
                mode: mode.as_deref(),
            },
        );
        let executor = AiSdkModelExecutor {
            shared: Arc::clone(&self.shared),
            resolved: resolved.clone(),
            bound_resolution,
        };
        create_model(CreateModelOptions {
            request_capabilities: Some(zc_contracts::model::model::ModelRequestCapabilities {
                tool_search: Some(tool_search),
            }),
            provider_id: resolved.provider_id.clone(),
            model_id: resolved.model_id.clone(),
            display_name: options.display_name,
            properties,
            option_specs,
            options: options.options,
            executor: Arc::new(executor),
        })
        .map_err(CreateAiSdkModelError::Protocol)
    }
}

/// The fan-out of two status sinks made by `addStatusSink`.
struct CombinedStatusSink {
    current: Arc<dyn ModelStatusSink>,
    sink: Arc<dyn ModelStatusSink>,
}

impl ModelStatusSink for CombinedStatusSink {
    fn publish(&self, event: &ModelNetworkStatusEvent) {
        self.current.publish(event);
        self.sink.publish(event);
    }

    fn publish_failure(
        &self,
        event: &ModelRequestFailedStatusEvent,
        error: &(dyn std::error::Error + Send + Sync),
    ) {
        self.current.publish_failure(event, error);
        self.sink.publish_failure(event, error);
    }
}

/// The executor `createModel` builds: `generateText` and `streamText` of the adapter over one
/// bound model.
pub struct AiSdkModelExecutor {
    shared: Arc<AdapterShared>,
    resolved: ResolvedAiSdkModel,
    bound_resolution: AiSdkBoundModelResolution,
}

impl AiSdkModelExecutor {
    /// `toLegacyRequest`.
    fn to_legacy_request(
        &self,
        request: ModelExecutionRequest,
        invocation: &ModelInvocationContext,
    ) -> AiSdkModelTextRequest {
        let options: RequiredModelOptions = request.options;
        // The request records only the public level it selected; guessing enabled or disabled
        // from level names such as none/off would take provider dialects for shared meaning.
        let model_call = {
            let base = invocation.model_call.clone().unwrap_or_default();
            let reasoning = base.reasoning.clone().unwrap_or_default();
            let requested_level = if options.reasoning_level.is_empty() {
                reasoning.requested_level.clone()
            } else {
                Some(options.reasoning_level.clone())
            };
            ModelApiCallObservation {
                reasoning: Some(ModelReasoningCallHint {
                    requested_level,
                    ..reasoning
                }),
                ..base
            }
        };
        AiSdkModelTextRequest {
            request: ModelTextRequest {
                tool_search_enabled: request.tool_search_enabled,
                messages: request.messages,
                tools: request.tools,
                response_json_schema: request.response_json_schema,
                cancel: request.cancel,
                metadata: invocation.metadata.clone(),
                status_sink: invocation.status_sink.clone(),
                trace_context: invocation.trace_context.clone(),
                model_call: Some(model_call),
                model_request_session_type: invocation.model_request_session_type,
                model_retry_budget: invocation.model_retry_budget,
                model_request_admission: invocation.model_request_admission.clone(),
                stream_idle_timeout_retry_number: invocation.stream_idle_timeout_retry_number,
                stream_recovery: invocation.stream_recovery.clone(),
                preserve_provider_stream_boundaries: invocation.preserve_provider_stream_boundaries,
                ..ModelTextRequest::default()
            },
            max_output_tokens: Some(options.max_output_tokens),
            stream_idle_timeout_retry_number: invocation.stream_idle_timeout_retry_number,
            preserve_provider_stream_boundaries: invocation.preserve_provider_stream_boundaries,
        }
    }

    /// `resolveForRequest`: every attempt resolves the bound model with the request's options
    /// and the configured headers and key.
    fn resolve_for_request(
        &self,
        options: &RequiredModelOptions,
    ) -> Arc<dyn Fn() -> Result<ResolvedAiSdkModel, AiError> + Send + Sync> {
        let bound_resolution = self.bound_resolution.clone();
        let properties = self.resolved.properties;
        let values = ModelOptionValues {
            reasoning_level: Some(options.reasoning_level.clone()),
            max_output_tokens: u64::try_from(options.max_output_tokens).unwrap_or(0),
        };
        Arc::new(move || {
            Ok(ResolvedAiSdkModel {
                resolved: bound_resolution.resolve_request(values.clone(), None)?,
                properties,
            })
        })
    }

    fn stream_text_with_resolved(
        &self,
        request: AiSdkModelTextRequest,
        resolve_model: Arc<dyn Fn() -> Result<ResolvedAiSdkModel, AiError> + Send + Sync>,
    ) -> RunStreamText {
        let projected_request = project_request_history(request, &self.resolved);
        // A single-attempt budget (an execution-scoped handle with selectionFallback) reduces
        // maxAttempts to 1.
        let retry = resolve_retry_options_for_budget(
            self.shared.retry,
            projected_request.model_retry_budget,
        );
        run_stream_text(RunStreamTextInput {
            debug_dir: self.shared.debug_dir.clone(),
            env: self.shared.env.clone(),
            logger: self.shared.logger.clone(),
            request: projected_request,
            resolve_model,
            resolved: self.resolved.clone(),
            retry,
            runtime: Arc::clone(&self.shared.runtime),
            status_sink: self.shared.status_sink(),
            stream_idle_timeout_ms: self.shared.stream_idle_timeout_ms,
            model_io_full_retention_enabled: self
                .shared
                .model_io_full_retention_enabled
                .load(Ordering::SeqCst),
            clock: Arc::clone(&self.shared.clock),
        })
    }
}

impl ModelExecutor for AiSdkModelExecutor {
    fn generate_text(
        &self,
        request: ModelExecutionRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<ModelResult, ModelProtocolError> {
        let resolve_model = self.resolve_for_request(&request.options);
        let legacy_request = self.to_legacy_request(request, invocation);
        let projected_request = project_request_history(legacy_request, &self.resolved);
        run_generate_text(RunGenerateTextInput {
            debug_dir: self.shared.debug_dir.clone(),
            env: self.shared.env.clone(),
            logger: self.shared.logger.clone(),
            retry: resolve_retry_options_for_budget(
                self.shared.retry,
                projected_request.model_retry_budget,
            ),
            request: projected_request,
            resolve_model,
            resolved: self.resolved.clone(),
            runtime: Arc::clone(&self.shared.runtime),
            status_sink: self.shared.status_sink(),
            model_io_full_retention_enabled: self
                .shared
                .model_io_full_retention_enabled
                .load(Ordering::SeqCst),
            clock: Arc::clone(&self.shared.clock),
        })
        .map_err(to_protocol_error)
    }

    fn stream_text(
        &self,
        request: ModelExecutionRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
        let resolve_model = self.resolve_for_request(&request.options);
        let legacy_request = self.to_legacy_request(request, invocation);
        Ok(Box::new(AiSdkModelEventStream {
            inner: self.stream_text_with_resolved(legacy_request, resolve_model),
        }))
    }
}

/// The adapter's stream as the contracts `ModelEventStream`.
struct AiSdkModelEventStream {
    inner: RunStreamText,
}

impl ModelEventStream for AiSdkModelEventStream {
    fn next(&mut self, cancel: &CancelToken) -> Result<Option<ModelEvent>, ModelProtocolError> {
        self.inner.next(cancel).map_err(to_protocol_error)
    }
}

/// The adapter error as the contracts protocol error (code, message, context and cause).
pub fn to_protocol_error(error: Box<AiSdkModelAdapterError>) -> ModelProtocolError {
    let error = *error;
    ModelProtocolError {
        cause: error.cause.map(Box::new),
        ..ModelProtocolError::new(error.code, error.message, error.context)
    }
}

/// `projectRequestHistory`.
fn project_request_history(
    request: AiSdkModelTextRequest,
    resolved: &ResolvedAiSdkModel,
) -> AiSdkModelTextRequest {
    if resolved.provider_kind != AiSdkProviderKind::Anthropic {
        return request;
    }
    // Structural normalization used to live in the serializer every physical request passes,
    // so a signature repair retry deleted the assistant placeholder just added and merged the
    // user again. The logical request entry projects once; later attempts reuse or derive from
    // this request-local history.
    let messages = normalize_reasoning_history(
        &request.messages,
        Some(&ReasoningTargetModel {
            provider_id: resolved.provider_id.clone(),
            model_id: resolved.model_id.clone(),
        }),
    );
    if messages == request.messages {
        return request;
    }
    let mut projected = request;
    projected.request.messages = messages;
    projected
}

#[cfg(test)]
mod tests {
    //! The stream path end to end: `create_model` over [`AiSdkModelExecutor`] against a scripted
    //! OpenAI-compatible server on 127.0.0.1, compared event for event with what the original
    //! adapter yields for the same bodies (`lanes/t15/stream_probe.ts`, run under `./x js`).

    use std::collections::{BTreeMap, HashMap};
    use std::time::Duration;

    use serde_json::{Map, Value, json};
    use zc_contracts::model::model::ModelRequest;
    use zc_net::server::Server;
    use zc_provider::config::schema::{parse_model_config, parse_provider_config};
    use zc_provider::resolver::{create_registry_model_config, create_registry_provider_config};

    use super::*;

    fn sse(chunks: &[Value], done: bool) -> String {
        let mut body: String = chunks
            .iter()
            .map(|c| format!("data: {}\n\n", zc_json::stringify::to_string(c)))
            .collect();
        if done {
            body.push_str("data: [DONE]\n\n");
        }
        body
    }

    fn chunk(delta: Value, finish: Option<&str>) -> Value {
        json!({
            "id": "chatcmpl-probe", "object": "chat.completion.chunk", "created": 1,
            "model": "probe-model",
            "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }],
        })
    }

    /// The bodies of `lanes/t15/stream_probe.ts`: (case, status, content type, body).
    fn cases() -> Vec<(&'static str, u16, &'static str, String)> {
        let usage = json!({
            "id": "chatcmpl-probe", "object": "chat.completion.chunk", "created": 1,
            "model": "probe-model", "choices": [],
            "usage": { "prompt_tokens": 3, "completion_tokens": 2, "total_tokens": 5 },
        });
        let event_stream = "text/event-stream";
        vec![
            (
                "text",
                200,
                event_stream,
                sse(
                    &[
                        chunk(json!({"role": "assistant", "content": "Hello"}), None),
                        chunk(json!({"content": " world"}), None),
                        chunk(json!({}), Some("stop")),
                    ],
                    true,
                ),
            ),
            (
                "tool",
                200,
                event_stream,
                sse(
                    &[
                        chunk(
                            json!({"role": "assistant", "tool_calls": [{"index": 0,
                                "id": "call_1", "type": "function", "function": {
                                "name": "get_weather", "arguments": "{\"city\":"}}]}),
                            None,
                        ),
                        chunk(
                            json!({"tool_calls": [{"index": 0,
                                "function": {"arguments": "\"Paris\"}"}}]}),
                            None,
                        ),
                        chunk(json!({}), Some("tool_calls")),
                    ],
                    true,
                ),
            ),
            (
                "reasoning",
                200,
                event_stream,
                sse(
                    &[
                        chunk(
                            json!({"role": "assistant", "reasoning_content": "think"}),
                            None,
                        ),
                        chunk(json!({"content": "ok"}), None),
                        chunk(json!({}), Some("stop")),
                    ],
                    true,
                ),
            ),
            (
                "usage",
                200,
                event_stream,
                sse(
                    &[
                        chunk(json!({"role": "assistant", "content": "hi"}), None),
                        chunk(json!({}), Some("stop")),
                        usage,
                    ],
                    true,
                ),
            ),
            (
                "http500",
                500,
                "application/json",
                r#"{"error":{"message":"boom","type":"server_error"}}"#.to_string(),
            ),
            (
                "cut",
                200,
                event_stream,
                sse(
                    &[chunk(
                        json!({"role": "assistant", "content": "partial"}),
                        None,
                    )],
                    false,
                ),
            ),
        ]
    }

    /// What the original printed (`./x js lanes/t15/stream_probe.ts`, lines CASE to HITS).
    const ORIGINAL: &str = r#"CASE	text
EVENT	{"type":"start"}
EVENT	{"type":"text_start","id":"txt-0"}
EVENT	{"type":"text_delta","id":"txt-0","text":"Hello"}
EVENT	{"type":"text_delta","id":"txt-0","text":" world"}
EVENT	{"type":"text_end","id":"txt-0"}
EVENT	{"type":"finish","finishReason":"stop","providerMetadata":{"rawFinishReason":"stop"},"usage":{}}
END
HITS	1
CASE	tool
EVENT	{"type":"start"}
EVENT	{"type":"tool_input_start","id":"call_1","toolName":"get_weather"}
EVENT	{"type":"tool_input_delta","id":"call_1","delta":"{\"city\":"}
EVENT	{"type":"tool_input_delta","id":"call_1","delta":"\"Paris\"}"}
EVENT	{"type":"tool_input_end","id":"call_1"}
EVENT	{"type":"tool_call","toolCall":{"id":"call_1","name":"get_weather","input":{"city":"Paris"}}}
EVENT	{"type":"finish","finishReason":"tool-calls","providerMetadata":{"rawFinishReason":"tool_calls"},"usage":{}}
END
HITS	1
CASE	reasoning
EVENT	{"type":"start"}
EVENT	{"type":"reasoning_start","id":"reasoning-0"}
EVENT	{"type":"reasoning_delta","id":"reasoning-0","text":"think"}
EVENT	{"type":"reasoning_end","id":"reasoning-0"}
EVENT	{"type":"text_start","id":"txt-0"}
EVENT	{"type":"text_delta","id":"txt-0","text":"ok"}
EVENT	{"type":"text_end","id":"txt-0"}
EVENT	{"type":"finish","finishReason":"stop","providerMetadata":{"rawFinishReason":"stop"},"usage":{}}
END
HITS	1
CASE	usage
EVENT	{"type":"start"}
EVENT	{"type":"text_start","id":"txt-0"}
EVENT	{"type":"text_delta","id":"txt-0","text":"hi"}
EVENT	{"type":"text_end","id":"txt-0"}
EVENT	{"type":"finish","finishReason":"stop","providerMetadata":{"rawFinishReason":"stop"},"usage":{"inputTokens":3,"outputTokens":2,"totalTokens":5,"cacheReadTokens":0,"reasoningTokens":0}}
END
HITS	1
CASE	http500
ERROR	{"code":"model_request_failed","message":"Provider returned a server error.","reason":"server_error","retryable":true,"statusCode":500,"source":"provider","errorPhase":"stream","attempt":2,"maxAttempts":2}
HITS	2
CASE	cut
EVENT	{"type":"start"}
EVENT	{"type":"text_start","id":"txt-0"}
EVENT	{"type":"text_delta","id":"txt-0","text":"partial"}
EVENT	{"type":"text_end","id":"txt-0"}
EVENT	{"type":"finish","finishReason":"other","usage":{}}
END
HITS	1"#;

    fn adapter() -> AiSdkModelAdapter {
        AiSdkModelAdapter::new(AiSdkModelAdapterOptions {
            env: Some(BTreeMap::new()),
            retry: Some(AiSdkModelRetryOptions {
                max_attempts: Some(2.0),
                base_delay_ms: Some(0.0),
                backoff_factor: Some(1.0),
                max_delay_ms: Some(0.0),
                jitter: Some(false),
            }),
            stream_idle_timeout_ms: Some(10_000.0),
            ..AiSdkModelAdapterOptions::default()
        })
    }

    fn create(adapter: &AiSdkModelAdapter, base_url: &str) -> Box<dyn Model> {
        let provider = parse_provider_config(&json!({
            "access": { "type": "api-key", "apiKey": "probe-dummy-key" },
            "api": { "type": "openai-chat-completions", "baseUrl": base_url },
            "group": "standard-personal",
            "builtinModelIds": [],
            "personalModelIds": [],
            "visibility": "visible",
        }))
        .expect("the probe provider config parses");
        let model = parse_model_config(&json!({
            "enabled": true,
            "properties": {
                "requiresMfjsToolSchema": false, "contextWindow": 200000,
                "inputFormat": { "supportsText": true, "supportsImage": false,
                    "supportsVideo": false, "supportsAudio": false, "supportsPdf": false },
                "outputFormat": { "supportsText": true }, "supportsToolCall": true,
                "supportsJsonSchemaOutput": false, "supportsNativeWebSearch": false,
                "supportsMidConversationSystem": true,
            },
            "optionSpecs": {
                "reasoningLevel": { "values": ["disabled"], "map": "{}" },
                "maxOutputTokens": { "max": 1000000,
                    "map": "{\"max_completion_tokens\": maxOutputTokens}" },
            },
        }))
        .expect("the probe model config parses");
        adapter
            .create_model(CreateAiSdkModelOptions {
                provider_id: "probe".into(),
                model_id: "probe-model".into(),
                provider_config: create_registry_provider_config(&provider, None)
                    .expect("the probe provider config is complete"),
                model_config: create_registry_model_config(&model, None)
                    .expect("the probe model config is complete"),
                display_name: None,
                options: Some(ModelOptions {
                    reasoning_level: Some("disabled".into()),
                    max_output_tokens: Some(1000),
                }),
                request_dependencies: None,
            })
            .expect("the probe model binds")
    }

    fn error_line(error: &ModelProtocolError) -> String {
        let context = error.context.clone().unwrap_or_default();
        let mut out = Map::new();
        out.insert("code".into(), json!(error.code.as_str()));
        out.insert("message".into(), json!(error.message));
        for key in [
            "reason",
            "retryable",
            "statusCode",
            "source",
            "errorPhase",
            "attempt",
            "maxAttempts",
        ] {
            if let Some(value) = context.get(key) {
                out.insert(key.into(), value.clone());
            }
        }
        format!(
            "ERROR\t{}",
            zc_json::stringify::to_string(&Value::Object(out))
        )
    }

    fn run_cases(base: &str, hits: &Mutex<HashMap<String, u32>>) -> Vec<String> {
        let names: Vec<&str> = cases().into_iter().map(|(name, ..)| name).collect();
        run_stream_cases(base, &names, hits)
    }

    fn run_stream_cases(
        base: &str,
        names: &[&str],
        hits: &Mutex<HashMap<String, u32>>,
    ) -> Vec<String> {
        let adapter = adapter();
        let tools: Vec<zc_contracts::model::index::ModelToolContract> =
            serde_json::from_value(json!([{
                "name": "get_weather", "description": "Weather of a city.",
                "inputSchema": { "type": "object",
                    "properties": { "city": { "type": "string" } }, "required": ["city"] },
            }]))
            .expect("the probe tool parses");
        let mut lines = Vec::new();
        for &name in names {
            let model = create(&adapter, &format!("{base}/{name}/v1"));
            lines.push(format!("CASE\t{name}"));
            let request = ModelRequest {
                messages: serde_json::from_value(json!([{ "role": "user", "content": "hi" }]))
                    .expect("the probe message parses"),
                tools: name.starts_with("tool").then(|| tools.clone()),
                ..ModelRequest::default()
            };
            let cancel = CancelToken::new();
            match model.stream_text(&request, &ModelInvocationContext::default()) {
                Err(error) => lines.push(error_line(&error)),
                Ok(mut stream) => loop {
                    match stream.next(&cancel) {
                        Ok(Some(event)) => lines.push(format!(
                            "EVENT\t{}",
                            serde_json::to_string(&event).expect("events serialize")
                        )),
                        Ok(None) => {
                            lines.push("END".into());
                            break;
                        }
                        Err(error) => {
                            lines.push(error_line(&error));
                            break;
                        }
                    }
                },
            }
            let count = hits
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(name)
                .copied()
                .unwrap_or(0);
            lines.push(format!("HITS\t{count}"));
        }
        lines
    }

    type Case = (&'static str, u16, &'static str, String);
    type Hits = Arc<Mutex<HashMap<String, u32>>>;

    /// Serves `table` on 127.0.0.1 (path `/<case>/...`), runs `run` against it on a thread
    /// under a 120 s deadline, stops and joins the server, and returns the lines `run` printed.
    fn with_scripted_server(
        table: Vec<Case>,
        run: impl FnOnce(&str, &Hits) -> Vec<String> + Send + 'static,
    ) -> Vec<String> {
        let server = Server::bind("127.0.0.1:0").expect("a local port binds");
        let base = format!("http://{}", server.local_addr());
        let hits: Hits = Arc::new(Mutex::new(HashMap::new()));
        let server_hits = Arc::clone(&hits);
        let stop = CancelToken::new();
        let server_stop = stop.clone();
        let server_thread = zc_rt::registry::spawn("t15-probe-server", move || {
            let handler =
                move |request: &mut zc_net::server::IncomingRequest<'_>,
                      response: &mut zc_net::server::ResponseWriter<'_>| {
                    let name = request.path().split('/').nth(1).unwrap_or("").to_string();
                    request.read_body_all()?;
                    *server_hits
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .entry(name.clone())
                        .or_insert(0) += 1;
                    match table.iter().find(|(case, ..)| *case == name) {
                        Some((_, status, content_type, body)) => {
                            let response = response
                                .status(*status)
                                .header("content-type", content_type);
                            // `lanes/t15/stream_probe2.ts` sends `retry-after: 0` with its 429.
                            let response = if *status == 429 {
                                response.header("retry-after", "0")
                            } else {
                                response
                            };
                            response.send(body.as_bytes())
                        }
                        None => response.status(404).send_text("no case"),
                    }
                };
            server.serve(handler, &server_stop)
        });

        let (done, result) = zc_rt::mailbox::mailbox();
        let run_hits = Arc::clone(&hits);
        let runner = zc_rt::registry::spawn("t15-probe-client", move || {
            let _ = done.send(run(&base, &run_hits));
        });
        let lines = result
            .recv_timeout(Duration::from_secs(120), &CancelToken::new())
            .ok()
            .flatten();
        stop.cancel(zc_rt::CancelReason::Shutdown);
        let served = server_thread.join();
        let lines = lines.expect("the cases end within 120 s");
        let _ = runner.join();
        assert!(served.is_ok(), "the server thread ends");
        lines
    }

    fn assert_lines(lines: &[String], original: &str) {
        let expected: Vec<&str> = original.lines().collect();
        for (index, (got, want)) in lines.iter().zip(expected.iter()).enumerate() {
            assert_eq!(got, want, "line {index} differs from the original");
        }
        assert_eq!(lines.len(), expected.len(), "line count: {lines:#?}");
    }

    #[test]
    fn the_retention_switch_is_read_as_it_was_set() {
        let adapter = AiSdkModelAdapter::new(AiSdkModelAdapterOptions {
            env: Some(EnvRecord::new()),
            ..Default::default()
        });
        assert!(!adapter.model_io_full_retention_enabled(), "by default");
        adapter.set_model_io_full_retention_enabled(true);
        assert!(adapter.model_io_full_retention_enabled(), "switched on");
        adapter.set_model_io_full_retention_enabled(false);
        assert!(!adapter.model_io_full_retention_enabled(), "switched off");
    }

    #[test]
    fn stream_text_runs_against_a_scripted_server_like_the_original() {
        let lines = with_scripted_server(cases(), |base, hits| run_cases(base, hits));
        assert_lines(&lines, ORIGINAL);
    }

    fn call(index: u32, id: Option<&str>, name: Option<&str>, args: &str) -> Value {
        let mut value = json!({ "index": index });
        let map = value.as_object_mut().expect("an object literal");
        if let Some(id) = id {
            map.insert("id".into(), json!(id));
            map.insert("type".into(), json!("function"));
        }
        let mut function = Map::new();
        if let Some(name) = name {
            function.insert("name".into(), json!(name));
        }
        function.insert("arguments".into(), json!(args));
        map.insert("function".into(), Value::Object(function));
        value
    }

    /// The bodies of `lanes/t15/stream_probe2.ts`.
    fn more_stream_cases() -> Vec<Case> {
        let event_stream = "text/event-stream";
        let data = |c: Value| format!("data: {}\n\n", zc_json::stringify::to_string(&c));
        let done = "data: [DONE]\n\n";
        vec![
            (
                "sse-business-error",
                200,
                event_stream,
                format!(
                    "{}event: error\ndata: {}\n\n",
                    data(chunk(
                        json!({"role": "assistant", "content": "Hello"}),
                        None
                    )),
                    r#"{"error":{"code":"1302","message":"Rate limit reached"}}"#
                ),
            ),
            (
                "tool-two",
                200,
                event_stream,
                [
                    data(chunk(
                        json!({"role": "assistant", "tool_calls": [call(0, Some("call_1"),
                            Some("get_weather"), "{\"city\":\"Paris\"}")]}),
                        None,
                    )),
                    data(chunk(
                        json!({"tool_calls": [call(1, Some("call_2"), Some("get_weather"),
                            "{\"city\":\"Rome\"}")]}),
                        None,
                    )),
                    data(chunk(json!({}), Some("tool_calls"))),
                    done.to_string(),
                ]
                .concat(),
            ),
            (
                "tool-pieces",
                200,
                event_stream,
                [
                    data(chunk(
                        json!({"role": "assistant", "tool_calls": [call(0, Some("call_1"),
                            Some("get_weather"), "{\"ci")]}),
                        None,
                    )),
                    data(chunk(
                        json!({"tool_calls": [call(0, None, None, "ty\":")]}),
                        None,
                    )),
                    data(chunk(
                        json!({"tool_calls": [call(0, None, None, "\"Par")]}),
                        None,
                    )),
                    data(chunk(
                        json!({"tool_calls": [call(0, None, None, "is\"}")]}),
                        None,
                    )),
                    data(chunk(json!({}), Some("tool_calls"))),
                    done.to_string(),
                ]
                .concat(),
            ),
            (
                "http429",
                429,
                "application/json",
                r#"{"error":{"message":"slow down","type":"rate_limit_error"}}"#.to_string(),
            ),
            (
                "http400",
                400,
                "application/json",
                r#"{"error":{"message":"bad request","type":"invalid_request_error"}}"#.to_string(),
            ),
            (
                "error-first",
                200,
                event_stream,
                format!(
                    "{}{done}",
                    data(json!({"error": {"message": "upstream failed", "type": "server_error"}}))
                ),
            ),
        ]
    }

    /// What the original printed (`./x js lanes/t15/stream_probe2.ts`).
    const ORIGINAL_MORE_STREAM: &str = r#"CASE	sse-business-error
ERROR	{"code":"model_rate_limited","message":"Rate limit reached","reason":"rate_limited","retryable":true,"source":"provider","errorPhase":"stream","attempt":2,"maxAttempts":2}
HITS	2
CASE	tool-two
EVENT	{"type":"start"}
EVENT	{"type":"tool_input_start","id":"call_1","toolName":"get_weather"}
EVENT	{"type":"tool_input_delta","id":"call_1","delta":"{\"city\":\"Paris\"}"}
EVENT	{"type":"tool_input_start","id":"call_2","toolName":"get_weather"}
EVENT	{"type":"tool_input_delta","id":"call_2","delta":"{\"city\":\"Rome\"}"}
EVENT	{"type":"tool_input_end","id":"call_1"}
EVENT	{"type":"tool_call","toolCall":{"id":"call_1","name":"get_weather","input":{"city":"Paris"}}}
EVENT	{"type":"tool_input_end","id":"call_2"}
EVENT	{"type":"tool_call","toolCall":{"id":"call_2","name":"get_weather","input":{"city":"Rome"}}}
EVENT	{"type":"finish","finishReason":"tool-calls","providerMetadata":{"rawFinishReason":"tool_calls"},"usage":{}}
END
HITS	1
CASE	tool-pieces
EVENT	{"type":"start"}
EVENT	{"type":"tool_input_start","id":"call_1","toolName":"get_weather"}
EVENT	{"type":"tool_input_delta","id":"call_1","delta":"{\"ci"}
EVENT	{"type":"tool_input_delta","id":"call_1","delta":"ty\":"}
EVENT	{"type":"tool_input_delta","id":"call_1","delta":"\"Par"}
EVENT	{"type":"tool_input_delta","id":"call_1","delta":"is\"}"}
EVENT	{"type":"tool_input_end","id":"call_1"}
EVENT	{"type":"tool_call","toolCall":{"id":"call_1","name":"get_weather","input":{"city":"Paris"}}}
EVENT	{"type":"finish","finishReason":"tool-calls","providerMetadata":{"rawFinishReason":"tool_calls"},"usage":{}}
END
HITS	1
CASE	http429
ERROR	{"code":"model_rate_limited","message":"slow down","reason":"rate_limited","retryable":true,"statusCode":429,"source":"provider","errorPhase":"stream","attempt":2,"maxAttempts":2}
HITS	2
CASE	http400
ERROR	{"code":"invalid_model_request","message":"Provider rejected the model request.","reason":"invalid_request","retryable":false,"statusCode":400,"source":"provider","errorPhase":"stream","attempt":1,"maxAttempts":2}
HITS	1
CASE	error-first
ERROR	{"code":"model_request_failed","message":"Model request failed.","reason":"unknown","retryable":false,"source":"provider","errorPhase":"stream","attempt":1,"maxAttempts":2}
HITS	1"#;

    #[test]
    fn more_stream_cases_equal_the_original() {
        let table = more_stream_cases();
        let names: Vec<&'static str> = table.iter().map(|(name, ..)| *name).collect();
        let lines = with_scripted_server(table, move |base, hits| {
            run_stream_cases(base, &names, hits)
        });
        assert_lines(&lines, ORIGINAL_MORE_STREAM);
    }

    fn completion(message: Value, finish: &str, usage: Option<Value>) -> String {
        let mut body = json!({
            "id": "chatcmpl-probe", "object": "chat.completion", "created": 1,
            "model": "probe-model",
            "choices": [{ "index": 0, "message": message, "finish_reason": finish }],
        });
        if let (Some(usage), Some(map)) = (usage, body.as_object_mut()) {
            map.insert("usage".into(), usage);
        }
        zc_json::stringify::to_string(&body)
    }

    /// The bodies of `lanes/t15/generate_probe.ts`.
    fn generate_cases() -> Vec<Case> {
        let json_type = "application/json";
        vec![
            (
                "text",
                200,
                json_type,
                completion(
                    json!({"role": "assistant", "content": "Hello world"}),
                    "stop",
                    None,
                ),
            ),
            (
                "tool",
                200,
                json_type,
                completion(
                    json!({"role": "assistant", "content": null, "tool_calls": [{
                        "id": "call_1", "type": "function", "function": {
                        "name": "get_weather", "arguments": "{\"city\":\"Paris\"}"}}]}),
                    "tool_calls",
                    None,
                ),
            ),
            (
                "usage",
                200,
                json_type,
                completion(
                    json!({"role": "assistant", "content": "hi"}),
                    "stop",
                    Some(json!({"prompt_tokens": 3, "completion_tokens": 2, "total_tokens": 5})),
                ),
            ),
            (
                "http500",
                500,
                json_type,
                r#"{"error":{"message":"boom","type":"server_error"}}"#.to_string(),
            ),
            (
                "malformed",
                200,
                json_type,
                r#"{"id":"chatcmpl-probe","choices":["#.to_string(),
            ),
        ]
    }

    /// What the original printed (`./x js lanes/t15/generate_probe.ts`).
    const ORIGINAL_GENERATE: &str = r#"CASE	text
RESULT	{"text":"Hello world","finishReason":"stop","usage":{},"toolCalls":[],"providerMetadata":{"probe":{}}}
HITS	1
CASE	tool
RESULT	{"text":"","finishReason":"tool-calls","usage":{},"toolCalls":[{"id":"call_1","name":"get_weather","input":{"city":"Paris"}}],"providerMetadata":{"probe":{}}}
HITS	1
CASE	usage
RESULT	{"text":"hi","finishReason":"stop","usage":{"inputTokens":3,"outputTokens":2,"totalTokens":5,"cacheReadTokens":0,"reasoningTokens":0},"toolCalls":[],"providerMetadata":{"probe":{}}}
HITS	1
CASE	http500
ERROR	{"code":"model_request_failed","message":"Provider returned a server error.","reason":"server_error","retryable":true,"statusCode":500,"source":"provider","errorPhase":"response","attempt":2,"maxAttempts":2}
HITS	2
CASE	malformed
ERROR	{"code":"model_request_failed","message":"Model request failed.","reason":"unknown","retryable":false,"statusCode":200,"source":"provider","errorPhase":"response","attempt":1,"maxAttempts":2}
HITS	1"#;

    fn run_generate_cases(base: &str, hits: &Hits) -> Vec<String> {
        let adapter = adapter();
        let tools: Vec<zc_contracts::model::index::ModelToolContract> =
            serde_json::from_value(json!([{
                "name": "get_weather", "description": "Weather of a city.",
                "inputSchema": { "type": "object",
                    "properties": { "city": { "type": "string" } }, "required": ["city"] },
            }]))
            .expect("the probe tool parses");
        let mut lines = Vec::new();
        for (name, ..) in generate_cases() {
            let model = create(&adapter, &format!("{base}/{name}/v1"));
            lines.push(format!("CASE\t{name}"));
            let request = ModelRequest {
                messages: serde_json::from_value(json!([{ "role": "user", "content": "hi" }]))
                    .expect("the probe message parses"),
                tools: (name == "tool").then(|| tools.clone()),
                ..ModelRequest::default()
            };
            match model.generate_text(&request, &ModelInvocationContext::default()) {
                Ok(result) => lines.push(format!(
                    "RESULT\t{}",
                    serde_json::to_string(&result).expect("results serialize")
                )),
                Err(error) => lines.push(error_line(&error)),
            }
            let count = hits
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(name)
                .copied()
                .unwrap_or(0);
            lines.push(format!("HITS\t{count}"));
        }
        lines
    }

    /// What the original wrote (`./x js lanes/t15/model_io_probe.ts`; request id, times,
    /// response headers, generated header ids and the error stack fixed).
    const ORIGINAL_MODEL_IO: &str = r#"CASE	text
FILE	model-io-no-session.jsonl
RECORD	{"completedAt":"T","durationMs":0,"requestId":"R","attempt":1,"model":{"modelId":"probe-model","providerId":"probe"},"request":{"body":{"model":"probe-model","max_completion_tokens":1000},"headers":{"x-request-id":"I","x-zcode-session-type":"other","x-zcode-trace-id":"I"},"messages":[{"role":"user","content":"hi"}],"toolNames":[],"messageCount":1,"messagesKind":"full","messageOffset":0},"response":{"finishReason":"stop","modelId":"probe-model","providerMetadata":{"probe":{}},"responseId":"chatcmpl-probe","text":"Hello world","toolCalls":[],"usage":{"inputTokens":3,"outputTokens":2,"totalTokens":5,"cacheReadTokens":0,"reasoningTokens":0}},"startedAt":"T","type":"model_io"}
CASE	stream
FILE	model-io-no-session.jsonl
RECORD	{"completedAt":"T","durationMs":0,"requestId":"R","attempt":1,"model":{"modelId":"probe-model","providerId":"probe"},"request":{"body":{"model":"probe-model","messages":[{"role":"user","content":"hi"}],"stream":true,"stream_options":{"include_usage":true},"max_completion_tokens":1000},"headers":{"x-request-id":"I","x-zcode-session-type":"other","x-zcode-trace-id":"I"},"messages":[{"role":"user","content":"hi"}],"sdkMessages":[{"role":"user","content":"hi"}],"toolNames":[],"messageCount":1,"messagesKind":"full","messageOffset":0,"sdkMessageCount":1,"sdkMessagesKind":"full","sdkMessageOffset":0,"bodyMessageCount":1,"bodyMessagesKind":"full","bodyMessageOffset":0},"response":{"finishReason":"stop","modelId":"probe-model","providerMetadata":{"probe":{}},"responseId":"chatcmpl-probe","text":"Hello world","toolCalls":[],"usage":{}},"startedAt":"T","type":"model_io"}
CASE	http500
FILE	model-io-no-session.jsonl
RECORD	{"completedAt":"T","durationMs":0,"error":{"name":"AI_APICallError","message":"boom"},"requestId":"R","attempt":1,"model":{"modelId":"probe-model","providerId":"probe"},"request":{"body":{"model":"probe-model","messages":[{"role":"user","content":"hi"}],"max_completion_tokens":1000},"headers":{"x-request-id":"I","x-zcode-session-type":"other","x-zcode-trace-id":"I"},"messages":[{"role":"user","content":"hi"}],"toolNames":[],"messageCount":1,"messagesKind":"full","messageOffset":0,"bodyMessageCount":1,"bodyMessagesKind":"full","bodyMessageOffset":0},"startedAt":"T","type":"model_io"}
RECORD	{"completedAt":"T","durationMs":0,"error":{"name":"AI_APICallError","message":"boom"},"requestId":"R","attempt":2,"model":{"modelId":"probe-model","providerId":"probe"},"request":{"body":{"model":"probe-model","messages":[{"role":"user","content":"hi"}],"max_completion_tokens":1000},"headers":{"x-request-id":"I","x-zcode-session-type":"other","x-zcode-trace-id":"I"},"messages":[],"toolNames":[],"messageCount":1,"messagesKind":"delta","messageOffset":1,"bodyMessageCount":1,"bodyMessagesKind":"full","bodyMessageOffset":0},"startedAt":"T","type":"model_io"}"#;

    /// The probe's `fix`: the values that differ per run or per server.
    fn fix_record(line: &str) -> String {
        let mut record: Value = serde_json::from_str(line).expect("a record line is JSON");
        let map = record.as_object_mut().expect("a record is an object");
        map.insert("requestId".into(), json!("R"));
        map.insert("completedAt".into(), json!("T"));
        map.insert("startedAt".into(), json!("T"));
        map.insert("durationMs".into(), json!(0));
        if let Some(Value::Object(response)) = map.get_mut("response") {
            response.shift_remove("headers");
        }
        if let Some(Value::Object(error)) = map.get_mut("error") {
            error.shift_remove("stack");
        }
        zc_json::stringify::to_string(&record)
    }

    fn model_io_cases() -> Vec<Case> {
        let event_stream = "text/event-stream";
        vec![
            (
                "text",
                200,
                "application/json",
                completion(
                    json!({"role": "assistant", "content": "Hello world"}),
                    "stop",
                    Some(json!({"prompt_tokens": 3, "completion_tokens": 2, "total_tokens": 5})),
                ),
            ),
            (
                "stream",
                200,
                event_stream,
                sse(
                    &[
                        chunk(json!({"role": "assistant", "content": "Hello"}), None),
                        chunk(json!({"content": " world"}), None),
                        chunk(json!({}), Some("stop")),
                    ],
                    true,
                ),
            ),
            (
                "http500",
                500,
                "application/json",
                r#"{"error":{"message":"boom","type":"server_error"}}"#.to_string(),
            ),
        ]
    }

    fn run_model_io_cases(base: &str, root: &std::path::Path) -> Vec<String> {
        let mut lines = Vec::new();
        for (name, ..) in model_io_cases() {
            let dir = root.join(name);
            let dev = name == "stream";
            let mut env = BTreeMap::new();
            if dev {
                env.insert("ZCODE_RUNTIME_ENV".to_string(), "development".to_string());
            }
            let adapter = AiSdkModelAdapter::new(AiSdkModelAdapterOptions {
                env: Some(env),
                debug_dir: Some(dir.to_string_lossy().into_owned()),
                retry: Some(AiSdkModelRetryOptions {
                    max_attempts: Some(2.0),
                    base_delay_ms: Some(0.0),
                    backoff_factor: Some(1.0),
                    max_delay_ms: Some(0.0),
                    jitter: Some(false),
                }),
                stream_idle_timeout_ms: Some(10_000.0),
                ..AiSdkModelAdapterOptions::default()
            });
            let model = create(&adapter, &format!("{base}/{name}/v1"));
            let request = ModelRequest {
                messages: serde_json::from_value(json!([{ "role": "user", "content": "hi" }]))
                    .expect("the probe message parses"),
                ..ModelRequest::default()
            };
            let context = ModelInvocationContext::default();
            if dev {
                if let Ok(mut stream) = model.stream_text(&request, &context) {
                    let cancel = CancelToken::new();
                    while let Ok(Some(_)) = stream.next(&cancel) {}
                }
            } else {
                let _ = model.generate_text(&request, &context);
            }
            lines.push(format!("CASE\t{name}"));
            let mut files: Vec<String> = std::fs::read_dir(&dir)
                .map(|entries| {
                    entries
                        .filter_map(Result::ok)
                        .filter_map(|e| e.file_name().into_string().ok())
                        .collect()
                })
                .unwrap_or_default();
            files.sort();
            for file in files {
                lines.push(format!("FILE\t{file}"));
                let text = std::fs::read_to_string(dir.join(&file)).unwrap_or_default();
                for line in text.lines().filter(|l| !l.is_empty()) {
                    lines.push(format!("RECORD\t{}", fix_record(line)));
                }
            }
        }
        lines
    }

    #[test]
    fn model_io_records_equal_the_original() {
        // A fresh directory under the lane's scratch folder (never the home directory).
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../lanes/t15/scratch/model-io-rs")
            .join(format!(
                "{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos())
            ));
        let lines = with_scripted_server(model_io_cases(), move |base, _| {
            run_model_io_cases(base, &root)
        });
        assert!(
            !lines.iter().any(|l| l.contains("probe-dummy-key")),
            "the key never reaches the record"
        );
        assert!(
            !lines.iter().any(|l| l.contains("authorization")),
            "the authorization header never reaches the record"
        );
        // This program sends no attribution header (the deviation in runner_attribution.rs).
        let attribution =
            r#"{"x-request-id":"I","x-zcode-session-type":"other","x-zcode-trace-id":"I"}"#;
        assert_eq!(ORIGINAL_MODEL_IO.matches(attribution).count(), 4);
        assert_lines(&lines, &ORIGINAL_MODEL_IO.replace(attribution, "{}"));
    }

    #[test]
    fn generate_text_runs_against_a_scripted_server_like_the_original() {
        let lines = with_scripted_server(generate_cases(), |base, hits| {
            run_generate_cases(base, hits)
        });
        assert_lines(&lines, ORIGINAL_GENERATE);
    }
}
