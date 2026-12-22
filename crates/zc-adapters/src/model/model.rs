//! Port of `apps/zcode-cli/packages/adapters/src/model/model.ts` (201 lines): the executable
//! model handle that validates options and request capabilities before handing the request to
//! an executor.
//!
//! Differences from the TypeScript:
//! - `ModelExecutor` is a trait; its two methods take the call-level
//!   [`ModelInvocationContext`] explicitly, as the contracts `Model` trait does (the TypeScript
//!   reads it from an `AsyncLocalStorage` inside the executor).
//! - `abortSignal` is the request's `cancel` token.
//! - `Object.freeze` is ownership: the handle owns copies of its properties and specs.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::model::index::{
    JsonSchema, ModelErrorCode, ModelFailureReason, ModelId, ModelInputMessage,
    ModelMessageContent, ModelMessageContentBlock, ModelProtocolError, ModelProviderId,
    ModelToolContract,
};
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::{
    Model, ModelEventStream, ModelOptionSpecs, ModelOptions, ModelProperties, ModelPropertiesInput,
    ModelRequest, ModelRequestCapabilities, ModelResult,
};
use zc_rt::CancelToken;

/// `Required<ModelOptions>`: both options resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredModelOptions {
    /// The output token limit.
    pub max_output_tokens: i64,
    /// The reasoning level.
    pub reasoning_level: String,
}

/// A request with every option resolved (`ModelExecutionRequest`).
#[derive(Debug, Clone)]
pub struct ModelExecutionRequest {
    /// Whether tool search is on.
    pub tool_search_enabled: Option<bool>,
    /// The messages.
    pub messages: Vec<ModelInputMessage>,
    /// The tools.
    pub tools: Option<Vec<ModelToolContract>>,
    /// The response JSON Schema.
    pub response_json_schema: Option<JsonSchema>,
    /// Stops the request (`abortSignal`).
    pub cancel: Option<CancelToken>,
    /// The resolved options.
    pub options: RequiredModelOptions,
}

