//! `OpenAICompatibleChatLanguageModel` of `@ai-sdk/openai-compatible` 2.0.60
//! (`src/chat/openai-compatible-chat-language-model.ts` without its stream transform, which is in
//! `compat_stream.rs`): provider options, `prepareTools`, the request body (`getArgs`) in the
//! SDK's key order, `doGenerate` (JSON response) and `doStream` (server-sent events), usage and
//! finish reason mapping.

use serde_json::{Map, Value, json};
use zc_rt::CancelToken;
use zc_schema::schema::{Schema, array, boolean, literal, loose_object, number, object, string};

use crate::compat_prompt::{convert_to_openai_compatible_chat_messages, js_truthy};
use crate::compat_stream::{CompatChatStream, compat_chat_chunk_schema};
use crate::error::AiError;
use crate::fetch::SharedFetch;
use crate::http::{
    ErrorStructure, HandlerInput, JsonEventStream, PROVIDER_UTILS_VERSION, PostJson,
    combine_headers, json_error_response_handler, json_response_handler, post_json_to_api,
    validate_types,
};
use crate::types::{
    CallOptions, Content, FinishReason, GenerateResponseInfo, GenerateResult, HeaderList,
    InputTokens, LanguageModel, OutputTokens, ProviderMetadata, ProviderOptions, RequestInfo,
    ResponseFormat, ResponseMetadata, StreamResponseInfo, StreamResult, Tool, ToolCall, ToolChoice,
    UnifiedFinishReason, Usage, Warning,
};
use crate::util::{JsObject, generate_id, js_number, to_camel_case};

/// The configuration a chat model is created with (`OpenAICompatibleChatConfig`).
#[derive(Clone)]
pub struct CompatChatConfig {
    /// `<name>.chat`.
    pub provider: String,
    /// The base URL without trailing slash.
    pub base_url: String,
    /// The provider headers (`config.headers()`).
    pub headers: HeaderList,
    /// The `fetch`.
    pub fetch: SharedFetch,
    /// Send `stream_options.include_usage`.
    pub include_usage: bool,
    /// Send JSON schemas as `json_schema`.
    pub supports_structured_outputs: bool,
    /// The provider's error body structure.
    pub error_structure: ErrorStructure,
    /// The runtime part of the user agent.
    pub runtime_user_agent: String,
}

/// The chat model.
#[derive(Clone)]
pub struct OpenAICompatibleChatLanguageModel {
    model_id: String,
    config: CompatChatConfig,
}

/// `openaiCompatibleLanguageModelChatOptions`.
pub fn openai_compatible_chat_options_schema() -> Schema {
    object([
        ("user", string().optional()),
        ("reasoningEffort", string().optional()),
        ("textVerbosity", string().optional()),
        ("strictJsonSchema", boolean().optional()),
    ])
}

/// The keys of the chat options schema (`Object.keys(schema.shape)`).
const CHAT_OPTION_KEYS: [&str; 4] = [
    "user",
    "reasoningEffort",
    "textVerbosity",
    "strictJsonSchema",
];

fn token_usage_schema() -> Schema {
    loose_object([
        ("prompt_tokens", number().nullish()),
        ("completion_tokens", number().nullish()),
        ("total_tokens", number().nullish()),
        (
            "prompt_tokens_details",
            object([("cached_tokens", number().nullish())]).nullish(),
        ),
        (
            "completion_tokens_details",
            object([
                ("reasoning_tokens", number().nullish()),
                ("accepted_prediction_tokens", number().nullish()),
                ("rejected_prediction_tokens", number().nullish()),
            ])
            .nullish(),
        ),
    ])
    .nullish()
}

/// The token usage schema, shared with the chunk schema.
pub(crate) fn compat_token_usage_schema() -> Schema {
    token_usage_schema()
}

fn thought_signature_schema() -> Schema {
    object([(
        "google",
        object([("thought_signature", string().nullish())]).nullish(),
    )])
    .nullish()
}

