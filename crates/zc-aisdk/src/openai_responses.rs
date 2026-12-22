//! `OpenAIResponsesLanguageModel` of `@ai-sdk/openai` 3.0.65
//! (`src/responses/openai-responses-language-model.ts` without its stream transform, which is in
//! `openai_responses_stream.rs`), with the error schema (`src/openai-error.ts`), the response and
//! chunk schemas (`src/responses/openai-responses-api.ts`), the call options
//! (`src/responses/openai-responses-options.ts`), `prepareResponsesTools`,
//! `getOpenAILanguageModelCapabilities`, `mapOpenAIResponseFinishReason` and
//! `convertOpenAIResponsesUsage`.
//!
//! Not ported (no ZCodium caller passes an OpenAI provider tool; lanes/m1/API.md section 4): the
//! provider tools of `prepareResponsesTools` (`openai.web_search`, `file_search`,
//! `code_interpreter`, `image_generation`, `mcp`, shell, apply-patch, custom and tool-search
//! tools; a provider tool is skipped, as the SDK skips an id it does not know) and the output
//! items they produce. The response schema lists the message, reasoning and function-call items
//! (another item fails validation); the chunk schema lists the events of those items and keeps
//! the SDK's fallback, so an event of another item is an ignored `unknown_chunk`.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_rt::CancelToken;
use zc_schema::schema::{
    Schema, any, array, boolean, discriminated_union, enum_, literal, loose_object, number, object,
    string, union,
};

use crate::anthropic_prompt::parse_anthropic_options;
use crate::error::{AiError, ApiCallError};
use crate::fetch::SharedFetch;
use crate::http::{
    ErrorStructure, HandlerInput, JsonEventStream, PROVIDER_UTILS_VERSION_TOP_LEVEL, PostJson,
    combine_headers, json_error_response_handler, json_response_handler, post_json_to_api,
};
use crate::openai_responses_prompt::{
    ResponsesInputOptions, SystemMessageMode, convert_to_openai_responses_input,
};
use crate::openai_responses_stream::{OpenAIResponsesStream, ResponsesStreamConfig};
use crate::types::{
    CallOptions, Content, FinishReason, GenerateResponseInfo, GenerateResult, HeaderList,
    InputTokens, LanguageModel, OutputTokens, ProviderMetadata, RequestInfo, ResponseFormat,
    ResponseMetadata, Source, StreamResponseInfo, StreamResult, SupportedUrls, Tool, ToolCall,
    ToolChoice, UnifiedFinishReason, Usage, Warning,
};
use crate::util::{JsObject, generate_id, js_number};

/// The provider headers, built per call (`config.headers()`).
pub type HeadersFn = Arc<dyn Fn() -> Result<HeaderList, AiError> + Send + Sync>;

/// `TOP_LOGPROBS_MAX`.
pub const TOP_LOGPROBS_MAX: i64 = 20;

/// The configuration a responses model is created with.
#[derive(Clone)]
pub struct OpenAIResponsesConfig {
    /// `<name>.responses`.
    pub provider: String,
    /// The base URL without trailing slash.
    pub base_url: String,
    /// The provider headers.
    pub headers: HeadersFn,
    /// The `fetch`.
    pub fetch: SharedFetch,
    /// Prefixes that mark a string file part as a file id.
    pub file_id_prefixes: Option<Vec<String>>,
    /// The runtime part of the user agent.
    pub runtime_user_agent: String,
}

/// The responses model.
#[derive(Clone)]
pub struct OpenAIResponsesLanguageModel {
    model_id: String,
    config: OpenAIResponsesConfig,
}

// ---------------------------------------------------------------------------------------------
// Schemas
// ---------------------------------------------------------------------------------------------

/// `openaiErrorDataSchema`.
pub fn openai_error_data_schema() -> Schema {
    object([(
        "error",
        object([
            ("message", string()),
            ("type", string().nullish()),
            ("param", any().nullish()),
            ("code", union(vec![string(), number()]).nullish()),
        ]),
    )])
}

