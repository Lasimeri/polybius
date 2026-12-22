//! The stream transform of `AnthropicMessagesLanguageModel.doStream` (`@ai-sdk/anthropic`
//! 3.0.81): Anthropic server-sent events become `LanguageModelV3StreamPart`s.
//!
//! Part sequence, as in the SDK: `stream-start`; `raw` per event when asked; an event that fails
//! to parse or validate is an `error` part (the finish reason is unchanged); `ping` produces
//! nothing; `message_start` sets the input usage and yields `response-metadata` (and the
//! complete tool calls of pre-filled content); content blocks open with `text-start` /
//! `reasoning-start` / `tool-input-start` keyed by the block index (tool calls by their id),
//! their deltas stream, `content_block_stop` closes them (a tool call ends with
//! `tool-input-end` and `tool-call`); provider-executed web search results are a `tool-result`
//! and one `source` per hit; `message_delta` sets the output usage and the finish reason;
//! `message_stop` yields `finish`; an Anthropic `error` event is an `error` part carrying the
//! event's `error` object.
//!
//! Content blocks of tools ZCodium never registers (code execution, web fetch, tool search,
//! advisor, MCP) are not ported: the chunk schema does not list them (see `anthropic_messages.rs`).

use std::collections::{BTreeMap, VecDeque};

use serde_json::{Map, Value, json};
use zc_rt::CancelToken;

use crate::anthropic_messages::{
    CitationDocument, caller_metadata, convert_anthropic_messages_usage, create_citation_source,
    map_anthropic_stop_reason, map_container, map_context_management, map_iterations,
    web_search_result_parts,
};
use crate::anthropic_tools::ToolNameMapping;
use crate::error::AiError;
use crate::http::{JsonEventStream, ParseResult};
use crate::types::{
    FinishReason, LanguageModelStream, ResponseMetadata, StreamPart, ToolCall, UnifiedFinishReason,
    Warning,
};
use crate::util::IdGenerator;

/// What the stream needs from `getArgs` and the call.
pub struct AnthropicStreamConfig {
    /// The warnings of `stream-start`.
    pub warnings: Vec<Warning>,
    /// Emit `raw` parts.
    pub include_raw: bool,
    /// Whether the `json` tool carries the structured output.
    pub uses_json_response_tool: bool,
    /// The provider tool names.
    pub mapping: ToolNameMapping,
    /// Mark code execution calls dynamic (`hasWebTool20260209WithoutCodeExecution`).
    pub mark_code_execution_dynamic: bool,
    /// The documents citations may point to.
    pub citation_documents: Vec<CitationDocument>,
    /// The id generator of source parts.
    pub generate_id: IdGenerator,
    /// `providerOptionsName`.
    pub provider_options_name: String,
    /// Whether options were given under the custom provider name.
    pub used_custom_provider_key: bool,
}

enum Block {
    Text,
    Reasoning,
    ToolCall {
        id: String,
        name: String,
        input: String,
        provider_executed: Option<bool>,
        dynamic: bool,
        first_delta: bool,
        provider_tool_name: Option<String>,
        caller: Option<crate::types::ProviderMetadata>,
    },
}

/// The parts of one `doStream` call.
pub struct AnthropicMessagesStream {
    events: JsonEventStream,
    config: AnthropicStreamConfig,
    queue: VecDeque<StreamPart>,
    started: bool,
    finish_reason: FinishReason,
    usage: Map<String, Value>,
    raw_usage: Option<Map<String, Value>>,
    cache_creation_input_tokens: Value,
    stop_sequence: Value,
    container: Value,
    context_management: Value,
    is_json_response_from_tool: bool,
    block_type: Option<String>,
    blocks: BTreeMap<String, Block>,
    done: bool,
}

fn index_key(value: &Value) -> String {
    match value.get("index") {
        Some(Value::Number(n)) => zc_json::stringify::to_string(&Value::Number(n.clone())),
        _ => "undefined".into(),
    }
}

fn meta(inner: Value) -> Option<crate::types::ProviderMetadata> {
    let mut map = Map::new();
    map.insert("anthropic".into(), inner);
    Some(map)
}

