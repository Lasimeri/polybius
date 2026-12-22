//! `AnthropicMessagesLanguageModel` of `@ai-sdk/anthropic` 3.0.81
//! (`src/anthropic-messages-language-model.ts` without its stream transform, which is in
//! `anthropic_stream.rs`), with the error schema (`src/anthropic-error.ts`), the response and
//! chunk schemas (`src/anthropic-messages-api.ts`), the call options
//! (`src/anthropic-messages-options.ts`), `mapAnthropicStopReason`,
//! `convertAnthropicMessagesUsage`, `sanitizeJsonSchema`, `getModelCapabilities` and the
//! citation sources.
//!
//! `doStream` keeps the SDK's first-chunk check: when the first part after `stream-start` (and
//! after one `raw` part) is an `error`, the call fails with an `APICallError` (status 529 and
//! retryable for `overloaded_error`, else 500).
//!
//! Not ported (no ZCodium caller registers the tools that produce them; lanes/m1/API.md
//! section 4): response content blocks of code execution, web fetch, tool search, advisor and
//! MCP tools. The response and chunk schemas do not list them, so such a block fails validation
//! (`doGenerate`: `Invalid JSON response`; `doStream`: an `error` part). The `json` response
//! tool, web search results, citations, thinking, redacted thinking and compaction blocks are
//! ported. Difference: when the first stream event is a chunk that failed to parse (not an
//! Anthropic `error` event), the thrown `APICallError` has `responseBody` `"{}"` (JavaScript
//! prints the own enumerable fields of the parse error there).

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_rt::CancelToken;
use zc_schema::schema::{
    Schema, array, boolean, discriminated_union, enum_, int, literal, loose_object, number, object,
    record, string, union, unknown,
};

use crate::anthropic_prompt::{convert_to_anthropic_messages_prompt, parse_anthropic_options};
use crate::anthropic_stream::{AnthropicMessagesStream, AnthropicStreamConfig};
use crate::anthropic_tools::{
    CacheControlValidator, PrepareToolsArgs, ToolNameMapping, merge_betas, prepare_tools, truthy,
};
use crate::error::{AiError, ApiCallError};
use crate::fetch::SharedFetch;
use crate::http::{
    ErrorStructure, HandlerInput, JsonEventStream, PROVIDER_UTILS_VERSION_TOP_LEVEL, PostJson,
    combine_headers, json_error_response_handler, json_response_handler, post_json_to_api,
};
use crate::types::{
    CallOptions, Content, FinishReason, GenerateResponseInfo, GenerateResult, HeaderList,
    InputTokens, LanguageModel, LanguageModelStream, Message, OutputTokens, Prompt,
    ProviderMetadata, RequestInfo, ResponseFormat, ResponseMetadata, Source, StreamPart,
    StreamResponseInfo, StreamResult, SupportedUrls, Tool, ToolCall, ToolResult,
    UnifiedFinishReason, Usage, UserPart, Warning,
};
use crate::util::{IdGenerator, JsObject, generate_id, js_number};

/// The provider headers, built per call (`config.headers()`).
pub type HeadersFn = Arc<dyn Fn() -> Result<HeaderList, AiError> + Send + Sync>;

/// The configuration a messages model is created with (`AnthropicMessagesConfig`).
#[derive(Clone)]
pub struct AnthropicMessagesConfig {
    /// `anthropic.messages` or the provider name.
    pub provider: String,
    /// The base URL without trailing slash.
    pub base_url: String,
    /// The provider headers.
    pub headers: HeadersFn,
    /// The `fetch`.
    pub fetch: SharedFetch,
    /// The id generator of source parts (default `generateId`).
    pub generate_id: Option<IdGenerator>,
    /// `supportedUrls`.
    pub supported_urls: SupportedUrls,
    /// The runtime part of the user agent.
    pub runtime_user_agent: String,
}

/// The messages model.
#[derive(Clone)]
pub struct AnthropicMessagesLanguageModel {
    model_id: String,
    config: AnthropicMessagesConfig,
}

// ---------------------------------------------------------------------------------------------
// Schemas
// ---------------------------------------------------------------------------------------------

/// `anthropicErrorDataSchema`.
pub fn anthropic_error_data_schema() -> Schema {
    object([
        ("type", literal("error")),
        ("error", object([("type", string()), ("message", string())])),
    ])
}

fn error_message(data: &Value) -> String {
    data.get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `anthropicFailedResponseHandler`'s error structure.
pub fn anthropic_error_structure() -> ErrorStructure {
    ErrorStructure {
        error_schema: anthropic_error_data_schema(),
        error_to_message: error_message,
    }
}

/// `anthropicLanguageModelOptions`.
pub fn anthropic_language_model_options_schema() -> Schema {
    let input_tokens = || object([("type", literal("input_tokens")), ("value", number())]);
    object([
        ("sendReasoning", boolean().optional()),
        (
            "structuredOutputMode",
            enum_(&["outputFormat", "jsonTool", "auto"]).optional(),
        ),
        (
            "thinking",
            discriminated_union(
                "type",
                vec![
                    object([
                        ("type", literal("adaptive")),
                        ("display", enum_(&["omitted", "summarized"]).optional()),
                    ]),
                    object([
                        ("type", literal("enabled")),
                        ("budgetTokens", number().optional()),
                    ]),
                    object([("type", literal("disabled"))]),
                ],
            )
            .optional(),
        ),
        ("disableParallelToolUse", boolean().optional()),
        (
            "cacheControl",
            object([
                ("type", literal("ephemeral")),
                ("ttl", union(vec![literal("5m"), literal("1h")]).optional()),
            ])
            .optional(),
        ),
        (
            "metadata",
            object([("userId", string().optional())]).optional(),
        ),
        (
            "mcpServers",
            array(object([
                ("type", literal("url")),
                ("name", string()),
                ("url", string()),
                ("authorizationToken", string().nullish()),
                (
                    "toolConfiguration",
                    object([
                        ("enabled", boolean().nullish()),
                        ("allowedTools", array(string()).nullish()),
                    ])
                    .nullish(),
                ),
            ]))
            .optional(),
        ),
        (
            "container",
            object([
                ("id", string().optional()),
                (
                    "skills",
                    array(object([
                        ("type", union(vec![literal("anthropic"), literal("custom")])),
                        ("skillId", string()),
                        ("version", string().optional()),
                    ]))
                    .optional(),
                ),
            ])
            .optional(),
        ),
        ("toolStreaming", boolean().optional()),
        (
            "effort",
            enum_(&["low", "medium", "high", "xhigh", "max"]).optional(),
        ),
        (
            "taskBudget",
            object([
                ("type", literal("tokens")),
                ("total", int().gte(2e4)),
                ("remaining", int().gte(0).optional()),
            ])
            .optional(),
        ),
        ("speed", enum_(&["fast", "standard"]).optional()),
        ("inferenceGeo", enum_(&["us", "global"]).optional()),
        ("anthropicBeta", array(string()).optional()),
        (
            "contextManagement",
            object([(
                "edits",
                array(discriminated_union(
                    "type",
                    vec![
                        object([
                            ("type", literal("clear_tool_uses_20250919")),
                            (
                                "trigger",
                                discriminated_union(
                                    "type",
                                    vec![
                                        input_tokens(),
                                        object([
                                            ("type", literal("tool_uses")),
                                            ("value", number()),
                                        ]),
                                    ],
                                )
                                .optional(),
                            ),
                            (
                                "keep",
                                object([("type", literal("tool_uses")), ("value", number())])
                                    .optional(),
                            ),
                            ("clearAtLeast", input_tokens().optional()),
                            ("clearToolInputs", boolean().optional()),
                            ("excludeTools", array(string()).optional()),
                        ]),
                        object([
                            ("type", literal("clear_thinking_20251015")),
                            (
                                "keep",
                                union(vec![
                                    literal("all"),
                                    object([
                                        ("type", literal("thinking_turns")),
                                        ("value", number()),
                                    ]),
                                ])
                                .optional(),
                            ),
                        ]),
                        object([
                            ("type", literal("compact_20260112")),
                            ("trigger", input_tokens().optional()),
                            ("pauseAfterCompaction", boolean().optional()),
                            ("instructions", string().optional()),
                        ]),
                    ],
                )),
            )])
            .optional(),
        ),
    ])
}

fn caller_schema(with_20250825: bool) -> Schema {
    let mut options = Vec::new();
    if with_20250825 {
        options.push(object([
            ("type", literal("code_execution_20250825")),
            ("tool_id", string()),
        ]));
    }
    options.push(object([
        ("type", literal("code_execution_20260120")),
        ("tool_id", string()),
    ]));
    options.push(object([("type", literal("direct"))]));
    union(options).optional()
}

fn citation_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            object([
                ("type", literal("web_search_result_location")),
                ("cited_text", string()),
                ("url", string()),
                ("title", string()),
                ("encrypted_index", string()),
            ]),
            object([
                ("type", literal("page_location")),
                ("cited_text", string()),
                ("document_index", number()),
                ("document_title", string().nullable()),
                ("start_page_number", number()),
                ("end_page_number", number()),
            ]),
            object([
                ("type", literal("char_location")),
                ("cited_text", string()),
                ("document_index", number()),
                ("document_title", string().nullable()),
                ("start_char_index", number()),
                ("end_char_index", number()),
            ]),
        ],
    )
}