fn error_message(data: &Value) -> String {
    data.get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `openaiFailedResponseHandler`'s error structure.
pub fn openai_error_structure() -> ErrorStructure {
    ErrorStructure {
        error_schema: openai_error_data_schema(),
        error_to_message: error_message,
    }
}

/// `openaiLanguageModelResponsesOptionsSchema`.
pub fn openai_responses_options_schema() -> Schema {
    object([
        ("conversation", string().nullish()),
        (
            "include",
            array(enum_(&[
                "reasoning.encrypted_content",
                "file_search_call.results",
                "message.output_text.logprobs",
            ]))
            .nullish(),
        ),
        ("instructions", string().nullish()),
        (
            "logprobs",
            union(vec![
                boolean(),
                number().gte(1).lte(TOP_LOGPROBS_MAX as f64),
            ])
            .optional(),
        ),
        ("maxToolCalls", number().nullish()),
        ("metadata", any().nullish()),
        ("parallelToolCalls", boolean().nullish()),
        ("previousResponseId", string().nullish()),
        ("promptCacheKey", string().nullish()),
        (
            "promptCacheRetention",
            enum_(&["in_memory", "24h"]).nullish(),
        ),
        ("reasoningEffort", string().nullish()),
        ("reasoningSummary", string().nullish()),
        ("safetyIdentifier", string().nullish()),
        (
            "serviceTier",
            enum_(&["auto", "flex", "priority", "default"]).nullish(),
        ),
        ("store", boolean().nullish()),
        ("passThroughUnsupportedFiles", boolean().optional()),
        ("strictJsonSchema", boolean().nullish()),
        ("textVerbosity", enum_(&["low", "medium", "high"]).nullish()),
        ("truncation", enum_(&["auto", "disabled"]).nullish()),
        ("user", string().nullish()),
        (
            "systemMessageMode",
            enum_(&["system", "developer", "remove"]).optional(),
        ),
        ("forceReasoning", boolean().optional()),
        (
            "allowedTools",
            object([
                ("toolNames", array(string()).min(1)),
                ("mode", enum_(&["auto", "required"]).optional()),
            ])
            .optional(),
        ),
    ])
}

fn logprobs_schema() -> Schema {
    array(object([
        ("token", string()),
        ("logprob", number()),
        (
            "top_logprobs",
            array(object([("token", string()), ("logprob", number())])),
        ),
    ]))
    .nullish()
}

fn usage_schema() -> Schema {
    object([
        ("input_tokens", number()),
        (
            "input_tokens_details",
            object([("cached_tokens", number().nullish())]).nullish(),
        ),
        ("output_tokens", number()),
        (
            "output_tokens_details",
            object([("reasoning_tokens", number().nullish())]).nullish(),
        ),
    ])
}

fn annotation_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            object([
                ("type", literal("url_citation")),
                ("start_index", number()),
                ("end_index", number()),
                ("url", string()),
                ("title", string()),
            ]),
            object([
                ("type", literal("file_citation")),
                ("file_id", string()),
                ("filename", string()),
                ("index", number()),
            ]),
            object([
                ("type", literal("container_file_citation")),
                ("container_id", string()),
                ("file_id", string()),
                ("filename", string()),
                ("start_index", number()),
                ("end_index", number()),
            ]),
            object([
                ("type", literal("file_path")),
                ("file_id", string()),
                ("index", number()),
            ]),
        ],
    )
}

fn phase_schema() -> Schema {
    enum_(&["commentary", "final_answer"]).nullish()
}

/// `openaiResponsesResponseSchema` (the output items ZCodium can receive).
pub fn openai_responses_response_schema() -> Schema {
    object([
        ("id", string().optional()),
        ("created_at", number().optional()),
        (
            "error",
            object([
                ("message", string()),
                ("type", string()),
                ("param", string().nullish()),
                ("code", string()),
            ])
            .nullish(),
        ),
        ("model", string().optional()),
        (
            "output",
            array(discriminated_union(
                "type",
                vec![
                    object([
                        ("type", literal("message")),
                        ("role", literal("assistant")),
                        ("id", string()),
                        ("phase", phase_schema()),
                        (
                            "content",
                            array(object([
                                ("type", literal("output_text")),
                                ("text", string()),
                                ("logprobs", logprobs_schema()),
                                ("annotations", array(annotation_schema())),
                            ])),
                        ),
                    ]),
                    object([
                        ("type", literal("function_call")),
                        ("call_id", string()),
                        ("name", string()),
                        ("arguments", string()),
                        ("id", string()),
                        ("namespace", string().nullish()),
                    ]),
                    object([
                        ("type", literal("reasoning")),
                        ("id", string()),
                        ("encrypted_content", string().nullish()),
                        (
                            "summary",
                            array(object([
                                ("type", literal("summary_text")),
                                ("text", string()),
                            ])),
                        ),
                    ]),
                ],
            ))
            .optional(),
        ),
        ("service_tier", string().nullish()),
        (
            "incomplete_details",
            object([("reason", string())]).nullish(),
        ),
        ("usage", usage_schema().optional()),
    ])
}