/// The `extra_content` schema shared with the chunk schema.
pub(crate) fn compat_extra_content_schema() -> Schema {
    thought_signature_schema()
}

/// `OpenAICompatibleChatResponseSchema`.
pub fn openai_compatible_chat_response_schema() -> Schema {
    loose_object([
        ("id", string().nullish()),
        ("created", number().nullish()),
        ("model", string().nullish()),
        (
            "choices",
            array(object([
                (
                    "message",
                    object([
                        ("role", literal("assistant").nullish()),
                        ("content", string().nullish()),
                        ("reasoning_content", string().nullish()),
                        ("reasoning", string().nullish()),
                        (
                            "tool_calls",
                            array(object([
                                ("id", string().nullish()),
                                (
                                    "function",
                                    object([("name", string()), ("arguments", string())]),
                                ),
                                ("extra_content", thought_signature_schema()),
                            ]))
                            .nullish(),
                        ),
                    ]),
                ),
                ("finish_reason", string().nullish()),
            ])),
        ),
        ("usage", token_usage_schema()),
    ])
}

/// `mapOpenAICompatibleFinishReason`.
pub fn map_openai_compatible_finish_reason(reason: Option<&str>) -> UnifiedFinishReason {
    match reason {
        Some("stop") => UnifiedFinishReason::Stop,
        Some("length") => UnifiedFinishReason::Length,
        Some("content_filter") => UnifiedFinishReason::ContentFilter,
        Some("function_call") | Some("tool_calls") => UnifiedFinishReason::ToolCalls,
        _ => UnifiedFinishReason::Other,
    }
}

/// A JSON number as an integer token count (fractions truncated).
pub(crate) fn token_count(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| value.as_f64().map(|n| n as i64))
}

/// `convertOpenAICompatibleChatUsage`.
pub fn convert_openai_compatible_chat_usage(usage: Option<&Value>) -> Usage {
    let Some(usage) = usage.filter(|u| !u.is_null()) else {
        return Usage::default();
    };
    let prompt = token_count(usage.get("prompt_tokens")).unwrap_or(0);
    let completion = token_count(usage.get("completion_tokens")).unwrap_or(0);
    let cache_read = token_count(
        usage
            .get("prompt_tokens_details")
            .and_then(|d| d.get("cached_tokens")),
    )
    .unwrap_or(0);
    let reasoning = token_count(
        usage
            .get("completion_tokens_details")
            .and_then(|d| d.get("reasoning_tokens")),
    )
    .unwrap_or(0);
    Usage {
        input_tokens: InputTokens {
            total: Some(prompt),
            no_cache: Some(prompt - cache_read),
            cache_read: Some(cache_read),
            cache_write: None,
        },
        output_tokens: OutputTokens {
            total: Some(completion),
            text: Some(completion - reasoning),
            reasoning: Some(reasoning),
        },
        raw: Some(usage.clone()),
    }
}

/// `getResponseMetadata` of the chat model.
pub fn compat_response_metadata(value: &Value) -> ResponseMetadata {
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    ResponseMetadata {
        id: text("id"),
        model_id: text("model"),
        timestamp: value
            .get("created")
            .and_then(Value::as_f64)
            .map(|s| (s * 1000.0) as i64),
    }
}

/// The accepted and rejected prediction token counts of `usage` into the metadata of `key`.
pub(crate) fn prediction_metadata(key: &str, usage: Option<&Value>) -> ProviderMetadata {
    let mut inner = Map::new();
    let details = usage.and_then(|u| u.get("completion_tokens_details"));
    for (field, name) in [
        ("accepted_prediction_tokens", "acceptedPredictionTokens"),
        ("rejected_prediction_tokens", "rejectedPredictionTokens"),
    ] {
        if let Some(value) = details.and_then(|d| d.get(field)).filter(|v| !v.is_null()) {
            inner.insert(name.into(), value.clone());
        }
    }
    let mut metadata = Map::new();
    metadata.insert(key.to_string(), Value::Object(inner));
    metadata
}