fn web_search_result_block_schema() -> Schema {
    object([
        ("type", literal("web_search_tool_result")),
        ("tool_use_id", string()),
        (
            "content",
            union(vec![
                array(object([
                    ("type", literal("web_search_result")),
                    ("url", string()),
                    ("title", string()),
                    ("encrypted_content", string()),
                    ("page_age", string().nullish()),
                ])),
                object([
                    ("type", literal("web_search_tool_result_error")),
                    ("error_code", string()),
                ]),
            ]),
        ),
    ])
}

fn iterations_schema() -> Schema {
    array(union(vec![
        object([
            (
                "type",
                union(vec![literal("compaction"), literal("message")]),
            ),
            ("input_tokens", number()),
            ("output_tokens", number()),
            ("cache_creation_input_tokens", number().nullish()),
            ("cache_read_input_tokens", number().nullish()),
        ]),
        object([
            ("type", literal("advisor_message")),
            ("model", string()),
            ("input_tokens", number()),
            ("output_tokens", number()),
            ("cache_creation_input_tokens", number().nullish()),
            ("cache_read_input_tokens", number().nullish()),
        ]),
    ]))
    .nullish()
}

fn skills_schema() -> Schema {
    array(object([
        ("type", union(vec![literal("anthropic"), literal("custom")])),
        ("skill_id", string()),
        ("version", string()),
    ]))
    .nullish()
}

fn context_management_schema() -> Schema {
    object([(
        "applied_edits",
        array(union(vec![
            object([
                ("type", literal("clear_tool_uses_20250919")),
                ("cleared_tool_uses", number()),
                ("cleared_input_tokens", number()),
            ]),
            object([
                ("type", literal("clear_thinking_20251015")),
                ("cleared_thinking_turns", number()),
                ("cleared_input_tokens", number()),
            ]),
            object([("type", literal("compact_20260112"))]),
        ])),
    )])
    .nullish()
}

/// `anthropicMessagesResponseSchema` (the content blocks ZCodium can receive).
pub fn anthropic_messages_response_schema() -> Schema {
    object([
        ("type", literal("message")),
        ("id", string().nullish()),
        ("model", string().nullish()),
        (
            "content",
            array(discriminated_union(
                "type",
                vec![
                    object([
                        ("type", literal("text")),
                        ("text", string()),
                        ("citations", array(citation_schema()).optional()),
                    ]),
                    object([
                        ("type", literal("thinking")),
                        ("thinking", string()),
                        ("signature", string()),
                    ]),
                    object([("type", literal("redacted_thinking")), ("data", string())]),
                    object([("type", literal("compaction")), ("content", string())]),
                    object([
                        ("type", literal("tool_use")),
                        ("id", string()),
                        ("name", string()),
                        ("input", unknown()),
                        ("caller", caller_schema(true)),
                    ]),
                    object([
                        ("type", literal("server_tool_use")),
                        ("id", string()),
                        ("name", string()),
                        ("input", record(string(), unknown()).nullish()),
                        ("caller", caller_schema(false)),
                    ]),
                    web_search_result_block_schema(),
                ],
            )),
        ),
        ("stop_reason", string().nullish()),
        ("stop_sequence", string().nullish()),
        (
            "usage",
            loose_object([
                ("input_tokens", number()),
                ("output_tokens", number()),
                ("cache_creation_input_tokens", number().nullish()),
                ("cache_read_input_tokens", number().nullish()),
                ("iterations", iterations_schema()),
            ]),
        ),
        (
            "container",
            object([
                ("expires_at", string()),
                ("id", string()),
                ("skills", skills_schema()),
            ])
            .nullish(),
        ),
        ("context_management", context_management_schema()),
    ])
}

/// `anthropicMessagesChunkSchema` (the content blocks ZCodium can receive).
pub fn anthropic_messages_chunk_schema() -> Schema {
    discriminated_union(
        "type",
        vec![
            object([
                ("type", literal("message_start")),
                (
                    "message",
                    object([
                        ("id", string().nullish()),
                        ("model", string().nullish()),
                        ("role", string().nullish()),
                        (
                            "usage",
                            loose_object([
                                ("input_tokens", number()),
                                ("cache_creation_input_tokens", number().nullish()),
                                ("cache_read_input_tokens", number().nullish()),
                            ]),
                        ),
                        (
                            "content",
                            array(discriminated_union(
                                "type",
                                vec![object([
                                    ("type", literal("tool_use")),
                                    ("id", string()),
                                    ("name", string()),
                                    ("input", unknown()),
                                    ("caller", caller_schema(true)),
                                ])],
                            ))
                            .nullish(),
                        ),
                        ("stop_reason", string().nullish()),
                        (
                            "container",
                            object([("expires_at", string()), ("id", string())]).nullish(),
                        ),
                    ]),
                ),
            ]),
            object([
                ("type", literal("content_block_start")),
                ("index", number()),
                (
                    "content_block",
                    discriminated_union(
                        "type",
                        vec![
                            object([("type", literal("text")), ("text", string())]),
                            object([("type", literal("thinking")), ("thinking", string())]),
                            object([
                                ("type", literal("tool_use")),
                                ("id", string()),
                                ("name", string()),
                                ("input", record(string(), unknown()).optional()),
                                ("caller", caller_schema(true)),
                            ]),
                            object([("type", literal("redacted_thinking")), ("data", string())]),
                            object([
                                ("type", literal("compaction")),
                                ("content", string().nullish()),
                            ]),
                            object([
                                ("type", literal("server_tool_use")),
                                ("id", string()),
                                ("name", string()),
                                ("input", record(string(), unknown()).nullish()),
                                ("caller", caller_schema(false)),
                            ]),
                            web_search_result_block_schema(),
                        ],
                    ),
                ),
            ]),
            object([
                ("type", literal("content_block_delta")),
                ("index", number()),
                (
                    "delta",
                    discriminated_union(
                        "type",
                        vec![
                            object([
                                ("type", literal("input_json_delta")),
                                ("partial_json", string()),
                            ]),
                            object([("type", literal("text_delta")), ("text", string())]),
                            object([("type", literal("thinking_delta")), ("thinking", string())]),
                            object([
                                ("type", literal("signature_delta")),
                                ("signature", string()),
                            ]),
                            object([
                                ("type", literal("compaction_delta")),
                                ("content", string().nullish()),
                            ]),
                            object([
                                ("type", literal("citations_delta")),
                                ("citation", citation_schema()),
                            ]),
                        ],
                    ),
                ),
            ]),
            object([("type", literal("content_block_stop")), ("index", number())]),
            object([
                ("type", literal("error")),
                ("error", object([("type", string()), ("message", string())])),
            ]),
            object([
                ("type", literal("message_delta")),
                (
                    "delta",
                    object([
                        ("stop_reason", string().nullish()),
                        ("stop_sequence", string().nullish()),
                        (
                            "container",
                            object([
                                ("expires_at", string()),
                                ("id", string()),
                                ("skills", skills_schema()),
                            ])
                            .nullish(),
                        ),
                    ]),
                ),
                (
                    "usage",
                    loose_object([
                        ("input_tokens", number().nullish()),
                        ("output_tokens", number()),
                        ("cache_creation_input_tokens", number().nullish()),
                        ("cache_read_input_tokens", number().nullish()),
                        ("iterations", iterations_schema()),
                    ]),
                ),
                ("context_management", context_management_schema()),
            ]),
            object([("type", literal("message_stop"))]),
            object([("type", literal("ping"))]),
        ],
    )
}