/// `openaiResponsesChunkSchema` (the events of the items ZCodium can receive, and the SDK's
/// fallback for every other event).
pub fn openai_responses_chunk_schema() -> Schema {
    let item_added = discriminated_union(
        "type",
        vec![
            object([
                ("type", literal("message")),
                ("id", string()),
                ("phase", phase_schema()),
            ]),
            object([
                ("type", literal("reasoning")),
                ("id", string()),
                ("encrypted_content", string().nullish()),
            ]),
            object([
                ("type", literal("function_call")),
                ("id", string()),
                ("call_id", string()),
                ("name", string()),
                ("arguments", string()),
                ("namespace", string().nullish()),
            ]),
        ],
    );
    let item_done = discriminated_union(
        "type",
        vec![
            object([
                ("type", literal("message")),
                ("id", string()),
                ("phase", phase_schema()),
            ]),
            object([
                ("type", literal("reasoning")),
                ("id", string()),
                ("encrypted_content", string().nullish()),
            ]),
            object([
                ("type", literal("function_call")),
                ("id", string()),
                ("call_id", string()),
                ("name", string()),
                ("arguments", string()),
                ("status", literal("completed")),
                ("namespace", string().nullish()),
            ]),
        ],
    );
    union(vec![
        object([
            ("type", literal("response.output_text.delta")),
            ("item_id", string()),
            ("delta", string()),
            ("logprobs", logprobs_schema()),
        ]),
        object([
            (
                "type",
                enum_(&["response.completed", "response.incomplete"]),
            ),
            (
                "response",
                object([
                    (
                        "incomplete_details",
                        object([("reason", string())]).nullish(),
                    ),
                    ("usage", usage_schema()),
                    ("service_tier", string().nullish()),
                ]),
            ),
        ]),
        object([
            ("type", literal("response.failed")),
            (
                "response",
                object([
                    (
                        "error",
                        object([("code", string().nullish()), ("message", string())]).nullish(),
                    ),
                    (
                        "incomplete_details",
                        object([("reason", string())]).nullish(),
                    ),
                    ("usage", usage_schema().nullish()),
                    ("service_tier", string().nullish()),
                ]),
            ),
        ]),
        object([
            ("type", literal("response.created")),
            (
                "response",
                object([
                    ("id", string()),
                    ("created_at", number()),
                    ("model", string()),
                    ("service_tier", string().nullish()),
                ]),
            ),
        ]),
        object([
            ("type", literal("response.output_item.added")),
            ("output_index", number()),
            ("item", item_added),
        ]),
        object([
            ("type", literal("response.output_item.done")),
            ("output_index", number()),
            ("item", item_done),
        ]),
        object([
            ("type", literal("response.function_call_arguments.delta")),
            ("item_id", string()),
            ("output_index", number()),
            ("delta", string()),
        ]),
        object([
            ("type", literal("response.output_text.annotation.added")),
            ("annotation", annotation_schema()),
        ]),
        object([
            ("type", literal("response.reasoning_summary_part.added")),
            ("item_id", string()),
            ("summary_index", number()),
        ]),
        object([
            ("type", literal("response.reasoning_summary_text.delta")),
            ("item_id", string()),
            ("summary_index", number()),
            ("delta", string()),
        ]),
        object([
            ("type", literal("response.reasoning_summary_part.done")),
            ("item_id", string()),
            ("summary_index", number()),
        ]),
        object([
            ("type", literal("error")),
            ("sequence_number", number()),
            (
                "error",
                object([
                    ("type", string()),
                    ("code", string()),
                    ("message", string()),
                    ("param", string().nullish()),
                ]),
            ),
        ]),
        loose_object([("type", string())]).transform(|value| {
            json!({ "type": "unknown_chunk", "message": value.get("type").cloned().unwrap_or(Value::Null) })
        }),
    ])
}

// ---------------------------------------------------------------------------------------------
// Mappings shared with the stream
// ---------------------------------------------------------------------------------------------

/// `getOpenAILanguageModelCapabilities`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenAIModelCapabilities {
    /// Flex processing is available.
    pub supports_flex_processing: bool,
    /// Priority processing is available.
    pub supports_priority_processing: bool,
    /// A reasoning model.
    pub is_reasoning_model: bool,
    /// Sends system messages as `developer`.
    pub developer_system_messages: bool,
    /// Accepts temperature / topP with `reasoningEffort: "none"`.
    pub supports_non_reasoning_parameters: bool,
}

/// `getOpenAILanguageModelCapabilities(modelId)`.
pub fn get_openai_model_capabilities(model_id: &str) -> OpenAIModelCapabilities {
    let starts = |p: &str| model_id.starts_with(p);
    let flex = starts("o3") || starts("o4-mini") || (starts("gpt-5") && !starts("gpt-5-chat"));
    let priority = starts("gpt-4")
        || (starts("gpt-5")
            && !starts("gpt-5-nano")
            && !starts("gpt-5-chat")
            && !starts("gpt-5.4-nano"))
        || starts("o3")
        || starts("o4-mini");
    let reasoning = starts("o1")
        || starts("o3")
        || starts("o4-mini")
        || (starts("gpt-5") && !starts("gpt-5-chat"));
    let non_reasoning = ["gpt-5.1", "gpt-5.2", "gpt-5.3", "gpt-5.4", "gpt-5.5"]
        .iter()
        .any(|p| starts(p));
    OpenAIModelCapabilities {
        supports_flex_processing: flex,
        supports_priority_processing: priority,
        is_reasoning_model: reasoning,
        developer_system_messages: reasoning,
        supports_non_reasoning_parameters: non_reasoning,
    }
}