/// `prepareTools` of the chat model: function tools in OpenAI format, provider tools dropped with
/// a warning, the tool choice mapped.
pub fn prepare_tools(
    tools: Option<&[Tool]>,
    tool_choice: Option<&ToolChoice>,
) -> (Option<Vec<Value>>, Option<Value>, Vec<Warning>) {
    let mut warnings = Vec::new();
    let Some(tools) = tools.filter(|t| !t.is_empty()) else {
        return (None, None, warnings);
    };
    let mut out = Vec::new();
    for tool in tools {
        match tool {
            Tool::Provider { id, .. } => warnings.push(Warning::Unsupported {
                feature: format!("provider-defined tool {id}"),
                details: None,
            }),
            Tool::Function {
                name,
                description,
                input_schema,
                strict,
                ..
            } => {
                let mut function = JsObject::new();
                function.set("name", Some(Value::String(name.clone())));
                function.set("description", description.clone().map(Value::String));
                function.set("parameters", Some(input_schema.clone()));
                if let Some(strict) = strict {
                    function.set("strict", Some(Value::Bool(*strict)));
                }
                out.push(json!({ "type": "function", "function": function.to_value() }));
            }
        }
    }
    let choice = tool_choice.map(|choice| match choice {
        ToolChoice::Auto => json!("auto"),
        ToolChoice::None => json!("none"),
        ToolChoice::Required => json!("required"),
        ToolChoice::Tool { tool_name } => {
            json!({ "type": "function", "function": { "name": tool_name } })
        }
    });
    (Some(out), choice, warnings)
}

/// The request body, its warnings and the provider metadata key (`getArgs`).
pub struct CompatArgs {
    /// The body (with `undefined` slots).
    pub args: JsObject,
    /// Warnings.
    pub warnings: Vec<Warning>,
    /// The key of the provider metadata (`metadataKey`).
    pub metadata_key: String,
}

impl OpenAICompatibleChatLanguageModel {
    /// A model with this configuration.
    pub fn new(model_id: &str, config: CompatChatConfig) -> Self {
        OpenAICompatibleChatLanguageModel {
            model_id: model_id.to_string(),
            config,
        }
    }