// ---------------------------------------------------------------------------------------------
// Mappings shared with the stream
// ---------------------------------------------------------------------------------------------

/// `mapAnthropicStopReason`.
pub fn map_anthropic_stop_reason(
    reason: Option<&str>,
    is_json_response_from_tool: bool,
) -> UnifiedFinishReason {
    match reason {
        Some("pause_turn" | "end_turn" | "stop_sequence") => UnifiedFinishReason::Stop,
        Some("refusal") => UnifiedFinishReason::ContentFilter,
        Some("tool_use") if is_json_response_from_tool => UnifiedFinishReason::Stop,
        Some("tool_use") => UnifiedFinishReason::ToolCalls,
        Some("max_tokens" | "model_context_window_exceeded") => UnifiedFinishReason::Length,
        _ => UnifiedFinishReason::Other,
    }
}

fn count(value: Option<&Value>) -> i64 {
    value
        .filter(|v| !v.is_null())
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|n| n as i64)))
        .unwrap_or(0)
}

/// `convertAnthropicMessagesUsage({ usage, rawUsage })` over the wire usage object.
pub fn convert_anthropic_messages_usage(usage: &Value, raw_usage: Option<&Value>) -> Usage {
    let cache_write = count(usage.get("cache_creation_input_tokens"));
    let cache_read = count(usage.get("cache_read_input_tokens"));
    let executor: Vec<&Value> = usage
        .get("iterations")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|i| {
                    matches!(
                        i.get("type").and_then(Value::as_str),
                        Some("compaction" | "message")
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let (input, output) = if executor.is_empty() {
        (
            count(usage.get("input_tokens")),
            count(usage.get("output_tokens")),
        )
    } else {
        executor.iter().fold((0, 0), |(i, o), iter| {
            (
                i + count(iter.get("input_tokens")),
                o + count(iter.get("output_tokens")),
            )
        })
    };
    Usage {
        input_tokens: InputTokens {
            total: Some(input + cache_write + cache_read),
            no_cache: Some(input),
            cache_read: Some(cache_read),
            cache_write: Some(cache_write),
        },
        output_tokens: OutputTokens {
            total: Some(output),
            text: None,
            reasoning: None,
        },
        raw: Some(raw_usage.cloned().unwrap_or_else(|| usage.clone())),
    }
}

/// The `iterations` of the provider metadata (`null` when absent).
pub(crate) fn map_iterations(iterations: Option<&Value>) -> Value {
    let Some(items) = iterations.filter(|v| truthy(v)).and_then(Value::as_array) else {
        return Value::Null;
    };
    Value::Array(
        items
            .iter()
            .map(|iter| {
                let mut out = Map::new();
                out.insert(
                    "type".into(),
                    iter.get("type").cloned().unwrap_or(Value::Null),
                );
                if iter.get("type").and_then(Value::as_str) == Some("advisor_message") {
                    out.insert(
                        "model".into(),
                        iter.get("model").cloned().unwrap_or(Value::Null),
                    );
                }
                out.insert(
                    "inputTokens".into(),
                    iter.get("input_tokens").cloned().unwrap_or(Value::Null),
                );
                out.insert(
                    "outputTokens".into(),
                    iter.get("output_tokens").cloned().unwrap_or(Value::Null),
                );
                for (from, to) in [
                    ("cache_creation_input_tokens", "cacheCreationInputTokens"),
                    ("cache_read_input_tokens", "cacheReadInputTokens"),
                ] {
                    if let Some(value) = iter.get(from).filter(|v| truthy(v)) {
                        out.insert(to.into(), value.clone());
                    }
                }
                Value::Object(out)
            })
            .collect(),
    )
}

/// The `container` of the provider metadata (`null` when absent).
pub(crate) fn map_container(container: Option<&Value>, with_skills: bool) -> Value {
    let Some(container) = container.filter(|c| !c.is_null()) else {
        return Value::Null;
    };
    let skills = if with_skills {
        container
            .get("skills")
            .and_then(Value::as_array)
            .map(|skills| {
                Value::Array(
                    skills
                        .iter()
                        .map(|s| {
                            json!({
                                "type": s.get("type"),
                                "skillId": s.get("skill_id"),
                                "version": s.get("version"),
                            })
                        })
                        .collect(),
                )
            })
            .unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    json!({
        "expiresAt": container.get("expires_at"),
        "id": container.get("id"),
        "skills": skills,
    })
}

/// `mapAnthropicResponseContextManagement` (`null` when absent).
pub(crate) fn map_context_management(value: Option<&Value>) -> Value {
    let Some(value) = value.filter(|v| truthy(v)) else {
        return Value::Null;
    };
    let edits: Vec<Value> = value
        .get("applied_edits")
        .and_then(Value::as_array)
        .map(|edits| {
            edits
                .iter()
                .filter_map(|edit| match edit.get("type").and_then(Value::as_str) {
                    Some(kind @ "clear_tool_uses_20250919") => Some(json!({
                        "type": kind,
                        "clearedToolUses": edit.get("cleared_tool_uses"),
                        "clearedInputTokens": edit.get("cleared_input_tokens"),
                    })),
                    Some(kind @ "clear_thinking_20251015") => Some(json!({
                        "type": kind,
                        "clearedThinkingTurns": edit.get("cleared_thinking_turns"),
                        "clearedInputTokens": edit.get("cleared_input_tokens"),
                    })),
                    Some(kind @ "compact_20260112") => Some(json!({ "type": kind })),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    json!({ "appliedEdits": edits })
}

/// A document a citation may point to (`extractCitationDocuments`).
#[derive(Debug, Clone)]
pub struct CitationDocument {
    /// The title (the file name, else `Untitled Document`).
    pub title: String,
    /// The file name.
    pub filename: Option<String>,
    /// The media type.
    pub media_type: String,
}

/// `extractCitationDocuments(prompt)`: the PDF and text files of user messages with citations
/// enabled.
pub fn extract_citation_documents(prompt: &Prompt) -> Vec<CitationDocument> {
    let mut out = Vec::new();
    for message in prompt {
        let Message::User { content, .. } = message else {
            continue;
        };
        for part in content {
            let UserPart::File(file) = part else {
                continue;
            };
            if file.media_type != "application/pdf" && file.media_type != "text/plain" {
                continue;
            }
            let enabled = file
                .provider_options
                .as_ref()
                .and_then(|o| o.get("anthropic"))
                .and_then(|a| a.get("citations"))
                .and_then(|c| c.get("enabled"))
                .filter(|v| !v.is_null())
                .is_some_and(truthy);
            if enabled {
                out.push(CitationDocument {
                    title: file
                        .filename
                        .clone()
                        .unwrap_or_else(|| "Untitled Document".into()),
                    filename: file.filename.clone(),
                    media_type: file.media_type.clone(),
                });
            }
        }
    }
    out
}

/// `createCitationSource`.
pub fn create_citation_source(
    citation: &Value,
    documents: &[CitationDocument],
    generate_id: &IdGenerator,
) -> Option<Source> {
    let field = |key: &str| citation.get(key).cloned().unwrap_or(Value::Null);
    let kind = citation.get("type").and_then(Value::as_str);
    if kind == Some("web_search_result_location") {
        let mut meta = Map::new();
        meta.insert(
            "anthropic".into(),
            json!({ "citedText": field("cited_text"), "encryptedIndex": field("encrypted_index") }),
        );
        return Some(Source::Url {
            id: generate_id(),
            url: citation
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
            title: citation
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_string),
            provider_metadata: Some(meta),
        });
    }
    if kind != Some("page_location") && kind != Some("char_location") {
        return None;
    }
    let index = citation.get("document_index").and_then(Value::as_u64)?;
    let document = documents.get(index as usize)?;
    let anthropic = if kind == Some("page_location") {
        json!({
            "citedText": field("cited_text"),
            "startPageNumber": field("start_page_number"),
            "endPageNumber": field("end_page_number"),
        })
    } else {
        json!({
            "citedText": field("cited_text"),
            "startCharIndex": field("start_char_index"),
            "endCharIndex": field("end_char_index"),
        })
    };
    let mut meta = Map::new();
    meta.insert("anthropic".into(), anthropic);
    Some(Source::Document {
        id: generate_id(),
        media_type: document.media_type.clone(),
        title: citation
            .get("document_title")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| document.title.clone()),
        filename: document.filename.clone(),
        provider_metadata: Some(meta),
    })
}

/// `getModelCapabilities(modelId)`: `(maxOutputTokens, supportsStructuredOutput,
/// rejectsSamplingParameters, isKnownModel)`.
pub fn get_model_capabilities(model_id: &str) -> (f64, bool, bool, bool) {
    let has = |s: &str| model_id.contains(s);
    if has("claude-opus-4-8") || has("claude-opus-4-7") {
        (128e3, true, true, true)
    } else if has("claude-sonnet-4-6") || has("claude-opus-4-6") {
        (128e3, true, false, true)
    } else if has("claude-sonnet-4-5") || has("claude-opus-4-5") || has("claude-haiku-4-5") {
        (64e3, true, false, true)
    } else if has("claude-opus-4-1") {
        (32e3, true, false, true)
    } else if has("claude-sonnet-4-") {
        (64e3, false, false, true)
    } else if has("claude-opus-4-") {
        (32e3, false, false, true)
    } else if has("claude-3-haiku") {
        (4096.0, false, false, true)
    } else {
        (4096.0, false, false, false)
    }
}

/// `hasWebTool20260209WithoutCodeExecution(args.tools)`.
pub fn has_web_tool_20260209_without_code_execution(tools: Option<&Value>) -> bool {
    let Some(tools) = tools.and_then(Value::as_array) else {
        return false;
    };
    let web = tools.iter().any(|t| {
        matches!(
            t.get("type").and_then(Value::as_str),
            Some("web_fetch_20260209" | "web_search_20260209")
        )
    });
    let code = tools
        .iter()
        .any(|t| t.get("name").and_then(Value::as_str) == Some("code_execution"));
    web && !code
}

const SUPPORTED_STRING_FORMATS: &[&str] = &[
    "date-time",
    "time",
    "date",
    "duration",
    "email",
    "hostname",
    "uri",
    "ipv4",
    "ipv6",
    "uuid",
];

const DESCRIPTION_CONSTRAINT_KEYS: &[&str] = &[
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "minLength",
    "maxLength",
    "pattern",
    "minItems",
    "maxItems",
    "uniqueItems",
    "minProperties",
    "maxProperties",
    "not",
];

fn non_null<'a>(schema: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    schema.get(key).filter(|v| !v.is_null())
}

fn sanitize_definition(definition: &Value) -> Value {
    match definition {
        Value::Object(map) => sanitize_schema(map),
        other => other.clone(),
    }
}

fn sanitize_map(value: &Value) -> Value {
    Value::Object(
        value
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| (k.clone(), sanitize_definition(v)))
                    .collect()
            })
            .unwrap_or_default(),
    )
}

fn sanitize_list(value: &Value) -> Value {
    Value::Array(
        value
            .as_array()
            .map(|items| items.iter().map(sanitize_definition).collect())
            .unwrap_or_default(),
    )
}

fn constraint_description(schema: &Map<String, Value>) -> Option<String> {
    let mut parts: Vec<String> = DESCRIPTION_CONSTRAINT_KEYS
        .iter()
        .filter_map(|key| {
            let value = schema
                .get(*key)
                .filter(|v| !v.is_null() && **v != json!(false))?;
            let mut name = String::new();
            for c in key.chars() {
                if c.is_ascii_uppercase() {
                    name.push(' ');
                    name.push(c.to_ascii_lowercase());
                } else {
                    name.push(c);
                }
            }
            let text = match value {
                Value::String(s) => s.clone(),
                other => zc_json::stringify::to_string(other),
            };
            Some(format!("{name}: {text}"))
        })
        .collect();
    if let Some(format) = schema.get("format").and_then(Value::as_str)
        && !SUPPORTED_STRING_FORMATS.contains(&format)
    {
        parts.push(format!("format: {format}"));
    }
    (!parts.is_empty()).then(|| format!("{}.", parts.join("; ")))
}

fn sanitize_schema(schema: &Map<String, Value>) -> Value {
    if let Some(reference) = non_null(schema, "$ref") {
        return json!({ "$ref": reference });
    }
    let mut out = Map::new();
    for key in ["$schema", "$id", "title", "description"] {
        if let Some(value) = non_null(schema, key) {
            out.insert(key.into(), value.clone());
        }
    }
    for key in ["default", "const"] {
        if let Some(value) = schema.get(key) {
            out.insert(key.into(), value.clone());
        }
    }
    for key in ["enum", "type"] {
        if let Some(value) = non_null(schema, key) {
            out.insert(key.into(), value.clone());
        }
    }
    if let Some(any_of) = non_null(schema, "anyOf") {
        out.insert("anyOf".into(), sanitize_list(any_of));
    } else if let Some(one_of) = non_null(schema, "oneOf") {
        out.insert("anyOf".into(), sanitize_list(one_of));
    }
    if let Some(all_of) = non_null(schema, "allOf") {
        out.insert("allOf".into(), sanitize_list(all_of));
    }
    for key in ["definitions", "$defs"] {
        if let Some(defs) = non_null(schema, key) {
            out.insert(key.into(), sanitize_map(defs));
        }
    }
    let properties = non_null(schema, "properties");
    if schema.get("type").and_then(Value::as_str) == Some("object") || properties.is_some() {
        if let Some(properties) = properties {
            out.insert("properties".into(), sanitize_map(properties));
        }
        out.insert("additionalProperties".into(), json!(false));
        if let Some(required) = non_null(schema, "required") {
            out.insert("required".into(), required.clone());
        }
    }
    if let Some(items) = non_null(schema, "items") {
        let value = if items.is_array() {
            sanitize_list(items)
        } else {
            sanitize_definition(items)
        };
        out.insert("items".into(), value);
    }
    if let Some(format) = schema.get("format").and_then(Value::as_str)
        && SUPPORTED_STRING_FORMATS.contains(&format)
    {
        out.insert("format".into(), json!(format));
    }
    if let Some(description) = constraint_description(schema) {
        let merged = match out.get("description").filter(|d| !d.is_null()) {
            None => description,
            Some(existing) => {
                let existing = match existing {
                    Value::String(s) => s.clone(),
                    other => zc_json::stringify::to_string(other),
                };
                format!("{existing}\n{description}")
            }
        };
        out.insert("description".into(), json!(merged));
    }
    Value::Object(out)
}

/// `sanitizeJsonSchema`.
pub fn sanitize_json_schema(schema: &Value) -> Value {
    sanitize_definition(schema)
}

// ---------------------------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------------------------

/// The request body and what `doGenerate` / `doStream` need besides it (`getArgs`).
pub struct AnthropicArgs {
    /// The body (with `undefined` slots).
    pub args: JsObject,
    /// Warnings.
    pub warnings: Vec<Warning>,
    /// The betas, in insertion order.
    pub betas: Vec<String>,
    /// Whether the `json` tool carries the structured output.
    pub uses_json_response_tool: bool,
    /// The provider tool names.
    pub tool_name_mapping: ToolNameMapping,
    /// `providerOptionsName`.
    pub provider_options_name: String,
    /// Whether options were given under the custom provider name.
    pub used_custom_provider_key: bool,
}

/// A number as JavaScript prints it in a template string.
fn js_text(n: f64) -> String {
    zc_json::stringify::to_string(&js_number(n))
}

fn opt<'a>(options: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    options.get(key).filter(|v| !v.is_null())
}