/// `mapOpenAIResponseFinishReason`.
pub fn map_openai_response_finish_reason(
    reason: Option<&str>,
    has_function_call: bool,
) -> UnifiedFinishReason {
    match reason {
        None => {
            if has_function_call {
                UnifiedFinishReason::ToolCalls
            } else {
                UnifiedFinishReason::Stop
            }
        }
        Some("max_output_tokens") => UnifiedFinishReason::Length,
        Some("content_filter") => UnifiedFinishReason::ContentFilter,
        Some(_) if has_function_call => UnifiedFinishReason::ToolCalls,
        Some(_) => UnifiedFinishReason::Other,
    }
}

fn count(value: Option<&Value>) -> Option<i64> {
    value
        .filter(|v| !v.is_null())
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|n| n as i64)))
}

/// `convertOpenAIResponsesUsage(usage)`.
pub fn convert_openai_responses_usage(usage: Option<&Value>) -> Usage {
    let Some(usage) = usage.filter(|u| !u.is_null()) else {
        return Usage::default();
    };
    let input = count(usage.get("input_tokens")).unwrap_or(0);
    let output = count(usage.get("output_tokens")).unwrap_or(0);
    let cached = count(
        usage
            .get("input_tokens_details")
            .and_then(|d| d.get("cached_tokens")),
    )
    .unwrap_or(0);
    let reasoning = count(
        usage
            .get("output_tokens_details")
            .and_then(|d| d.get("reasoning_tokens")),
    )
    .unwrap_or(0);
    Usage {
        input_tokens: InputTokens {
            total: Some(input),
            no_cache: Some(input - cached),
            cache_read: Some(cached),
            cache_write: None,
        },
        output_tokens: OutputTokens {
            total: Some(output),
            text: Some(output - reasoning),
            reasoning: Some(reasoning),
        },
        raw: Some(usage.clone()),
    }
}