    /// `providerOptionsName`: the provider id before the first dot, trimmed.
    pub fn provider_options_name(&self) -> String {
        self.config
            .provider
            .split('.')
            .next()
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    fn url(&self, path: &str) -> Result<String, AiError> {
        zc_net::url::Url::parse(&format!("{}{path}", self.config.base_url))
            .map(|url| url.href().to_string())
            .map_err(|_| AiError::Message("Invalid URL".into()))
    }

    fn parse_options(
        &self,
        provider: &str,
        options: Option<&ProviderOptions>,
    ) -> Result<Option<Map<String, Value>>, AiError> {
        let Some(value) = options
            .and_then(|o| o.get(provider))
            .filter(|v| !v.is_null())
        else {
            return Ok(None);
        };
        match validate_types(value, &openai_compatible_chat_options_schema()) {
            Ok(Value::Object(map)) => Ok(Some(map)),
            Ok(_) => Ok(Some(Map::new())),
            Err(cause) => Err(AiError::InvalidArgument {
                argument: "providerOptions".into(),
                message: format!("invalid {provider} provider options"),
                value: None,
                cause: Some(Box::new(cause)),
            }),
        }
    }

    /// `getArgs`.
    pub fn get_args(&self, options: &CallOptions) -> Result<CompatArgs, AiError> {
        let mut warnings = Vec::new();
        let provider_options = options.provider_options.as_ref();
        let name = self.provider_options_name();
        let camel = to_camel_case(&name);
        let deprecated = self.parse_options("openai-compatible", provider_options)?;
        if deprecated.is_some() {
            warnings.push(Warning::Other {
                message: "The 'openai-compatible' key in providerOptions is deprecated. Use 'openaiCompatible' instead.".into(),
            });
        }
        let mut compatible = deprecated.unwrap_or_default();
        for key in ["openaiCompatible", name.as_str(), camel.as_str()] {
            if let Some(map) = self.parse_options(key, provider_options)? {
                for (k, v) in map {
                    compatible.insert(k, v);
                }
            }
        }
        let strict_json_schema = compatible
            .get("strictJsonSchema")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if options.top_k.is_some() {
            warnings.push(Warning::Unsupported {
                feature: "topK".into(),
                details: None,
            });
        }
        if let Some(ResponseFormat::Json {
            schema: Some(_), ..
        }) = &options.response_format
            && !self.config.supports_structured_outputs
        {
            warnings.push(Warning::Unsupported {
                feature: "responseFormat".into(),
                details: Some(
                    "JSON response format schema is only supported with structuredOutputs".into(),
                ),
            });
        }
        let (tools, tool_choice, tool_warnings) =
            prepare_tools(options.tools.as_deref(), options.tool_choice.as_ref());
        let metadata_key = if camel != name
            && provider_options
                .and_then(|o| o.get(&camel))
                .is_some_and(|v| !v.is_null())
        {
            camel.clone()
        } else {
            name.clone()
        };

        let mut args = JsObject::new();
        args.set("model", Some(Value::String(self.model_id.clone())));
        args.set("user", compatible.get("user").cloned());
        args.set("max_tokens", options.max_output_tokens.map(|n| json!(n)));
        args.set("temperature", options.temperature.map(js_number));
        args.set("top_p", options.top_p.map(js_number));
        args.set(
            "frequency_penalty",
            options.frequency_penalty.map(js_number),
        );
        args.set("presence_penalty", options.presence_penalty.map(js_number));
        let response_format = match &options.response_format {
            Some(ResponseFormat::Json {
                schema,
                name,
                description,
            }) => Some(match schema {
                Some(schema) if self.config.supports_structured_outputs => {
                    let mut json_schema = JsObject::new();
                    json_schema.set("schema", Some(schema.clone()));
                    json_schema.set("strict", Some(Value::Bool(strict_json_schema)));
                    json_schema.set(
                        "name",
                        Some(Value::String(
                            name.clone().unwrap_or_else(|| "response".into()),
                        )),
                    );
                    json_schema.set("description", description.clone().map(Value::String));
                    json!({ "type": "json_schema", "json_schema": json_schema.to_value() })
                }
                _ => json!({ "type": "json_object" }),
            }),
            _ => None,
        };
        args.set("response_format", response_format);
        args.set("stop", options.stop_sequences.as_ref().map(|s| json!(s)));
        args.set("seed", options.seed.map(|n| json!(n)));
        let mut extra = JsObject::new();
        for key in [name.as_str(), camel.as_str()] {
            if let Some(Value::Object(map)) = provider_options.and_then(|o| o.get(key)) {
                extra.spread(map);
            }
        }
        if let Value::Object(map) = extra.to_value() {
            for (key, value) in map {
                if !CHAT_OPTION_KEYS.contains(&key.as_str()) {
                    args.set(&key, Some(value));
                }
            }
        }
        args.set(
            "reasoning_effort",
            compatible.get("reasoningEffort").cloned(),
        );
        args.set("verbosity", compatible.get("textVerbosity").cloned());
        args.set(
            "messages",
            Some(Value::Array(convert_to_openai_compatible_chat_messages(
                &options.prompt,
            )?)),
        );
        args.set("tools", tools.map(Value::Array));
        args.set("tool_choice", tool_choice);
        warnings.extend(tool_warnings);
        Ok(CompatArgs {
            args,
            warnings,
            metadata_key,
        })
    }

    fn post<T>(
        &self,
        options: &CallOptions,
        body: &Value,
        success: impl FnOnce(HandlerInput, &CancelToken) -> Result<T, AiError>,
        cancel: &CancelToken,
    ) -> Result<T, AiError> {
        let url = self.url("/chat/completions")?;
        let headers = combine_headers(&[Some(&self.config.headers), options.headers.as_ref()]);
        let structure = self.config.error_structure.clone();
        post_json_to_api(
            PostJson {
                url,
                headers,
                body,
                fetch: &self.config.fetch,
                runtime_user_agent: &self.config.runtime_user_agent,
                provider_utils_version: PROVIDER_UTILS_VERSION,
            },
            |input, cancel| json_error_response_handler(&structure, input, cancel),
            success,
            cancel,
        )
    }
}

impl LanguageModel for OpenAICompatibleChatLanguageModel {
    fn provider(&self) -> &str {
        &self.config.provider
    }

    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn do_generate(
        &self,
        options: CallOptions,
        cancel: &CancelToken,
    ) -> Result<GenerateResult, AiError> {
        let CompatArgs {
            args,
            warnings,
            metadata_key,
        } = self.get_args(&options)?;
        let body = args.to_value();
        let body_text = zc_json::stringify::to_string(&body);
        let schema = openai_compatible_chat_response_schema();
        let response = self.post(
            &options,
            &body,
            |input, cancel| json_response_handler(&schema, input, cancel),
            cancel,
        )?;
        let value = &response.value;
        let Some(choice) = value.get("choices").and_then(|c| c.get(0)) else {
            return Err(AiError::Message(
                "Cannot read properties of undefined (reading 'message')".into(),
            ));
        };
        let message = choice.get("message").cloned().unwrap_or(Value::Null);
        let mut content = Vec::new();
        if let Some(text) = message
            .get("content")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
        {
            content.push(Content::Text {
                text: text.to_string(),
                provider_metadata: None,
            });
        }
        let reasoning = message
            .get("reasoning_content")
            .filter(|v| !v.is_null())
            .or_else(|| message.get("reasoning"))
            .and_then(Value::as_str);
        if let Some(reasoning) = reasoning.filter(|t| !t.is_empty()) {
            content.push(Content::Reasoning {
                text: reasoning.to_string(),
                provider_metadata: None,
            });
        }
        if let Some(Value::Array(calls)) = message.get("tool_calls") {
            for call in calls {
                let signature = call
                    .get("extra_content")
                    .and_then(|e| e.get("google"))
                    .and_then(|g| g.get("thought_signature"))
                    .filter(|s| js_truthy(s))
                    .cloned();
                let provider_metadata = signature.map(|s| {
                    let mut meta = Map::new();
                    meta.insert(metadata_key.clone(), json!({ "thoughtSignature": s }));
                    meta
                });
                let function = call.get("function").cloned().unwrap_or(Value::Null);
                content.push(Content::ToolCall(ToolCall {
                    tool_call_id: call
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(generate_id),
                    tool_name: function
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    input: function
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    provider_executed: None,
                    dynamic: None,
                    provider_metadata,
                }));
            }
        }
        let usage = value.get("usage").filter(|u| !u.is_null());
        let raw_finish = choice.get("finish_reason").and_then(Value::as_str);
        Ok(GenerateResult {
            content,
            finish_reason: FinishReason {
                unified: map_openai_compatible_finish_reason(raw_finish),
                raw: raw_finish.map(str::to_string),
            },
            usage: convert_openai_compatible_chat_usage(usage),
            provider_metadata: Some(prediction_metadata(&metadata_key, usage)),
            request: RequestInfo {
                body: Some(Value::String(body_text)),
            },
            response: GenerateResponseInfo {
                metadata: compat_response_metadata(value),
                headers: Some(response.headers),
                body: Some(response.raw_value),
            },
            warnings,
        })
    }