fn context_edits(edits: &Value, warnings: &mut Vec<Warning>) -> Value {
    let mut out = Vec::new();
    for edit in edits.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let kind = edit.get("type").and_then(Value::as_str).unwrap_or_default();
        let mut object = JsObject::new();
        object.set("type", edit.get("type").cloned());
        let copy = |object: &mut JsObject, from: &str, to: &str| {
            if let Some(value) = edit.get(from) {
                object.set(to, Some(value.clone()));
            }
        };
        match kind {
            "clear_tool_uses_20250919" => {
                copy(&mut object, "trigger", "trigger");
                copy(&mut object, "keep", "keep");
                copy(&mut object, "clearAtLeast", "clear_at_least");
                copy(&mut object, "clearToolInputs", "clear_tool_inputs");
                copy(&mut object, "excludeTools", "exclude_tools");
            }
            "clear_thinking_20251015" => copy(&mut object, "keep", "keep"),
            "compact_20260112" => {
                copy(&mut object, "trigger", "trigger");
                copy(
                    &mut object,
                    "pauseAfterCompaction",
                    "pause_after_compaction",
                );
                copy(&mut object, "instructions", "instructions");
            }
            _ => {
                warnings.push(Warning::Other {
                    message: format!("Unknown context management strategy: {kind}"),
                });
                continue;
            }
        }
        out.push(object.to_value());
    }
    json!({ "edits": out })
}