/// The executor behind a model handle (`ModelExecutor`).
pub trait ModelExecutor: Send + Sync {
    /// Generates a whole response.
    fn generate_text(
        &self,
        request: ModelExecutionRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<ModelResult, ModelProtocolError>;
    /// Streams a response.
    fn stream_text(
        &self,
        request: ModelExecutionRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError>;
}

/// The input of [`create_model`] (`CreateModelOptions`).
pub struct CreateModelOptions {
    /// Per-request capabilities.
    pub request_capabilities: Option<ModelRequestCapabilities>,
    /// The provider.
    pub provider_id: ModelProviderId,
    /// The model.
    pub model_id: ModelId,
    /// The display name.
    pub display_name: Option<String>,
    /// The properties.
    pub properties: ModelPropertiesInput,
    /// The option specs.
    pub option_specs: ModelOptionSpecs,
    /// The bound options.
    pub options: Option<ModelOptions>,
    /// The executor.
    pub executor: Arc<dyn ModelExecutor>,
}

/// Creates an executable model handle (`createModel`).
pub fn create_model(input: CreateModelOptions) -> Result<Box<dyn Model>, ModelProtocolError> {
    Ok(Box::new(ExecutableModel::new(input)?))
}

#[derive(Clone)]
struct ExecutableModel {
    request_capabilities: Option<ModelRequestCapabilities>,
    provider_id: ModelProviderId,
    model_id: ModelId,
    display_name: Option<String>,
    properties: ModelProperties,
    option_specs: ModelOptionSpecs,
    options: ModelOptions,
    executor: Arc<dyn ModelExecutor>,
}

impl ExecutableModel {
    fn new(input: CreateModelOptions) -> Result<Self, ModelProtocolError> {
        let option_specs = freeze_option_specs(&input.option_specs);
        let options = validate_partial_options(&option_specs, &input.options.unwrap_or_default())?;
        Ok(ExecutableModel {
            request_capabilities: input.request_capabilities,
            provider_id: input.provider_id,
            model_id: input.model_id,
            display_name: input.display_name,
            properties: input.properties,
            option_specs,
            options,
            executor: input.executor,
        })
    }

    fn prepare_request(
        &self,
        request: &ModelRequest,
    ) -> Result<ModelExecutionRequest, ModelProtocolError> {
        validate_request_properties(&self.properties, request)?;
        let request_options = request.options.clone().unwrap_or_default();
        let merged = merge_options(&self.options, &request_options);
        Ok(ModelExecutionRequest {
            tool_search_enabled: request.tool_search_enabled,
            messages: request.messages.clone(),
            tools: request.tools.clone(),
            response_json_schema: request.response_json_schema.clone(),
            cancel: request.cancel.clone(),
            options: validate_options(&self.option_specs, &merged)?,
        })
    }
}

impl Model for ExecutableModel {
    fn request_capabilities(&self) -> Option<ModelRequestCapabilities> {
        self.request_capabilities
    }
    fn provider_id(&self) -> &ModelProviderId {
        &self.provider_id
    }
    fn model_id(&self) -> &ModelId {
        &self.model_id
    }
    fn display_name(&self) -> Option<&str> {
        self.display_name.as_deref()
    }
    fn properties(&self) -> &ModelProperties {
        &self.properties
    }
    fn option_specs(&self) -> &ModelOptionSpecs {
        &self.option_specs
    }
    fn options(&self) -> &ModelOptions {
        &self.options
    }

    fn bind(&self, options: Option<ModelOptions>) -> Box<dyn Model> {
        let Some(options) = options.filter(|o| *o != ModelOptions::default()) else {
            return Box::new(self.clone());
        };
        let input = CreateModelOptions {
            request_capabilities: self.request_capabilities,
            provider_id: self.provider_id.clone(),
            model_id: self.model_id.clone(),
            display_name: self.display_name.clone(),
            properties: self.properties,
            option_specs: self.option_specs.clone(),
            options: Some(merge_options(&self.options, &options)),
            executor: Arc::clone(&self.executor),
        };
        // The trait returns a handle, not a Result: the TypeScript constructor throws on invalid
        // options; here an invalid binding keeps the merged options unvalidated and the
        // request-time `validate_options` rejects them with the same error.
        match ExecutableModel::new(input) {
            Ok(model) => Box::new(model),
            Err(_) => Box::new(ExecutableModel {
                options: merge_options(&self.options, &options),
                ..self.clone()
            }),
        }
    }

    fn generate_text(
        &self,
        request: &ModelRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<ModelResult, ModelProtocolError> {
        self.executor
            .generate_text(self.prepare_request(request)?, invocation)
    }

    fn stream_text(
        &self,
        request: &ModelRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
        let prepared = self.prepare_request(request)?;
        self.executor.stream_text(prepared, invocation)
    }
}

/// `{ ...base, ...overlay }` over the two optional fields.
fn merge_options(base: &ModelOptions, overlay: &ModelOptions) -> ModelOptions {
    ModelOptions {
        reasoning_level: overlay
            .reasoning_level
            .clone()
            .or_else(|| base.reasoning_level.clone()),
        max_output_tokens: overlay.max_output_tokens.or(base.max_output_tokens),
    }
}

fn freeze_option_specs(specs: &ModelOptionSpecs) -> ModelOptionSpecs {
    specs.clone()
}

fn max_output_tokens_context(
    max_output_tokens: Option<i64>,
    specs: &ModelOptionSpecs,
) -> Map<String, Value> {
    let mut context = Map::new();
    if let Some(value) = max_output_tokens {
        context.insert("maxOutputTokens".into(), json!(value));
    }
    context.insert(
        "spec".into(),
        json!({ "max": specs.max_output_tokens.max, "map": specs.max_output_tokens.map }),
    );
    context
}

fn reasoning_level_context(
    reasoning_level: Option<&str>,
    specs: &ModelOptionSpecs,
) -> Map<String, Value> {
    let mut context = Map::new();
    if let Some(value) = reasoning_level {
        context.insert("reasoningLevel".into(), json!(value));
    }
    context.insert("values".into(), json!(specs.reasoning_level.values));
    context
}

fn max_output_tokens_in_range(value: i64, specs: &ModelOptionSpecs) -> bool {
    value > 0 && u64::try_from(value).is_ok_and(|v| v <= specs.max_output_tokens.max)
}

fn validate_options(
    specs: &ModelOptionSpecs,
    options: &ModelOptions,
) -> Result<RequiredModelOptions, ModelProtocolError> {
    let max_output_tokens = match options.max_output_tokens {
        Some(value) if max_output_tokens_in_range(value, specs) => value,
        other => {
            return Err(invalid_request(
                "maxOutputTokens is outside the model option range",
                Some(max_output_tokens_context(other, specs)),
            ));
        }
    };
    let reasoning_level = match &options.reasoning_level {
        Some(value) if specs.reasoning_level.values.contains(value) => value.clone(),
        other => {
            return Err(invalid_request(
                "reasoningLevel is not supported by the model",
                Some(reasoning_level_context(other.as_deref(), specs)),
            ));
        }
    };
    Ok(RequiredModelOptions {
        max_output_tokens,
        reasoning_level,
    })
}

fn validate_partial_options(
    specs: &ModelOptionSpecs,
    options: &ModelOptions,
) -> Result<ModelOptions, ModelProtocolError> {
    if let Some(value) = options.max_output_tokens
        && !max_output_tokens_in_range(value, specs)
    {
        return Err(invalid_request(
            "maxOutputTokens is outside the model option range",
            Some(max_output_tokens_context(Some(value), specs)),
        ));
    }
    if let Some(value) = &options.reasoning_level
        && !specs.reasoning_level.values.contains(value)
    {
        return Err(invalid_request(
            "reasoningLevel is not supported by the model",
            Some(reasoning_level_context(Some(value), specs)),
        ));
    }
    Ok(options.clone())
}

fn validate_request_properties(
    properties: &ModelProperties,
    request: &ModelRequest,
) -> Result<(), ModelProtocolError> {
    if request.tools.as_ref().is_some_and(|t| !t.is_empty()) && !properties.supports_tool_call {
        return Err(invalid_request("Model does not support tool calls", None));
    }
    if request.response_json_schema.is_some() && !properties.supports_json_schema_output {
        return Err(invalid_request(
            "Model does not support structured output",
            None,
        ));
    }

    for message in &request.messages {
        let ModelMessageContent::Blocks(blocks) = &message.content else {
            continue;
        };
        for block in blocks {
            match block {
                ModelMessageContentBlock::Image(_) if !properties.input_format.supports_image => {
                    return Err(invalid_request("Model does not support image input", None));
                }
                ModelMessageContentBlock::File(file) => {
                    let media_type = file.media_type.to_lowercase();
                    if media_type == "application/pdf" && !properties.input_format.supports_pdf {
                        return Err(invalid_request("Model does not support PDF input", None));
                    }
                    if media_type.starts_with("video/") && !properties.input_format.supports_video {
                        return Err(invalid_request("Model does not support video input", None));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn invalid_request(message: &str, context: Option<Map<String, Value>>) -> ModelProtocolError {
    // Capability and option checks run before the executor and never pass through the runner's
    // failure normalization; with only code and message, TurnError and cold recovery could not
    // tell that this was a local validation failure before the request was sent.
    let mut merged = context.unwrap_or_default();
    merged.insert(
        "reason".into(),
        json!(ModelFailureReason::InvalidRequest.as_str()),
    );
    merged.insert("retryable".into(), json!(false));
    merged.insert("source".into(), json!("runtime"));
    ModelProtocolError::new(ModelErrorCode::InvalidModelRequest, message, Some(merged))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use zc_contracts::model::index::ModelStreamEvent;
    use zc_shared::model_config::{
        EnumOptionSpecData, LimitOptionSpecData, ModelInputFormatData, ModelOutputFormatData,
    };

    use super::*;

    struct Recorder {
        seen: Mutex<Vec<RequiredModelOptions>>,
    }

    struct Empty;
    impl ModelEventStream for Empty {
        fn next(
            &mut self,
            _cancel: &CancelToken,
        ) -> Result<Option<ModelStreamEvent>, ModelProtocolError> {
            Ok(None)
        }
    }

    impl ModelExecutor for Recorder {
        fn generate_text(
            &self,
            request: ModelExecutionRequest,
            _invocation: &ModelInvocationContext,
        ) -> Result<ModelResult, ModelProtocolError> {
            self.seen
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(request.options);
            Err(ModelProtocolError::new(
                ModelErrorCode::InvalidModelRequest,
                "recorded",
                None,
            ))
        }
        fn stream_text(
            &self,
            request: ModelExecutionRequest,
            _invocation: &ModelInvocationContext,
        ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
            self.seen
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(request.options);
            Ok(Box::new(Empty))
        }
    }

    fn properties(tools: bool) -> ModelProperties {
        ModelProperties {
            requires_mfjs_tool_schema: false,
            context_window: 1000,
            input_format: ModelInputFormatData {
                supports_text: true,
                supports_image: false,
                supports_video: false,
                supports_audio: false,
                supports_pdf: false,
            },
            output_format: ModelOutputFormatData {
                supports_text: true,
            },
            supports_tool_call: tools,
            supports_json_schema_output: false,
            supports_native_web_search: false,
            supports_mid_conversation_system: false,
        }
    }

    fn specs() -> ModelOptionSpecs {
        ModelOptionSpecs {
            reasoning_level: EnumOptionSpecData {
                values: vec!["off".into(), "high".into()],
                map: "none".into(),
            },
            max_output_tokens: LimitOptionSpecData {
                max: 100,
                map: "max_tokens".into(),
            },
        }
    }

    fn model(
        recorder: Arc<Recorder>,
        options: Option<ModelOptions>,
    ) -> Result<Box<dyn Model>, ModelProtocolError> {
        create_model(CreateModelOptions {
            request_capabilities: None,
            provider_id: "p".into(),
            model_id: "m".into(),
            display_name: None,
            properties: properties(false),
            option_specs: specs(),
            options,
            executor: recorder,
        })
    }

    #[test]
    fn merges_bound_and_request_options_and_rejects_out_of_range() {
        let recorder = Arc::new(Recorder {
            seen: Mutex::new(Vec::new()),
        });
        let bound = ModelOptions {
            reasoning_level: Some("high".into()),
            max_output_tokens: Some(50),
        };
        let m = model(Arc::clone(&recorder), Some(bound)).unwrap_or_else(|e| panic!("{e}"));
        let request = ModelRequest {
            options: Some(ModelOptions {
                reasoning_level: None,
                max_output_tokens: Some(70),
            }),
            ..ModelRequest::default()
        };
        assert!(
            m.stream_text(&request, &ModelInvocationContext::default())
                .is_ok()
        );
        let seen = recorder
            .seen
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        assert_eq!(
            seen,
            vec![RequiredModelOptions {
                max_output_tokens: 70,
                reasoning_level: "high".into()
            }]
        );

        let bad = ModelRequest {
            options: Some(ModelOptions {
                reasoning_level: None,
                max_output_tokens: Some(101),
            }),
            ..ModelRequest::default()
        };
        let err = m
            .stream_text(&bad, &ModelInvocationContext::default())
            .err();
        let err = err.unwrap_or_else(|| panic!("101 must be rejected"));
        assert_eq!(
            err.message,
            "maxOutputTokens is outside the model option range"
        );
        assert_eq!(
            serde_json::to_string(&err.context).unwrap_or_default(),
            r#"{"maxOutputTokens":101,"spec":{"max":100,"map":"max_tokens"},"reason":"invalid_request","retryable":false,"source":"runtime"}"#
        );
    }

    #[test]
    fn rejects_invalid_constructor_options_and_tools_on_a_toolless_model() {
        let recorder = Arc::new(Recorder {
            seen: Mutex::new(Vec::new()),
        });
        let err = model(
            Arc::clone(&recorder),
            Some(ModelOptions {
                reasoning_level: Some("max".into()),
                max_output_tokens: None,
            }),
        )
        .err();
        assert_eq!(
            err.map(|e| e.message),
            Some("reasoningLevel is not supported by the model".to_string())
        );
        let m = model(recorder, None).unwrap_or_else(|e| panic!("{e}"));
        let request = ModelRequest {
            tools: Some(vec![
                serde_json::from_value(json!({"name": "t", "description": "d", "inputSchema": {}}))
                    .unwrap_or_else(|e| panic!("tool fixture: {e}")),
            ]),
            ..ModelRequest::default()
        };
        let err = m
            .generate_text(&request, &ModelInvocationContext::default())
            .err();
        assert_eq!(
            err.map(|e| e.message),
            Some("Model does not support tool calls".to_string())
        );
    }
}