/// The source of an output text annotation (`url_citation`, `file_citation`,
/// `container_file_citation`, `file_path`).
pub(crate) fn annotation_source(annotation: &Value, name: &str) -> Option<Source> {
    let text = |key: &str| {
        annotation
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let field = |key: &str| annotation.get(key).cloned().unwrap_or(Value::Null);
    let meta = |inner: Value| {
        let mut map = Map::new();
        map.insert(name.to_string(), inner);
        Some(map)
    };
    match annotation.get("type").and_then(Value::as_str)? {
        "url_citation" => Some(Source::Url {
            id: generate_id(),
            url: text("url").unwrap_or_default(),
            title: text("title"),
            provider_metadata: None,
        }),
        kind @ "file_citation" => Some(Source::Document {
            id: generate_id(),
            media_type: "text/plain".into(),
            title: text("filename").unwrap_or_default(),
            filename: text("filename"),
            provider_metadata: meta(
                json!({ "type": kind, "fileId": field("file_id"), "index": field("index") }),
            ),
        }),
        kind @ "container_file_citation" => Some(Source::Document {
            id: generate_id(),
            media_type: "text/plain".into(),
            title: text("filename").unwrap_or_default(),
            filename: text("filename"),
            provider_metadata: meta(json!({
                "type": kind, "fileId": field("file_id"), "containerId": field("container_id"),
            })),
        }),
        kind @ "file_path" => Some(Source::Document {
            id: generate_id(),
            media_type: "application/octet-stream".into(),
            title: text("file_id").unwrap_or_default(),
            filename: text("file_id"),
            provider_metadata: meta(
                json!({ "type": kind, "fileId": field("file_id"), "index": field("index") }),
            ),
        }),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------------------------

/// The request body and what `doGenerate` / `doStream` need besides it (`getArgs`).
pub struct ResponsesArgs {
    /// The body (with `undefined` slots).
    pub args: JsObject,
    /// Warnings.
    pub warnings: Vec<Warning>,
    /// `store` as given (`None` = undefined).
    pub store: Option<bool>,
    /// `openai` (or `azure`).
    pub provider_options_name: String,
    /// Whether `logprobs` was requested in the provider options.
    pub logprobs_requested: bool,
}

/// `prepareResponsesTools` for function tools (provider tools are skipped, see the module
/// comment).
pub fn prepare_responses_tools(
    tools: Option<&[Tool]>,
    tool_choice: Option<&ToolChoice>,
    allowed_tools: Option<&Value>,
) -> (Option<Vec<Value>>, Option<Value>, Vec<Warning>) {
    let warnings = Vec::new();
    let Some(tools) = tools.filter(|t| !t.is_empty()) else {
        return (None, None, warnings);
    };
    let mut out = Vec::new();
    for tool in tools {
        if let Tool::Function {
            name,
            description,
            input_schema,
            provider_options,
            strict,
            ..
        } = tool
        {
            let defer = provider_options
                .as_ref()
                .and_then(|o| o.get("openai"))
                .and_then(|o| o.get("deferLoading"))
                .filter(|v| !v.is_null())
                .cloned();
            let mut object = JsObject::new();
            object.set("type", Some(json!("function")));
            object.set("name", Some(json!(name)));
            object.set("description", description.clone().map(Value::String));
            object.set("parameters", Some(input_schema.clone()));
            if let Some(strict) = strict {
                object.set("strict", Some(json!(strict)));
            }
            if let Some(defer) = defer {
                object.set("defer_loading", Some(defer));
            }
            out.push(object.to_value());
        }
    }
    if let Some(allowed) = allowed_tools {
        let names: Vec<Value> = allowed
            .get("toolNames")
            .and_then(Value::as_array)
            .map(|names| {
                names
                    .iter()
                    .map(|n| json!({ "type": "function", "name": n }))
                    .collect()
            })
            .unwrap_or_default();
        let mode = allowed
            .get("mode")
            .filter(|m| !m.is_null())
            .cloned()
            .unwrap_or(json!("auto"));
        return (
            Some(out),
            Some(json!({ "type": "allowed_tools", "mode": mode, "tools": names })),
            warnings,
        );
    }
    let choice = tool_choice.map(|choice| match choice {
        ToolChoice::Auto => json!("auto"),
        ToolChoice::None => json!("none"),
        ToolChoice::Required => json!("required"),
        ToolChoice::Tool { tool_name } => json!({ "type": "function", "name": tool_name }),
    });
    (Some(out), choice, warnings)
}

impl OpenAIResponsesLanguageModel {
    /// A model with this configuration.
    pub fn new(model_id: &str, config: OpenAIResponsesConfig) -> Self {
        OpenAIResponsesLanguageModel {
            model_id: model_id.to_string(),
            config,
        }
    }

    /// `getArgs`.
    pub fn get_args(&self, options: &CallOptions) -> Result<ResponsesArgs, AiError> {
        let mut warnings = Vec::new();
        let caps = get_openai_model_capabilities(&self.model_id);
        let unsupported = |feature: &str, details: Option<&str>| Warning::Unsupported {
            feature: feature.into(),
            details: details.map(str::to_string),
        };
        if options.top_k.is_some() {
            warnings.push(unsupported("topK", None));
        }
        if options.seed.is_some() {
            warnings.push(unsupported("seed", None));
        }
        if options.presence_penalty.is_some() {
            warnings.push(unsupported("presencePenalty", None));
        }
        if options.frequency_penalty.is_some() {
            warnings.push(unsupported("frequencyPenalty", None));
        }
        if options.stop_sequences.is_some() {
            warnings.push(unsupported("stopSequences", None));
        }
        let name = if self.config.provider.contains("azure") {
            "azure"
        } else {
            "openai"
        };
        let schema = openai_responses_options_schema();
        let provider_options = options.provider_options.as_ref();
        let mut parsed = parse_anthropic_options(name, provider_options, &schema)?;
        if parsed.is_none() && name != "openai" {
            parsed = parse_anthropic_options("openai", provider_options, &schema)?;
        }
        let openai = parsed.unwrap_or_default();
        let opt = |key: &str| openai.get(key).filter(|v| !v.is_null()).cloned();
        let truthy = |key: &str| opt(key).is_some_and(|v| crate::anthropic_tools::truthy(&v));
        let is_reasoning = opt("forceReasoning")
            .and_then(|v| v.as_bool())
            .unwrap_or(caps.is_reasoning_model);
        if truthy("conversation") && truthy("previousResponseId") {
            warnings.push(unsupported(
                "conversation",
                Some("conversation and previousResponseId cannot be used together"),
            ));
        }
        let (tools, tool_choice, tool_warnings) = prepare_responses_tools(
            options.tools.as_deref(),
            options.tool_choice.as_ref(),
            opt("allowedTools").as_ref(),
        );
        let mode = match opt("systemMessageMode").as_ref().and_then(Value::as_str) {
            Some("system") => SystemMessageMode::System,
            Some("developer") => SystemMessageMode::Developer,
            Some(_) => SystemMessageMode::Remove,
            None if is_reasoning || caps.developer_system_messages => SystemMessageMode::Developer,
            None => SystemMessageMode::System,
        };
        let store_option = opt("store").and_then(|v| v.as_bool());
        let (input, input_warnings) = convert_to_openai_responses_input(
            &options.prompt,
            &ResponsesInputOptions {
                system_message_mode: mode,
                provider_options_name: name,
                file_id_prefixes: self.config.file_id_prefixes.as_deref(),
                pass_through_unsupported_files: opt("passThroughUnsupportedFiles")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                store: store_option.unwrap_or(true),
                has_conversation: opt("conversation").is_some(),
                has_previous_response_id: opt("previousResponseId").is_some(),
            },
        )?;
        warnings.extend(input_warnings);
        let strict_json_schema = opt("strictJsonSchema")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let mut include: Option<Vec<Value>> = opt("include").and_then(|v| v.as_array().cloned());
        let mut add_include = |key: &str| match &mut include {
            None => include = Some(vec![json!(key)]),
            Some(list) => {
                if !list.iter().any(|k| k == key) {
                    list.push(json!(key));
                }
            }
        };
        let top_logprobs = match opt("logprobs") {
            Some(Value::Number(n)) => Some(Value::Number(n)),
            Some(Value::Bool(true)) => Some(json!(TOP_LOGPROBS_MAX)),
            _ => None,
        };
        if top_logprobs
            .as_ref()
            .is_some_and(crate::anthropic_tools::truthy)
        {
            add_include("message.output_text.logprobs");
        }
        if store_option == Some(false) && is_reasoning {
            add_include("reasoning.encrypted_content");
        }

        let mut args = JsObject::new();
        args.set("model", Some(json!(self.model_id)));
        args.set("input", Some(Value::Array(input)));
        args.set("temperature", options.temperature.map(js_number));
        args.set("top_p", options.top_p.map(js_number));
        args.set(
            "max_output_tokens",
            options.max_output_tokens.map(|n| json!(n)),
        );
        let json_format = matches!(options.response_format, Some(ResponseFormat::Json { .. }));
        if json_format || truthy("textVerbosity") {
            let mut text = JsObject::new();
            if let Some(ResponseFormat::Json {
                schema,
                name: format_name,
                description,
            }) = &options.response_format
            {
                let format = match schema {
                    Some(schema) => {
                        let mut format = JsObject::new();
                        format.set("type", Some(json!("json_schema")));
                        format.set("strict", Some(json!(strict_json_schema)));
                        format.set(
                            "name",
                            Some(json!(
                                format_name.clone().unwrap_or_else(|| "response".into())
                            )),
                        );
                        format.set("description", description.clone().map(Value::String));
                        format.set("schema", Some(schema.clone()));
                        format.to_value()
                    }
                    None => json!({ "type": "json_object" }),
                };
                text.set("format", Some(format));
            }
            if truthy("textVerbosity") {
                text.set("verbosity", opt("textVerbosity"));
            }
            args.set("text", Some(text.to_value()));
        }
        for (key, option) in [
            ("conversation", "conversation"),
            ("max_tool_calls", "maxToolCalls"),
            ("metadata", "metadata"),
            ("parallel_tool_calls", "parallelToolCalls"),
            ("previous_response_id", "previousResponseId"),
        ] {
            args.set(key, opt(option));
        }
        args.set("store", store_option.map(Value::Bool));
        args.set("user", opt("user"));
        args.set("instructions", opt("instructions"));
        args.set("service_tier", opt("serviceTier"));
        args.set("include", include.map(Value::Array));
        args.set("prompt_cache_key", opt("promptCacheKey"));
        args.set("prompt_cache_retention", opt("promptCacheRetention"));
        args.set("safety_identifier", opt("safetyIdentifier"));
        args.set("top_logprobs", top_logprobs);
        args.set("truncation", opt("truncation"));
        let effort = opt("reasoningEffort");
        let summary = opt("reasoningSummary");
        if is_reasoning && (effort.is_some() || summary.is_some()) {
            let mut reasoning = JsObject::new();
            if let Some(effort) = &effort {
                reasoning.set("effort", Some(effort.clone()));
            }
            if let Some(summary) = &summary {
                reasoning.set("summary", Some(summary.clone()));
            }
            args.set("reasoning", Some(reasoning.to_value()));
        }
        if is_reasoning {
            let keeps_sampling = effort.as_ref().and_then(Value::as_str) == Some("none")
                && caps.supports_non_reasoning_parameters;
            if !keeps_sampling {
                if args.get("temperature").is_some() {
                    args.set("temperature", None);
                    warnings.push(unsupported(
                        "temperature",
                        Some("temperature is not supported for reasoning models"),
                    ));
                }
                if args.get("top_p").is_some() {
                    args.set("top_p", None);
                    warnings.push(unsupported(
                        "topP",
                        Some("topP is not supported for reasoning models"),
                    ));
                }
            }
        } else {
            if effort.is_some() {
                warnings.push(unsupported(
                    "reasoningEffort",
                    Some("reasoningEffort is not supported for non-reasoning models"),
                ));
            }
            if summary.is_some() {
                warnings.push(unsupported(
                    "reasoningSummary",
                    Some("reasoningSummary is not supported for non-reasoning models"),
                ));
            }
        }
        let tier = opt("serviceTier");
        if tier.as_ref().and_then(Value::as_str) == Some("flex") && !caps.supports_flex_processing {
            warnings.push(unsupported(
                "serviceTier",
                Some("flex processing is only available for o3, o4-mini, and gpt-5 models"),
            ));
            args.remove("service_tier");
        }
        if tier.as_ref().and_then(Value::as_str) == Some("priority")
            && !caps.supports_priority_processing
        {
            warnings.push(unsupported(
                "serviceTier",
                Some("priority processing is only available for supported models (gpt-4, gpt-5, gpt-5-mini, o3, o4-mini) and requires Enterprise access. gpt-5-nano is not supported"),
            ));
            args.remove("service_tier");
        }
        args.set("tools", tools.map(Value::Array));
        args.set("tool_choice", tool_choice);
        warnings.extend(tool_warnings);
        Ok(ResponsesArgs {
            args,
            warnings,
            store: store_option,
            provider_options_name: name.to_string(),
            logprobs_requested: truthy("logprobs"),
        })
    }

    fn url(&self) -> String {
        format!("{}/responses", self.config.base_url)
    }

    fn post<T>(
        &self,
        options: &CallOptions,
        body: &Value,
        success: impl FnOnce(HandlerInput, &CancelToken) -> Result<T, AiError>,
        cancel: &CancelToken,
    ) -> Result<T, AiError> {
        let config = (self.config.headers)()?;
        let headers = combine_headers(&[Some(&config), options.headers.as_ref()]);
        let structure = openai_error_structure();
        post_json_to_api(
            PostJson {
                url: self.url(),
                headers,
                body,
                fetch: &self.config.fetch,
                runtime_user_agent: &self.config.runtime_user_agent,
                provider_utils_version: PROVIDER_UTILS_VERSION_TOP_LEVEL,
            },
            |input, cancel| json_error_response_handler(&structure, input, cancel),
            success,
            cancel,
        )
    }
}

fn item_metadata(name: &str, inner: Value) -> Option<ProviderMetadata> {
    let mut map = Map::new();
    map.insert(name.to_string(), inner);
    Some(map)
}

impl LanguageModel for OpenAIResponsesLanguageModel {
    fn provider(&self) -> &str {
        &self.config.provider
    }

    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn supported_urls(&self) -> SupportedUrls {
        vec![
            ("image/*".into(), vec![r"^https?:\/\/.*$".into()]),
            ("application/pdf".into(), vec![r"^https?:\/\/.*$".into()]),
        ]
    }

    fn do_generate(
        &self,
        options: CallOptions,
        cancel: &CancelToken,
    ) -> Result<GenerateResult, AiError> {
        let ResponsesArgs {
            args,
            warnings,
            provider_options_name: name,
            logprobs_requested,
            ..
        } = self.get_args(&options)?;
        let body = args.to_value();
        let schema = openai_responses_response_schema();
        let response = self.post(
            &options,
            &body,
            |input, cancel| json_response_handler(&schema, input, cancel),
            cancel,
        )?;
        let value = &response.value;
        if let Some(error) = value.get("error").filter(|e| !e.is_null()) {
            let mut api = ApiCallError::new(
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                self.url(),
                body.clone(),
            );
            api.status_code = Some(400);
            api.response_headers = Some(response.headers.clone());
            api.response_body_value = Some(response.raw_value.clone());
            api.is_retryable = false;
            return Err(api.into_error());
        }
        let mut content = Vec::new();
        let mut logprobs = Vec::new();
        let mut has_function_call = false;
        let empty = Vec::new();
        for part in value
            .get("output")
            .and_then(Value::as_array)
            .unwrap_or(&empty)
        {
            let text = |key: &str| {
                part.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            match part.get("type").and_then(Value::as_str).unwrap_or_default() {
                "reasoning" => {
                    let mut summaries: Vec<Value> = part
                        .get("summary")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    if summaries.is_empty() {
                        summaries.push(json!({ "type": "summary_text", "text": "" }));
                    }
                    for summary in summaries {
                        content.push(Content::Reasoning {
                            text: summary
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            provider_metadata: item_metadata(
                                &name,
                                json!({
                                    "itemId": part.get("id"),
                                    "reasoningEncryptedContent": part
                                        .get("encrypted_content")
                                        .filter(|v| !v.is_null())
                                        .cloned()
                                        .unwrap_or(Value::Null),
                                }),
                            ),
                        });
                    }
                }
                "message" => {
                    for content_part in part
                        .get("content")
                        .and_then(Value::as_array)
                        .unwrap_or(&empty)
                    {
                        if logprobs_requested
                            && let Some(lp) = content_part
                                .get("logprobs")
                                .filter(|l| crate::anthropic_tools::truthy(l))
                        {
                            logprobs.push(lp.clone());
                        }
                        let annotations = content_part
                            .get("annotations")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        let mut meta = Map::new();
                        meta.insert(
                            "itemId".into(),
                            part.get("id").cloned().unwrap_or(Value::Null),
                        );
                        if let Some(phase) = part.get("phase").filter(|p| !p.is_null()) {
                            meta.insert("phase".into(), phase.clone());
                        }
                        if !annotations.is_empty() {
                            meta.insert("annotations".into(), Value::Array(annotations.clone()));
                        }
                        content.push(Content::Text {
                            text: content_part
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            provider_metadata: item_metadata(&name, Value::Object(meta)),
                        });
                        for annotation in &annotations {
                            if let Some(source) = annotation_source(annotation, &name) {
                                content.push(Content::Source(source));
                            }
                        }
                    }
                }
                "function_call" => {
                    has_function_call = true;
                    let mut meta = Map::new();
                    meta.insert(
                        "itemId".into(),
                        part.get("id").cloned().unwrap_or(Value::Null),
                    );
                    if let Some(namespace) = part.get("namespace").filter(|n| !n.is_null()) {
                        meta.insert("namespace".into(), namespace.clone());
                    }
                    content.push(Content::ToolCall(ToolCall {
                        tool_call_id: text("call_id"),
                        tool_name: text("name"),
                        input: text("arguments"),
                        provider_executed: None,
                        dynamic: None,
                        provider_metadata: item_metadata(&name, Value::Object(meta)),
                    }));
                }
                _ => {}
            }
        }
        let mut meta = Map::new();
        meta.insert(
            "responseId".into(),
            value.get("id").cloned().unwrap_or(Value::Null),
        );
        if !logprobs.is_empty() {
            meta.insert("logprobs".into(), Value::Array(logprobs));
        }
        if let Some(tier) = value.get("service_tier").and_then(Value::as_str) {
            meta.insert("serviceTier".into(), json!(tier));
        }
        let reason = value
            .get("incomplete_details")
            .and_then(|d| d.get("reason"))
            .and_then(Value::as_str);
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        Ok(GenerateResult {
            content,
            finish_reason: FinishReason {
                unified: map_openai_response_finish_reason(reason, has_function_call),
                raw: reason.map(str::to_string),
            },
            usage: convert_openai_responses_usage(value.get("usage")),
            provider_metadata: item_metadata(&name, Value::Object(meta)),
            request: RequestInfo { body: Some(body) },
            response: GenerateResponseInfo {
                metadata: ResponseMetadata {
                    id: text("id"),
                    timestamp: value
                        .get("created_at")
                        .and_then(Value::as_f64)
                        .map(|s| (s * 1000.0) as i64),
                    model_id: text("model"),
                },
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
        let ResponsesArgs {
            args,
            warnings,
            store,
            provider_options_name,
            logprobs_requested,
        } = self.get_args(&options)?;
        let body = args.to_value();
        let mut sent = args;
        sent.set("stream", Some(json!(true)));
        let sent = sent.to_value();
        let schema = openai_responses_chunk_schema();
        let (headers, events) = self.post(
            &options,
            &sent,
            |input, _| {
                Ok((
                    input.response.header_record(),
                    JsonEventStream::new(input.response.body, schema),
                ))
            },
            cancel,
        )?;
        Ok(StreamResult {
            stream: Box::new(OpenAIResponsesStream::new(
                events,
                ResponsesStreamConfig {
                    warnings,
                    include_raw: options.include_raw_chunks.unwrap_or(false),
                    // The transform tests the option as given: an absent `store` is falsy there,
                    // although the input conversion defaults it to true.
                    store: store == Some(true),
                    provider_options_name,
                    logprobs_requested,
                },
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

    #[test]
    fn finish_reasons_and_capabilities() {
        let cases = [
            (None, false, "stop"),
            (None, true, "tool-calls"),
            (Some("max_output_tokens"), true, "length"),
            (Some("content_filter"), false, "content-filter"),
            (Some("other"), false, "other"),
            (Some("other"), true, "tool-calls"),
        ];
        for (raw, calls, unified) in cases {
            assert_eq!(
                map_openai_response_finish_reason(raw, calls).as_str(),
                unified
            );
        }
        assert!(get_openai_model_capabilities("gpt-5-mini").is_reasoning_model);
        assert!(!get_openai_model_capabilities("gpt-5-chat-latest").is_reasoning_model);
        assert!(get_openai_model_capabilities("gpt-5.1").supports_non_reasoning_parameters);
        assert_eq!(convert_openai_responses_usage(None), Usage::default());
    }
}