impl AnthropicMessagesStream {
    /// A stream over the parsed events of `events`.
    pub fn new(events: JsonEventStream, config: AnthropicStreamConfig) -> Self {
        let mut usage = Map::new();
        usage.insert("input_tokens".into(), json!(0));
        usage.insert("output_tokens".into(), json!(0));
        usage.insert("cache_creation_input_tokens".into(), json!(0));
        usage.insert("cache_read_input_tokens".into(), json!(0));
        usage.insert("iterations".into(), Value::Null);
        AnthropicMessagesStream {
            events,
            config,
            queue: VecDeque::new(),
            started: false,
            finish_reason: FinishReason {
                unified: UnifiedFinishReason::Other,
                raw: None,
            },
            usage,
            raw_usage: None,
            cache_creation_input_tokens: Value::Null,
            stop_sequence: Value::Null,
            container: Value::Null,
            context_management: Value::Null,
            is_json_response_from_tool: false,
            block_type: None,
            blocks: BTreeMap::new(),
            done: false,
        }
    }

    /// Puts parts already taken back in front (the first-chunk check of `doStream` reads ahead).
    pub fn unshift(&mut self, parts: Vec<StreamPart>) {
        for part in parts.into_iter().rev() {
            self.queue.push_front(part);
        }
    }

    fn push(&mut self, part: StreamPart) {
        self.queue.push_back(part);
    }

    fn stop_reason(&self, reason: Option<&str>) -> FinishReason {
        FinishReason {
            unified: map_anthropic_stop_reason(reason, self.is_json_response_from_tool),
            raw: reason.map(str::to_string),
        }
    }