    fn do_stream(
        &self,
        options: CallOptions,
        cancel: &CancelToken,
    ) -> Result<StreamResult, AiError> {
        let CompatArgs {
            mut args,
            warnings,
            metadata_key,
        } = self.get_args(&options)?;
        args.set("stream", Some(Value::Bool(true)));
        args.set(
            "stream_options",
            self.config
                .include_usage
                .then(|| json!({ "include_usage": true })),
        );
        let body = args.to_value();
        let schema = compat_chat_chunk_schema(&self.config.error_structure);
        let (headers, events) = self.post(
            &options,
            &body,
            |input, _| {
                Ok((
                    input.response.header_record(),
                    JsonEventStream::new(input.response.body, schema),
                ))
            },
            cancel,
        )?;
        let include_raw = options.include_raw_chunks.unwrap_or(false);
        Ok(StreamResult {
            stream: Box::new(CompatChatStream::new(
                events,
                warnings,
                metadata_key,
                include_raw,
            )),
            request: RequestInfo { body: Some(body) },
            response: StreamResponseInfo {
                headers: Some(headers),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat_provider::{OpenAICompatibleProviderSettings, create_openai_compatible};
    use crate::types::{Message, TextPart, UserPart};

    fn model() -> OpenAICompatibleChatLanguageModel {
        create_openai_compatible(OpenAICompatibleProviderSettings {
            base_url: "http://h/v1".into(),
            name: "my-prov".into(),
            ..Default::default()
        })
        .chat_model("m")
    }

    fn hi() -> Vec<Message> {
        vec![Message::User {
            content: vec![UserPart::Text(TextPart {
                text: "Hi".into(),
                provider_options: None,
            })],
            provider_options: None,
        }]
    }

    #[test]
    fn provider_options_spread_into_the_body_at_their_first_position() {
        let mut provider_options = Map::new();
        provider_options.insert(
            "my-prov".into(),
            json!({"temperature": 0.3, "user": "kept-as-user", "extra": 1}),
        );
        provider_options.insert(
            "myProv".into(),
            json!({"reasoningEffort": "low", "extra": 2}),
        );
        let options = CallOptions {
            temperature: Some(0.7),
            prompt: hi(),
            provider_options: Some(provider_options),
            ..CallOptions::default()
        };
        let args = model().get_args(&options).expect("valid args");
        assert_eq!(args.metadata_key, "myProv");
        assert_eq!(
            zc_json::stringify::to_string(&args.args.to_value()),
            r#"{"model":"m","user":"kept-as-user","temperature":0.3,"extra":2,"reasoning_effort":"low","messages":[{"role":"user","content":"Hi"}]}"#
        );
    }

    #[test]
    fn invalid_provider_options_are_rejected() {
        let mut provider_options = Map::new();
        provider_options.insert("openaiCompatible".into(), json!({"user": 5}));
        let options = CallOptions {
            prompt: hi(),
            provider_options: Some(provider_options),
            ..CallOptions::default()
        };
        let error = model().get_args(&options).err().map(|e| e.message());
        assert_eq!(
            error.as_deref(),
            Some("invalid openaiCompatible provider options")
        );
    }

    #[test]
    fn finish_reasons_and_usage() {
        let cases = [
            (Some("stop"), "stop"),
            (Some("length"), "length"),
            (Some("content_filter"), "content-filter"),
            (Some("function_call"), "tool-calls"),
            (Some("tool_calls"), "tool-calls"),
            (Some("x"), "other"),
            (None, "other"),
        ];
        for (raw, unified) in cases {
            assert_eq!(map_openai_compatible_finish_reason(raw).as_str(), unified);
        }
        let usage = convert_openai_compatible_chat_usage(Some(
            &json!({"prompt_tokens": 5, "prompt_tokens_details": {"cached_tokens": 7}}),
        ));
        assert_eq!(usage.input_tokens.no_cache, Some(-2));
        assert_eq!(usage.output_tokens.total, Some(0));
        assert_eq!(convert_openai_compatible_chat_usage(None), Usage::default());
    }
}