impl AnthropicMessagesLanguageModel {
    /// A model with this configuration.
    pub fn new(model_id: &str, config: AnthropicMessagesConfig) -> Self {
        AnthropicMessagesLanguageModel {
            model_id: model_id.to_string(),
            config,
        }
    }

    /// `providerOptionsName`: the provider id before the first dot.
    pub fn provider_options_name(&self) -> String {
        match self.config.provider.find('.') {
            Some(dot) => self.config.provider[..dot].to_string(),
            None => self.config.provider.clone(),
        }
    }

    fn id_generator(&self) -> IdGenerator {
        self.config
            .generate_id
            .clone()
            .unwrap_or_else(|| Arc::new(generate_id))
    }

    /// `getBetasFromHeaders(requestHeaders)`.
    fn betas_from_headers(&self, request: Option<&HeaderList>) -> Result<Vec<String>, AiError> {
        let config = (self.config.headers)()?;
        let find = |list: &HeaderList| {
            list.iter()
                .find(|(k, v)| k == "anthropic-beta" && v.is_some())
                .and_then(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let mut out = Vec::new();
        let config_beta = find(&config);
        let request_beta = request.map(find).unwrap_or_default();
        for text in [config_beta, request_beta] {
            for beta in text.to_lowercase().split(',') {
                let beta = beta.trim_matches(zc_json::number::is_js_whitespace);
                if !beta.is_empty() && !out.iter().any(|b: &String| b == beta) {
                    out.push(beta.to_string());
                }
            }
        }
        Ok(out)
    }

    /// `getArgs`.
    pub fn get_args(
        &self,
        options: &CallOptions,
        stream: bool,
        user_supplied_betas: &[String],
    ) -> Result<AnthropicArgs, AiError> {
        let mut warnings = Vec::new();
        let unsupported = |feature: &str, details: Option<String>| Warning::Unsupported {
            feature: feature.into(),
            details,
        };
        if options.frequency_penalty.is_some() {
            warnings.push(unsupported("frequencyPenalty", None));
        }
        if options.presence_penalty.is_some() {
            warnings.push(unsupported("presencePenalty", None));
        }
        if options.seed.is_some() {
            warnings.push(unsupported("seed", None));
        }
        let mut temperature = options.temperature;
        let mut top_k = options.top_k;
        let mut top_p = options.top_p;
        if let Some(t) = temperature {
            if t > 1.0 {
                warnings.push(unsupported(
                    "temperature",
                    Some(format!(
                        "{} exceeds anthropic maximum of 1.0. clamped to 1.0",
                        js_text(t)
                    )),
                ));
                temperature = Some(1.0);
            } else if t < 0.0 {
                warnings.push(unsupported(
                    "temperature",
                    Some(format!(
                        "{} is below anthropic minimum of 0. clamped to 0",
                        js_text(t)
                    )),
                ));
                temperature = Some(0.0);
            }
        }
        let json_schema = match &options.response_format {
            Some(ResponseFormat::Json { schema, .. }) => {
                if schema.is_none() {
                    warnings.push(unsupported(
                        "responseFormat",
                        Some("JSON response format requires a schema. The response format is ignored.".into()),
                    ));
                }
                schema.clone()
            }
            _ => None,
        };
        let name = self.provider_options_name();
        let schema = anthropic_language_model_options_schema();
        let provider_options = options.provider_options.as_ref();
        let canonical = parse_anthropic_options("anthropic", provider_options, &schema)?;
        let custom = if name != "anthropic" {
            parse_anthropic_options(&name, provider_options, &schema)?
        } else {
            None
        };
        let used_custom_provider_key = custom.is_some();
        let mut anthropic = canonical.unwrap_or_default();
        for (k, v) in custom.unwrap_or_default() {
            anthropic.insert(k, v);
        }
        let (max_for_model, model_structured, rejects_sampling, is_known) =
            get_model_capabilities(&self.model_id);
        if rejects_sampling {
            if temperature.is_some() {
                warnings.push(unsupported(
                    "temperature",
                    Some(format!(
                        "temperature is not supported by {} and will be ignored",
                        self.model_id
                    )),
                ));
                temperature = None;
            }
            if top_k.is_some() {
                warnings.push(unsupported(
                    "topK",
                    Some(format!(
                        "topK is not supported by {} and will be ignored",
                        self.model_id
                    )),
                ));
                top_k = None;
            }
            if top_p.is_some() {
                warnings.push(unsupported(
                    "topP",
                    Some(format!(
                        "topP is not supported by {} and will be ignored",
                        self.model_id
                    )),
                ));
                top_p = None;
            }
        }
        let is_anthropic_model = is_known || self.model_id.starts_with("claude-");
        let supports_structured_output = model_structured;
        let supports_strict_tools = model_structured;
        let mode = opt(&anthropic, "structuredOutputMode")
            .and_then(Value::as_str)
            .unwrap_or("auto");
        let use_structured_output =
            mode == "outputFormat" || (mode == "auto" && supports_structured_output);
        let json_tool_schema = json_schema.clone().filter(|_| !use_structured_output);
        let mapping = ToolNameMapping::new(options.tools.as_deref());
        let mut validator = CacheControlValidator::new();
        let send_reasoning = opt(&anthropic, "sendReasoning")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let converted = convert_to_anthropic_messages_prompt(
            &options.prompt,
            send_reasoning,
            &mut warnings,
            &mut validator,
            &mapping,
        )?;
        let mut betas = converted.betas;
        let thinking = opt(&anthropic, "thinking");
        let thinking_type = thinking
            .and_then(|t| t.get("type"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let is_thinking = matches!(thinking_type.as_deref(), Some("enabled" | "adaptive"));
        let mut thinking_budget = if thinking_type.as_deref() == Some("enabled") {
            thinking
                .and_then(|t| t.get("budgetTokens"))
                .and_then(Value::as_f64)
        } else {
            None
        };
        let thinking_display = if thinking_type.as_deref() == Some("adaptive") {
            thinking.and_then(|t| t.get("display")).cloned()
        } else {
            None
        };
        let max_tokens = options
            .max_output_tokens
            .map(|n| n as f64)
            .unwrap_or(max_for_model);

        let mut args = JsObject::new();
        args.set("model", Some(json!(self.model_id)));
        args.set("max_tokens", Some(js_number(max_tokens)));
        args.set("temperature", temperature.map(js_number));
        args.set("top_k", top_k.map(js_number));
        args.set("top_p", top_p.map(js_number));
        args.set(
            "stop_sequences",
            options.stop_sequences.as_ref().map(|s| json!(s)),
        );
        if is_thinking {
            let mut object = JsObject::new();
            object.set("type", thinking_type.clone().map(Value::String));
            if let Some(budget) = thinking_budget {
                object.set("budget_tokens", Some(js_number(budget)));
            }
            if let Some(display) = thinking_display.clone() {
                object.set("display", Some(display));
            }
            args.set("thinking", Some(object.to_value()));
        }
        let effort = opt(&anthropic, "effort").filter(|v| truthy(v)).cloned();
        let task_budget = opt(&anthropic, "taskBudget").filter(|v| truthy(v)).cloned();
        let format = json_schema.as_ref().filter(|_| use_structured_output);
        if effort.is_some() || task_budget.is_some() || format.is_some() {
            let mut config = JsObject::new();
            if let Some(effort) = &effort {
                config.set("effort", Some(effort.clone()));
            }
            if let Some(budget) = &task_budget {
                let mut object = JsObject::new();
                object.set("type", budget.get("type").cloned());
                object.set("total", budget.get("total").cloned());
                if let Some(remaining) = budget.get("remaining").filter(|v| !v.is_null()) {
                    object.set("remaining", Some(remaining.clone()));
                }
                config.set("task_budget", Some(object.to_value()));
            }
            if let Some(schema) = format {
                config.set(
                    "format",
                    Some(json!({ "type": "json_schema", "schema": sanitize_json_schema(schema) })),
                );
            }
            args.set("output_config", Some(config.to_value()));
        }
        let speed = opt(&anthropic, "speed").filter(|v| truthy(v)).cloned();
        if let Some(speed) = &speed {
            args.set("speed", Some(speed.clone()));
        }
        if let Some(geo) = opt(&anthropic, "inferenceGeo").filter(|v| truthy(v)) {
            args.set("inference_geo", Some(geo.clone()));
        }
        if let Some(cache) = opt(&anthropic, "cacheControl").filter(|v| truthy(v)) {
            args.set("cache_control", Some(cache.clone()));
        }
        if let Some(user_id) = opt(&anthropic, "metadata")
            .and_then(|m| m.get("userId"))
            .filter(|v| !v.is_null())
        {
            args.set("metadata", Some(json!({ "user_id": user_id })));
        }
        let mcp_servers = opt(&anthropic, "mcpServers")
            .and_then(Value::as_array)
            .filter(|s| !s.is_empty())
            .cloned();
        if let Some(servers) = &mcp_servers {
            let mapped = servers
                .iter()
                .map(|server| {
                    let mut object = JsObject::new();
                    object.set("type", server.get("type").cloned());
                    object.set("name", server.get("name").cloned());
                    object.set("url", server.get("url").cloned());
                    object.set(
                        "authorization_token",
                        server.get("authorizationToken").cloned(),
                    );
                    let tool_config =
                        server
                            .get("toolConfiguration")
                            .filter(|c| truthy(c))
                            .map(|c| {
                                let mut config = JsObject::new();
                                config.set("allowed_tools", c.get("allowedTools").cloned());
                                config.set("enabled", c.get("enabled").cloned());
                                config.to_value()
                            });
                    object.set("tool_configuration", tool_config);
                    object.to_value()
                })
                .collect();
            args.set("mcp_servers", Some(Value::Array(mapped)));
        }
        let container = opt(&anthropic, "container").filter(|v| truthy(v)).cloned();
        let skills = container
            .as_ref()
            .and_then(|c| c.get("skills"))
            .and_then(Value::as_array)
            .filter(|s| !s.is_empty())
            .cloned();
        if let Some(container) = &container {
            let value = match &skills {
                Some(skills) => {
                    let mapped: Vec<Value> = skills
                        .iter()
                        .map(|skill| {
                            let mut object = JsObject::new();
                            object.set("type", skill.get("type").cloned());
                            object.set("skill_id", skill.get("skillId").cloned());
                            object.set("version", skill.get("version").cloned());
                            object.to_value()
                        })
                        .collect();
                    let mut object = JsObject::new();
                    object.set("id", container.get("id").cloned());
                    object.set("skills", Some(Value::Array(mapped)));
                    Some(object.to_value())
                }
                None => container.get("id").cloned(),
            };
            args.set("container", value);
        }
        args.set("system", converted.prompt.system.clone().map(Value::Array));
        args.set(
            "messages",
            Some(Value::Array(converted.prompt.messages.clone())),
        );
        let context_management = opt(&anthropic, "contextManagement")
            .filter(|v| truthy(v))
            .cloned();
        if let Some(cm) = &context_management {
            let edits = cm.get("edits").cloned().unwrap_or(Value::Null);
            args.set(
                "context_management",
                Some(context_edits(&edits, &mut warnings)),
            );
        }
        if is_thinking {
            if thinking_type.as_deref() == Some("enabled") && thinking_budget.is_none() {
                warnings.push(Warning::Compatibility {
                    feature: "extended thinking".into(),
                    details: Some(
                        "thinking budget is required when thinking is enabled. using default budget of 1024 tokens."
                            .into(),
                    ),
                });
                args.set(
                    "thinking",
                    Some(json!({ "type": "enabled", "budget_tokens": 1024 })),
                );
                thinking_budget = Some(1024.0);
            }
            if args.get("temperature").is_some() {
                args.set("temperature", None);
                warnings.push(unsupported(
                    "temperature",
                    Some("temperature is not supported when thinking is enabled".into()),
                ));
            }
            if top_k.is_some() {
                args.set("top_k", None);
                warnings.push(unsupported(
                    "topK",
                    Some("topK is not supported when thinking is enabled".into()),
                ));
            }
            if top_p.is_some() {
                args.set("top_p", None);
                warnings.push(unsupported(
                    "topP",
                    Some("topP is not supported when thinking is enabled".into()),
                ));
            }
            args.set(
                "max_tokens",
                Some(js_number(max_tokens + thinking_budget.unwrap_or(0.0))),
            );
        } else if is_anthropic_model && top_p.is_some() && temperature.is_some() {
            warnings.push(unsupported(
                "topP",
                Some("topP is not supported when temperature is set. topP is ignored.".into()),
            ));
            args.set("top_p", None);
        }
        let current_max = args
            .get("max_tokens")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        if is_known && current_max > max_for_model {
            if options.max_output_tokens.is_some() {
                warnings.push(unsupported(
                    "maxOutputTokens",
                    Some(format!(
                        "{} (maxOutputTokens + thinkingBudget) is greater than {} {} max output tokens. The max output tokens have been limited to {}.",
                        js_text(current_max),
                        self.model_id,
                        js_text(max_for_model),
                        js_text(max_for_model)
                    )),
                ));
            }
            args.set("max_tokens", Some(js_number(max_for_model)));
        }
        let mut add = |beta: &str| {
            if !betas.iter().any(|b| b == beta) {
                betas.push(beta.to_string());
            }
        };
        if mcp_servers.is_some() {
            add("mcp-client-2025-04-04");
        }
        if let Some(cm) = &context_management {
            add("context-management-2025-06-27");
            let compact = cm.get("edits").and_then(Value::as_array).is_some_and(|e| {
                e.iter()
                    .any(|e| e.get("type").and_then(Value::as_str) == Some("compact_20260112"))
            });
            if compact {
                add("compact-2026-01-12");
            }
        }
        if skills.is_some() {
            add("code-execution-2025-08-25");
            add("skills-2025-10-02");
            add("files-api-2025-04-14");
            let has_code = options.tools.as_deref().unwrap_or(&[]).iter().any(|t| {
                matches!(t, Tool::Provider { id, .. }
                    if id == "anthropic.code_execution_20250825" || id == "anthropic.code_execution_20260120")
            });
            if !has_code {
                warnings.push(Warning::Other {
                    message: "code execution tool is required when using skills".into(),
                });
            }
        }
        if task_budget.is_some() {
            add("task-budgets-2026-03-13");
        }
        if speed.as_ref().and_then(Value::as_str) == Some("fast") {
            add("fast-mode-2026-02-01");
        }
        let default_eager = stream
            && opt(&anthropic, "toolStreaming")
                .and_then(Value::as_bool)
                .unwrap_or(true);
        let json_tool;
        let mut tools_with_json: Vec<Tool>;
        let prepared = match &json_tool_schema {
            Some(schema) => {
                json_tool = Tool::Function {
                    name: "json".into(),
                    description: Some("Respond with a JSON object.".into()),
                    input_schema: schema.clone(),
                    input_examples: None,
                    provider_options: None,
                    strict: None,
                };
                tools_with_json = options.tools.clone().unwrap_or_default();
                tools_with_json.push(json_tool);
                prepare_tools(PrepareToolsArgs {
                    tools: Some(&tools_with_json),
                    tool_choice: Some(&crate::types::ToolChoice::Required),
                    disable_parallel_tool_use: Some(true),
                    validator: &mut validator,
                    supports_structured_output: Some(false),
                    supports_strict_tools,
                    default_eager_input_streaming: default_eager,
                })?
            }
            None => prepare_tools(PrepareToolsArgs {
                tools: options.tools.as_deref(),
                tool_choice: options.tool_choice.as_ref(),
                disable_parallel_tool_use: opt(&anthropic, "disableParallelToolUse")
                    .and_then(Value::as_bool),
                validator: &mut validator,
                supports_structured_output: Some(supports_structured_output),
                supports_strict_tools,
                default_eager_input_streaming: default_eager,
            })?,
        };
        args.set("tools", prepared.tools.map(Value::Array));
        args.set("tool_choice", prepared.tool_choice);
        args.set("stream", stream.then_some(json!(true)));
        warnings.extend(prepared.tool_warnings);
        warnings.extend(validator.warnings().iter().cloned());
        let anthropic_beta: Vec<String> = opt(&anthropic, "anthropicBeta")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Ok(AnthropicArgs {
            args,
            warnings,
            betas: merge_betas(&[
                &betas,
                &prepared.betas,
                user_supplied_betas,
                &anthropic_beta,
            ]),
            uses_json_response_tool: json_tool_schema.is_some(),
            tool_name_mapping: mapping,
            provider_options_name: name,
            used_custom_provider_key,
        })
    }

    /// `getHeaders({ betas, headers })`.
    fn headers(
        &self,
        betas: &[String],
        headers: Option<&HeaderList>,
    ) -> Result<HeaderList, AiError> {
        let config = (self.config.headers)()?;
        let beta: HeaderList = if betas.is_empty() {
            Vec::new()
        } else {
            vec![("anthropic-beta".into(), Some(betas.join(",")))]
        };
        Ok(combine_headers(&[Some(&config), headers, Some(&beta)]))
    }

    fn url(&self) -> String {
        format!("{}/messages", self.config.base_url)
    }

    fn post<T>(
        &self,
        headers: HeaderList,
        body: &Value,
        success: impl FnOnce(HandlerInput, &CancelToken) -> Result<T, AiError>,
        cancel: &CancelToken,
    ) -> Result<T, AiError> {
        let structure = anthropic_error_structure();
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

    fn provider_metadata(
        anthropic: Value,
        name: &str,
        used_custom_provider_key: bool,
    ) -> ProviderMetadata {
        let mut metadata = Map::new();
        metadata.insert("anthropic".into(), anthropic.clone());
        if used_custom_provider_key && name != "anthropic" {
            metadata.insert(name.to_string(), anthropic);
        }
        metadata
    }
}

/// The parts of a provider-executed web search result: the tool result and one source per hit.
pub(crate) fn web_search_result_parts(
    part: &Value,
    mapping: &ToolNameMapping,
    generate_id: &IdGenerator,
) -> (ToolResult, Vec<Source>) {
    let tool_call_id = part
        .get("tool_use_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let tool_name = mapping.to_custom_tool_name("web_search");
    let content = part.get("content").cloned().unwrap_or(Value::Null);
    let Some(results) = content.as_array() else {
        return (
            ToolResult {
                tool_call_id,
                tool_name,
                result: json!({
                    "type": "web_search_tool_result_error",
                    "errorCode": content.get("error_code"),
                }),
                is_error: Some(true),
                dynamic: None,
                provider_metadata: None,
            },
            Vec::new(),
        );
    };
    let page_age = |r: &Value| {
        r.get("page_age")
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or(Value::Null)
    };
    let mapped = results
        .iter()
        .map(|r| {
            json!({
                "url": r.get("url"),
                "title": r.get("title"),
                "pageAge": page_age(r),
                "encryptedContent": r.get("encrypted_content"),
                "type": r.get("type"),
            })
        })
        .collect();
    let sources = results
        .iter()
        .map(|r| {
            let mut meta = Map::new();
            meta.insert("anthropic".into(), json!({ "pageAge": page_age(r) }));
            Source::Url {
                id: generate_id(),
                url: r
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .into(),
                title: r.get("title").and_then(Value::as_str).map(str::to_string),
                provider_metadata: Some(meta),
            }
        })
        .collect();
    (
        ToolResult {
            tool_call_id,
            tool_name,
            result: Value::Array(mapped),
            is_error: None,
            dynamic: None,
            provider_metadata: None,
        },
        sources,
    )
}

/// The `caller` metadata of a tool use block (`{ type, toolId }`).
pub(crate) fn caller_metadata(part: &Value) -> Option<ProviderMetadata> {
    let caller = part.get("caller").filter(|c| !c.is_null())?;
    let mut info = Map::new();
    info.insert(
        "type".into(),
        caller.get("type").cloned().unwrap_or(Value::Null),
    );
    if let Some(tool_id) = caller.get("tool_id") {
        info.insert("toolId".into(), tool_id.clone());
    }
    let mut meta = Map::new();
    meta.insert("anthropic".into(), json!({ "caller": Value::Object(info) }));
    Some(meta)
}

impl LanguageModel for AnthropicMessagesLanguageModel {
    fn provider(&self) -> &str {
        &self.config.provider
    }

    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn supported_urls(&self) -> SupportedUrls {
        self.config.supported_urls.clone()
    }

    fn do_generate(
        &self,
        options: CallOptions,
        cancel: &CancelToken,
    ) -> Result<GenerateResult, AiError> {
        let user_betas = self.betas_from_headers(options.headers.as_ref())?;
        let AnthropicArgs {
            args,
            warnings,
            betas,
            uses_json_response_tool,
            tool_name_mapping: mapping,
            provider_options_name,
            used_custom_provider_key,
        } = self.get_args(&options, false, &user_betas)?;
        let documents = extract_citation_documents(&options.prompt);
        let body = args.to_value();
        let mark_dynamic = has_web_tool_20260209_without_code_execution(body.get("tools"));
        let headers = self.headers(&betas, options.headers.as_ref())?;
        let schema = anthropic_messages_response_schema();
        let response = self.post(
            headers,
            &body,
            |input, cancel| json_response_handler(&schema, input, cancel),
            cancel,
        )?;
        let value = &response.value;
        let ids = self.id_generator();
        let mut content = Vec::new();
        let mut is_json_response_from_tool = false;
        let empty = Vec::new();
        for part in value
            .get("content")
            .and_then(Value::as_array)
            .unwrap_or(&empty)
        {
            let text_of = |key: &str| {
                part.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            let meta_of = |inner: Value| {
                let mut meta = Map::new();
                meta.insert("anthropic".into(), inner);
                Some(meta)
            };
            match part.get("type").and_then(Value::as_str).unwrap_or_default() {
                "text" => {
                    if !uses_json_response_tool {
                        content.push(Content::Text {
                            text: text_of("text"),
                            provider_metadata: None,
                        });
                        for citation in part
                            .get("citations")
                            .and_then(Value::as_array)
                            .unwrap_or(&empty)
                        {
                            if let Some(source) = create_citation_source(citation, &documents, &ids)
                            {
                                content.push(Content::Source(source));
                            }
                        }
                    }
                }
                "thinking" => content.push(Content::Reasoning {
                    text: text_of("thinking"),
                    provider_metadata: meta_of(json!({ "signature": part.get("signature") })),
                }),
                "redacted_thinking" => content.push(Content::Reasoning {
                    text: String::new(),
                    provider_metadata: meta_of(json!({ "redactedData": part.get("data") })),
                }),
                "compaction" => content.push(Content::Text {
                    text: text_of("content"),
                    provider_metadata: meta_of(json!({ "type": "compaction" })),
                }),
                "tool_use" => {
                    let input = part.get("input").cloned().unwrap_or(Value::Null);
                    if uses_json_response_tool
                        && part.get("name").and_then(Value::as_str) == Some("json")
                    {
                        is_json_response_from_tool = true;
                        content.push(Content::Text {
                            text: zc_json::stringify::to_string(&input),
                            provider_metadata: None,
                        });
                    } else {
                        content.push(Content::ToolCall(ToolCall {
                            tool_call_id: text_of("id"),
                            tool_name: text_of("name"),
                            input: zc_json::stringify::to_string(&input),
                            provider_executed: None,
                            dynamic: None,
                            provider_metadata: caller_metadata(part),
                        }));
                    }
                }
                "server_tool_use" => {
                    let name = text_of("name");
                    let input = part.get("input").cloned().unwrap_or(Value::Null);
                    let call = |tool_name: String, input: Value, dynamic: bool| {
                        Content::ToolCall(ToolCall {
                            tool_call_id: text_of("id"),
                            tool_name,
                            input: zc_json::stringify::to_string(&input),
                            provider_executed: Some(true),
                            dynamic: dynamic.then_some(true),
                            provider_metadata: None,
                        })
                    };
                    match name.as_str() {
                        "text_editor_code_execution" | "bash_code_execution" => {
                            let mut object = Map::new();
                            object.insert("type".into(), json!(name));
                            if let Some(map) = input.as_object() {
                                for (k, v) in map {
                                    object.insert(k.clone(), v.clone());
                                }
                            }
                            content.push(call(
                                mapping.to_custom_tool_name("code_execution"),
                                Value::Object(object),
                                mark_dynamic,
                            ));
                        }
                        "web_search" | "code_execution" | "web_fetch" => {
                            let wrapped = match input.as_object() {
                                Some(map)
                                    if name == "code_execution"
                                        && map.contains_key("code")
                                        && !map.contains_key("type") =>
                                {
                                    let mut object = Map::new();
                                    object.insert("type".into(), json!("programmatic-tool-call"));
                                    for (k, v) in map {
                                        object.insert(k.clone(), v.clone());
                                    }
                                    Value::Object(object)
                                }
                                _ => input.clone(),
                            };
                            content.push(call(
                                mapping.to_custom_tool_name(&name),
                                wrapped,
                                mark_dynamic && name == "code_execution",
                            ));
                        }
                        "tool_search_tool_regex" | "tool_search_tool_bm25" | "advisor" => {
                            content.push(call(mapping.to_custom_tool_name(&name), input, false));
                        }
                        _ => {}
                    }
                }
                "web_search_tool_result" => {
                    let (result, sources) = web_search_result_parts(part, &mapping, &ids);
                    content.push(Content::ToolResult(result));
                    content.extend(sources.into_iter().map(Content::Source));
                }
                _ => {}
            }
        }
        let stop_reason = value.get("stop_reason").and_then(Value::as_str);
        let usage = value.get("usage").cloned().unwrap_or(Value::Null);
        let anthropic = json!({
            "usage": usage,
            "cacheCreationInputTokens": usage
                .get("cache_creation_input_tokens")
                .cloned()
                .unwrap_or(Value::Null),
            "stopSequence": value.get("stop_sequence").cloned().unwrap_or(Value::Null),
            "iterations": map_iterations(usage.get("iterations")),
            "container": map_container(value.get("container"), true),
            "contextManagement": map_context_management(value.get("context_management")),
        });
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        Ok(GenerateResult {
            content,
            finish_reason: FinishReason {
                unified: map_anthropic_stop_reason(stop_reason, is_json_response_from_tool),
                raw: stop_reason.map(str::to_string),
            },
            usage: convert_anthropic_messages_usage(&usage, None),
            provider_metadata: Some(Self::provider_metadata(
                anthropic,
                &provider_options_name,
                used_custom_provider_key,
            )),
            request: RequestInfo { body: Some(body) },
            response: GenerateResponseInfo {
                metadata: ResponseMetadata {
                    id: text("id"),
                    timestamp: None,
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
        let user_betas = self.betas_from_headers(options.headers.as_ref())?;
        let AnthropicArgs {
            args,
            warnings,
            betas,
            uses_json_response_tool,
            tool_name_mapping,
            provider_options_name,
            used_custom_provider_key,
        } = self.get_args(&options, true, &user_betas)?;
        let documents = extract_citation_documents(&options.prompt);
        let body = args.to_value();
        let mark_dynamic = has_web_tool_20260209_without_code_execution(body.get("tools"));
        let headers = self.headers(&betas, options.headers.as_ref())?;
        let schema = anthropic_messages_chunk_schema();
        let (response_headers, events) = self.post(
            headers,
            &body,
            |input, _| {
                Ok((
                    input.response.header_record(),
                    JsonEventStream::new(input.response.body, schema),
                ))
            },
            cancel,
        )?;
        let mut stream = AnthropicMessagesStream::new(
            events,
            AnthropicStreamConfig {
                warnings,
                include_raw: options.include_raw_chunks.unwrap_or(false),
                uses_json_response_tool,
                mapping: tool_name_mapping,
                mark_code_execution_dynamic: mark_dynamic,
                citation_documents: documents,
                generate_id: self.id_generator(),
                provider_options_name,
                used_custom_provider_key,
            },
        );
        let mut taken = Vec::new();
        taken.extend(stream.next(cancel)?);
        let mut first = stream.next(cancel)?;
        if let Some(StreamPart::Raw { .. }) = &first {
            taken.extend(first.take());
            first = stream.next(cancel)?;
        }
        if let Some(StreamPart::Error { error }) = &first {
            return Err(first_chunk_error(
                error,
                &self.url(),
                &body,
                &response_headers,
            ));
        }
        taken.extend(first);
        stream.unshift(taken);
        Ok(StreamResult {
            stream: Box::new(stream),
            request: RequestInfo { body: Some(body) },
            response: StreamResponseInfo {
                headers: Some(response_headers),
            },
        })
    }
}

/// The `APICallError` of an `error` part that arrives first.
fn first_chunk_error(
    error: &AiError,
    url: &str,
    body: &Value,
    headers: &[(String, String)],
) -> AiError {
    let (message, kind, response_body) = match error {
        AiError::Value(value) => (
            value
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            value
                .get("type")
                .and_then(Value::as_str)
                .map(str::to_string),
            zc_json::stringify::to_string(value),
        ),
        other => (other.message(), None, "{}".to_string()),
    };
    let overloaded = kind.as_deref() == Some("overloaded_error");
    let mut api = ApiCallError::new(message, url, body.clone());
    api.status_code = Some(if overloaded { 529 } else { 500 });
    api.response_headers = Some(headers.to_vec());
    api.response_body = Some(response_body);
    api.is_retryable = overloaded;
    api.into_error()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_reasons_map_like_the_sdk() {
        let cases = [
            (Some("end_turn"), false, "stop"),
            (Some("pause_turn"), false, "stop"),
            (Some("stop_sequence"), false, "stop"),
            (Some("refusal"), false, "content-filter"),
            (Some("tool_use"), false, "tool-calls"),
            (Some("tool_use"), true, "stop"),
            (Some("max_tokens"), false, "length"),
            (Some("model_context_window_exceeded"), false, "length"),
            (Some("compaction"), false, "other"),
            (None, false, "other"),
        ];
        for (raw, json_tool, unified) in cases {
            assert_eq!(map_anthropic_stop_reason(raw, json_tool).as_str(), unified);
        }
    }

    #[test]
    fn usage_sums_executor_iterations() {
        let usage = json!({
            "input_tokens": 1, "output_tokens": 1, "cache_read_input_tokens": 4,
            "iterations": [
                {"type": "message", "input_tokens": 10, "output_tokens": 3},
                {"type": "advisor_message", "model": "m", "input_tokens": 99, "output_tokens": 99},
                {"type": "compaction", "input_tokens": 5, "output_tokens": 2},
            ]
        });
        let converted = convert_anthropic_messages_usage(&usage, None);
        assert_eq!(converted.input_tokens.total, Some(19));
        assert_eq!(converted.input_tokens.no_cache, Some(15));
        assert_eq!(converted.output_tokens.total, Some(5));
    }

    #[test]
    fn sanitize_keeps_supported_keys_and_describes_constraints() {
        let schema = json!({
            "type": "object", "description": "d",
            "properties": { "a": { "type": "integer", "minimum": 1, "exclusiveMaximum": 9 },
                            "u": { "oneOf": [ { "type": "string", "format": "uri" } ] } },
            "required": ["a"], "minProperties": 1
        });
        assert_eq!(
            zc_json::stringify::to_string(&sanitize_json_schema(&schema)),
            r#"{"description":"d\nmin properties: 1.","type":"object","properties":{"a":{"type":"integer","description":"minimum: 1; exclusive maximum: 9."},"u":{"anyOf":[{"type":"string","format":"uri"}]}},"additionalProperties":false,"required":["a"]}"#
        );
    }
}