    fn content_block_start(&mut self, value: &Value) {
        let index = index_key(value);
        let part = value.get("content_block").cloned().unwrap_or(Value::Null);
        let kind = part
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let text_of = |key: &str| {
            part.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        self.block_type = Some(kind.clone());
        match kind.as_str() {
            "text" => {
                if self.config.uses_json_response_tool {
                    return;
                }
                self.blocks.insert(index.clone(), Block::Text);
                self.push(StreamPart::TextStart {
                    id: index,
                    provider_metadata: None,
                });
            }
            "thinking" => {
                self.blocks.insert(index.clone(), Block::Reasoning);
                self.push(StreamPart::ReasoningStart {
                    id: index,
                    provider_metadata: None,
                });
            }
            "redacted_thinking" => {
                self.blocks.insert(index.clone(), Block::Reasoning);
                self.push(StreamPart::ReasoningStart {
                    id: index,
                    provider_metadata: meta(json!({ "redactedData": part.get("data") })),
                });
            }
            "compaction" => {
                self.blocks.insert(index.clone(), Block::Text);
                self.push(StreamPart::TextStart {
                    id: index,
                    provider_metadata: meta(json!({ "type": "compaction" })),
                });
            }
            "tool_use" => {
                let name = text_of("name");
                if self.config.uses_json_response_tool && name == "json" {
                    self.is_json_response_from_tool = true;
                    self.blocks.insert(index.clone(), Block::Text);
                    self.push(StreamPart::TextStart {
                        id: index,
                        provider_metadata: None,
                    });
                    return;
                }
                let input = part
                    .get("input")
                    .filter(|i| i.as_object().is_some_and(|m| !m.is_empty()));
                let initial = input.map(zc_json::stringify::to_string).unwrap_or_default();
                let id = text_of("id");
                self.blocks.insert(
                    index,
                    Block::ToolCall {
                        id: id.clone(),
                        name: name.clone(),
                        first_delta: initial.is_empty(),
                        input: initial,
                        provider_executed: None,
                        dynamic: false,
                        provider_tool_name: None,
                        caller: caller_metadata(&part),
                    },
                );
                self.push(StreamPart::ToolInputStart {
                    id,
                    tool_name: name,
                    provider_metadata: None,
                    provider_executed: None,
                    dynamic: None,
                    title: None,
                });
            }
            "server_tool_use" => {
                let name = text_of("name");
                let id = text_of("id");
                let (provider_tool_name, input) = match name.as_str() {
                    "web_fetch"
                    | "web_search"
                    | "code_execution"
                    | "text_editor_code_execution"
                    | "bash_code_execution" => {
                        let provider = if name == "text_editor_code_execution"
                            || name == "bash_code_execution"
                        {
                            "code_execution".to_string()
                        } else {
                            name.clone()
                        };
                        let input = part
                            .get("input")
                            .filter(|i| i.as_object().is_some_and(|m| !m.is_empty()))
                            .map(zc_json::stringify::to_string)
                            .unwrap_or_default();
                        (provider, input)
                    }
                    "tool_search_tool_regex" | "tool_search_tool_bm25" => {
                        (name.clone(), String::new())
                    }
                    "advisor" => (name.clone(), "{}".to_string()),
                    _ => return,
                };
                let custom = self.config.mapping.to_custom_tool_name(&provider_tool_name);
                let dynamic = self.config.mark_code_execution_dynamic
                    && provider_tool_name == "code_execution";
                self.blocks.insert(
                    index,
                    Block::ToolCall {
                        id: id.clone(),
                        name: custom.clone(),
                        input,
                        provider_executed: Some(true),
                        dynamic,
                        first_delta: true,
                        provider_tool_name: Some(provider_tool_name),
                        caller: None,
                    },
                );
                self.push(StreamPart::ToolInputStart {
                    id,
                    tool_name: custom,
                    provider_metadata: None,
                    provider_executed: Some(true),
                    dynamic: dynamic.then_some(true),
                    title: None,
                });
            }
            "web_search_tool_result" => {
                let (result, sources) =
                    web_search_result_parts(&part, &self.config.mapping, &self.config.generate_id);
                self.push(StreamPart::ToolResult(result));
                for source in sources {
                    self.push(StreamPart::Source(source));
                }
            }
            _ => {}
        }
    }

    fn content_block_stop(&mut self, value: &Value) {
        let index = index_key(value);
        if let Some(block) = self.blocks.remove(&index) {
            match block {
                Block::Text => self.push(StreamPart::TextEnd {
                    id: index,
                    provider_metadata: None,
                }),
                Block::Reasoning => self.push(StreamPart::ReasoningEnd {
                    id: index,
                    provider_metadata: None,
                }),
                Block::ToolCall {
                    id,
                    name,
                    input,
                    provider_executed,
                    dynamic,
                    provider_tool_name,
                    caller,
                    ..
                } => {
                    if !(self.config.uses_json_response_tool && name == "json") {
                        self.push(StreamPart::ToolInputEnd {
                            id: id.clone(),
                            provider_metadata: None,
                        });
                        let mut final_input = if input.is_empty() {
                            "{}".to_string()
                        } else {
                            input
                        };
                        if provider_tool_name.as_deref() == Some("code_execution")
                            && let Ok(Value::Object(parsed)) =
                                serde_json::from_str::<Value>(&final_input)
                            && parsed.contains_key("code")
                            && !parsed.contains_key("type")
                        {
                            let mut wrapped = Map::new();
                            wrapped.insert("type".into(), json!("programmatic-tool-call"));
                            for (k, v) in parsed {
                                wrapped.insert(k, v);
                            }
                            final_input = zc_json::stringify::to_string(&Value::Object(wrapped));
                        }
                        self.push(StreamPart::ToolCall(ToolCall {
                            tool_call_id: id,
                            tool_name: name,
                            input: final_input,
                            provider_executed,
                            dynamic: dynamic.then_some(true),
                            provider_metadata: caller,
                        }));
                    }
                }
            }
        }
        self.block_type = None;
    }

    fn content_block_delta(&mut self, value: &Value) {
        let index = index_key(value);
        let delta = value.get("delta").cloned().unwrap_or(Value::Null);
        let text_of = |key: &str| {
            delta
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        match delta
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "text_delta" => {
                if self.config.uses_json_response_tool {
                    return;
                }
                self.push(StreamPart::TextDelta {
                    id: index,
                    delta: text_of("text"),
                    provider_metadata: None,
                });
            }
            "thinking_delta" => self.push(StreamPart::ReasoningDelta {
                id: index,
                delta: text_of("thinking"),
                provider_metadata: None,
            }),
            "signature_delta" => {
                if self.block_type.as_deref() == Some("thinking") {
                    self.push(StreamPart::ReasoningDelta {
                        id: index,
                        delta: String::new(),
                        provider_metadata: meta(json!({ "signature": text_of("signature") })),
                    });
                }
            }
            "compaction_delta" => {
                if let Some(content) = delta.get("content").and_then(Value::as_str) {
                    self.push(StreamPart::TextDelta {
                        id: index,
                        delta: content.to_string(),
                        provider_metadata: None,
                    });
                }
            }
            "input_json_delta" => {
                let mut piece = text_of("partial_json");
                if piece.is_empty() {
                    return;
                }
                if self.is_json_response_from_tool {
                    if matches!(self.blocks.get(&index), Some(Block::Text)) {
                        self.push(StreamPart::TextDelta {
                            id: index,
                            delta: piece,
                            provider_metadata: None,
                        });
                    }
                    return;
                }
                let Some(Block::ToolCall {
                    id,
                    input,
                    first_delta,
                    provider_tool_name,
                    ..
                }) = self.blocks.get_mut(&index)
                else {
                    return;
                };
                if *first_delta && provider_tool_name.as_deref() == Some("code_execution") {
                    let rest: String = piece.chars().skip(1).collect();
                    piece = format!("{{\"type\": \"programmatic-tool-call\",{rest}");
                }
                input.push_str(&piece);
                *first_delta = false;
                let id = id.clone();
                self.push(StreamPart::ToolInputDelta {
                    id,
                    delta: piece,
                    provider_metadata: None,
                });
            }
            "citations_delta" => {
                let citation = delta.get("citation").cloned().unwrap_or(Value::Null);
                if let Some(source) = create_citation_source(
                    &citation,
                    &self.config.citation_documents,
                    &self.config.generate_id,
                ) {
                    self.push(StreamPart::Source(source));
                }
            }
            _ => {}
        }
    }

    fn message_start(&mut self, value: &Value) {
        let message = value.get("message").cloned().unwrap_or(Value::Null);
        let usage = message.get("usage").cloned().unwrap_or(Value::Null);
        let field = |key: &str| usage.get(key).filter(|v| !v.is_null()).cloned();
        self.usage.insert(
            "input_tokens".into(),
            usage.get("input_tokens").cloned().unwrap_or(Value::Null),
        );
        self.usage.insert(
            "cache_read_input_tokens".into(),
            field("cache_read_input_tokens").unwrap_or(json!(0)),
        );
        self.usage.insert(
            "cache_creation_input_tokens".into(),
            field("cache_creation_input_tokens").unwrap_or(json!(0)),
        );
        self.raw_usage = usage.as_object().cloned();
        self.cache_creation_input_tokens =
            field("cache_creation_input_tokens").unwrap_or(Value::Null);
        if let Some(container) = message.get("container").filter(|c| !c.is_null()) {
            self.container = map_container(Some(container), false);
        }
        if let Some(reason) = message.get("stop_reason").and_then(Value::as_str) {
            self.finish_reason = self.stop_reason(Some(reason));
        }
        let text = |key: &str| message.get(key).and_then(Value::as_str).map(str::to_string);
        self.push(StreamPart::ResponseMetadata(ResponseMetadata {
            id: text("id"),
            timestamp: None,
            model_id: text("model"),
        }));
        let content = message
            .get("content")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for part in content {
            if part.get("type").and_then(Value::as_str) != Some("tool_use") {
                continue;
            }
            let id = part
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let name = part
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let input = zc_json::stringify::to_string(
                part.get("input")
                    .filter(|i| !i.is_null())
                    .unwrap_or(&json!({})),
            );
            self.push(StreamPart::ToolInputStart {
                id: id.clone(),
                tool_name: name.clone(),
                provider_metadata: None,
                provider_executed: None,
                dynamic: None,
                title: None,
            });
            self.push(StreamPart::ToolInputDelta {
                id: id.clone(),
                delta: input.clone(),
                provider_metadata: None,
            });
            self.push(StreamPart::ToolInputEnd {
                id: id.clone(),
                provider_metadata: None,
            });
            self.push(StreamPart::ToolCall(ToolCall {
                tool_call_id: id,
                tool_name: name,
                input,
                provider_executed: None,
                dynamic: None,
                provider_metadata: caller_metadata(&part),
            }));
        }
    }

    fn message_delta(&mut self, value: &Value) {
        let usage = value.get("usage").cloned().unwrap_or(Value::Null);
        let field = |key: &str| usage.get(key).filter(|v| !v.is_null()).cloned();
        if let Some(input) = field("input_tokens") {
            self.usage.insert("input_tokens".into(), input);
        }
        self.usage.insert(
            "output_tokens".into(),
            usage.get("output_tokens").cloned().unwrap_or(Value::Null),
        );
        if let Some(read) = field("cache_read_input_tokens") {
            self.usage.insert("cache_read_input_tokens".into(), read);
        }
        if let Some(write) = field("cache_creation_input_tokens") {
            self.usage
                .insert("cache_creation_input_tokens".into(), write.clone());
            self.cache_creation_input_tokens = write;
        }
        if let Some(iterations) = field("iterations") {
            self.usage.insert("iterations".into(), iterations);
        }
        let delta = value.get("delta").cloned().unwrap_or(Value::Null);
        self.finish_reason = self.stop_reason(delta.get("stop_reason").and_then(Value::as_str));
        self.stop_sequence = delta
            .get("stop_sequence")
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or(Value::Null);
        self.container = map_container(delta.get("container"), true);
        if let Some(cm) = value
            .get("context_management")
            .filter(|v| crate::anthropic_tools::truthy(v))
        {
            self.context_management = map_context_management(Some(cm));
        }
        let mut raw = self.raw_usage.take().unwrap_or_default();
        if let Some(map) = usage.as_object() {
            for (k, v) in map {
                raw.insert(k.clone(), v.clone());
            }
        }
        self.raw_usage = Some(raw);
    }

    fn message_stop(&mut self) {
        let raw_usage = self.raw_usage.clone().map(Value::Object);
        let anthropic = json!({
            "usage": raw_usage.clone().unwrap_or(Value::Null),
            "cacheCreationInputTokens": self.cache_creation_input_tokens,
            "stopSequence": self.stop_sequence,
            "iterations": map_iterations(self.usage.get("iterations")),
            "container": self.container,
            "contextManagement": self.context_management,
        });
        let mut metadata = Map::new();
        metadata.insert("anthropic".into(), anthropic.clone());
        if self.config.used_custom_provider_key && self.config.provider_options_name != "anthropic"
        {
            metadata.insert(self.config.provider_options_name.clone(), anthropic);
        }
        let usage = convert_anthropic_messages_usage(
            &Value::Object(self.usage.clone()),
            raw_usage.as_ref(),
        );
        self.push(StreamPart::Finish {
            usage,
            finish_reason: self.finish_reason.clone(),
            provider_metadata: Some(metadata),
        });
    }

    fn transform(&mut self, chunk: ParseResult) {
        if self.config.include_raw {
            let raw_value = match &chunk {
                ParseResult::Success { raw_value, .. } => Some(raw_value.clone()),
                ParseResult::Failure { raw_value, .. } => raw_value.clone(),
            };
            self.push(StreamPart::Raw { raw_value });
        }
        let value = match chunk {
            ParseResult::Failure { error, .. } => {
                self.push(StreamPart::Error { error });
                return;
            }
            ParseResult::Success { value, .. } => value,
        };
        match value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "content_block_start" => self.content_block_start(&value),
            "content_block_stop" => self.content_block_stop(&value),
            "content_block_delta" => self.content_block_delta(&value),
            "message_start" => self.message_start(&value),
            "message_delta" => self.message_delta(&value),
            "message_stop" => self.message_stop(),
            "error" => self.push(StreamPart::Error {
                error: AiError::Value(value.get("error").cloned().unwrap_or(Value::Null)),
            }),
            _ => {}
        }
    }
}

impl LanguageModelStream for AnthropicMessagesStream {
    fn next(&mut self, cancel: &CancelToken) -> Result<Option<StreamPart>, AiError> {
        if !self.started {
            self.started = true;
            return Ok(Some(StreamPart::StreamStart {
                warnings: std::mem::take(&mut self.config.warnings),
            }));
        }
        loop {
            if let Some(part) = self.queue.pop_front() {
                return Ok(Some(part));
            }
            if self.done {
                return Ok(None);
            }
            match self.events.next(cancel)? {
                Some(chunk) => self.transform(chunk),
                None => self.done = true,
            }
        }
    }
}
