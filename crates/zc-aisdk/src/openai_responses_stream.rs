//! The stream transform of `OpenAIResponsesLanguageModel.doStream` (`@ai-sdk/openai` 3.0.65):
//! Responses API events become `LanguageModelV3StreamPart`s.
//!
//! Part sequence, as in the SDK: `stream-start`; `raw` per event when asked; an event that fails
//! to parse is an `error` part and sets the finish reason to `error`; `response.created` yields
//! `response-metadata`; a message item opens `text-start` (id = item id) and closes with
//! `text-end`; a reasoning item opens `reasoning-start` `<item>:0`, further summary parts open
//! `<item>:<n>` (with `store`, a finished summary part ends at once; without it, it ends when the
//! next part starts or the item is done); a function call streams `tool-input-start` /
//! `tool-input-delta` and ends with `tool-input-end` and `tool-call`; annotations yield `source`
//! parts; `response.completed` / `response.incomplete` / `response.failed` set the finish
//! reason and usage; an `error` event is an `error` part carrying the event; `finish` comes when
//! the body ends (the SDK's `flush`).
//!
//! Events of items ZCodium never requests (web search, file search, code interpreter, image
//! generation, MCP, computer use, shell, apply-patch, custom tools) are not ported: the chunk
//! schema's fallback turns them into an ignored `unknown_chunk` (see `openai_responses.rs`).

use std::collections::{BTreeMap, HashMap, VecDeque};

use serde_json::{Map, Value, json};
use zc_rt::CancelToken;

use crate::error::AiError;
use crate::http::{JsonEventStream, ParseResult};
use crate::openai_responses::{
    annotation_source, convert_openai_responses_usage, map_openai_response_finish_reason,
};
use crate::types::{
    FinishReason, LanguageModelStream, ProviderMetadata, ResponseMetadata, StreamPart, ToolCall,
    UnifiedFinishReason, Warning,
};

/// What the stream needs from `getArgs`.
pub struct ResponsesStreamConfig {
    /// The warnings of `stream-start`.
    pub warnings: Vec<Warning>,
    /// Emit `raw` parts.
    pub include_raw: bool,
    /// `store` was given as `true` (an absent option is falsy here).
    pub store: bool,
    /// `openai` (or `azure`).
    pub provider_options_name: String,
    /// Whether logprobs were requested.
    pub logprobs_requested: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SummaryStatus {
    Active,
    CanConclude,
    Concluded,
}

struct ActiveReasoning {
    encrypted_content: Option<Value>,
    summary_parts: BTreeMap<u64, SummaryStatus>,
}

/// The parts of one `doStream` call.
pub struct OpenAIResponsesStream {
    events: JsonEventStream,
    config: ResponsesStreamConfig,
    queue: VecDeque<StreamPart>,
    started: bool,
    done: bool,
    finish_reason: FinishReason,
    usage: Option<Value>,
    logprobs: Vec<Value>,
    response_id: Value,
    ongoing_tool_calls: HashMap<String, String>,
    ongoing_annotations: Vec<Value>,
    active_message_phase: Option<Value>,
    has_function_call: bool,
    active_reasoning: HashMap<String, ActiveReasoning>,
    service_tier: Option<Value>,
}

fn key_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::Number(n)) => zc_json::stringify::to_string(&Value::Number(n.clone())),
        _ => "undefined".into(),
    }
}

impl OpenAIResponsesStream {
    /// A stream over the parsed events of `events`.
    pub fn new(events: JsonEventStream, config: ResponsesStreamConfig) -> Self {
        OpenAIResponsesStream {
            events,
            config,
            queue: VecDeque::new(),
            started: false,
            done: false,
            finish_reason: FinishReason {
                unified: UnifiedFinishReason::Other,
                raw: None,
            },
            usage: None,
            logprobs: Vec::new(),
            response_id: Value::Null,
            ongoing_tool_calls: HashMap::new(),
            ongoing_annotations: Vec::new(),
            active_message_phase: None,
            has_function_call: false,
            active_reasoning: HashMap::new(),
            service_tier: None,
        }
    }

    fn meta(&self, inner: Value) -> Option<ProviderMetadata> {
        let mut map = Map::new();
        map.insert(self.config.provider_options_name.clone(), inner);
        Some(map)
    }

    fn push(&mut self, part: StreamPart) {
        self.queue.push_back(part);
    }

    fn item_added(&mut self, value: &Value) {
        let item = value.get("item").cloned().unwrap_or(Value::Null);
        let text = |key: &str| {
            item.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        match item.get("type").and_then(Value::as_str).unwrap_or_default() {
            "function_call" => {
                self.ongoing_tool_calls
                    .insert(key_of(value.get("output_index")), text("call_id"));
                self.push(StreamPart::ToolInputStart {
                    id: text("call_id"),
                    tool_name: text("name"),
                    provider_metadata: None,
                    provider_executed: None,
                    dynamic: None,
                    title: None,
                });
            }
            "message" => {
                self.ongoing_annotations.clear();
                let phase = item.get("phase").filter(|p| !p.is_null()).cloned();
                self.active_message_phase = phase.clone();
                let mut inner = Map::new();
                inner.insert("itemId".into(), json!(text("id")));
                if let Some(phase) = phase {
                    inner.insert("phase".into(), phase);
                }
                let provider_metadata = self.meta(Value::Object(inner));
                self.push(StreamPart::TextStart {
                    id: text("id"),
                    provider_metadata,
                });
            }
            "reasoning" => {
                let id = text("id");
                let encrypted = item
                    .get("encrypted_content")
                    .filter(|v| !v.is_null())
                    .cloned();
                let mut parts = BTreeMap::new();
                parts.insert(0, SummaryStatus::Active);
                self.active_reasoning.insert(
                    id.clone(),
                    ActiveReasoning {
                        encrypted_content: encrypted.clone(),
                        summary_parts: parts,
                    },
                );
                let provider_metadata = self.meta(json!({
                    "itemId": id,
                    "reasoningEncryptedContent": encrypted.unwrap_or(Value::Null),
                }));
                self.push(StreamPart::ReasoningStart {
                    id: format!("{id}:0"),
                    provider_metadata,
                });
            }
            _ => {}
        }
    }

    fn item_done(&mut self, value: &Value) {
        let item = value.get("item").cloned().unwrap_or(Value::Null);
        let text = |key: &str| {
            item.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        match item.get("type").and_then(Value::as_str).unwrap_or_default() {
            "message" => {
                let phase = item
                    .get("phase")
                    .filter(|p| !p.is_null())
                    .cloned()
                    .or_else(|| self.active_message_phase.clone());
                self.active_message_phase = None;
                let mut inner = Map::new();
                inner.insert("itemId".into(), json!(text("id")));
                if let Some(phase) = phase {
                    inner.insert("phase".into(), phase);
                }
                if !self.ongoing_annotations.is_empty() {
                    inner.insert(
                        "annotations".into(),
                        Value::Array(self.ongoing_annotations.clone()),
                    );
                }
                let provider_metadata = self.meta(Value::Object(inner));
                self.push(StreamPart::TextEnd {
                    id: text("id"),
                    provider_metadata,
                });
            }
            "function_call" => {
                self.ongoing_tool_calls
                    .remove(&key_of(value.get("output_index")));
                self.has_function_call = true;
                let namespace = item.get("namespace").filter(|n| !n.is_null()).cloned();
                let end_meta = namespace
                    .clone()
                    .and_then(|n| self.meta(json!({ "namespace": n })));
                self.push(StreamPart::ToolInputEnd {
                    id: text("call_id"),
                    provider_metadata: end_meta,
                });
                let mut inner = Map::new();
                inner.insert("itemId".into(), json!(text("id")));
                if let Some(namespace) = namespace {
                    inner.insert("namespace".into(), namespace);
                }
                let provider_metadata = self.meta(Value::Object(inner));
                self.push(StreamPart::ToolCall(ToolCall {
                    tool_call_id: text("call_id"),
                    tool_name: text("name"),
                    input: text("arguments"),
                    provider_executed: None,
                    dynamic: None,
                    provider_metadata,
                }));
            }
            "reasoning" => {
                let id = text("id");
                let encrypted = item
                    .get("encrypted_content")
                    .filter(|v| !v.is_null())
                    .cloned()
                    .unwrap_or(Value::Null);
                if let Some(active) = self.active_reasoning.remove(&id) {
                    for (index, status) in &active.summary_parts {
                        if matches!(status, SummaryStatus::Active | SummaryStatus::CanConclude) {
                            let provider_metadata = self.meta(json!({
                                "itemId": id,
                                "reasoningEncryptedContent": encrypted,
                            }));
                            self.push(StreamPart::ReasoningEnd {
                                id: format!("{id}:{index}"),
                                provider_metadata,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn summary_index(value: &Value) -> u64 {
        value
            .get("summary_index")
            .and_then(Value::as_u64)
            .unwrap_or(0)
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
                self.finish_reason = FinishReason {
                    unified: UnifiedFinishReason::Error,
                    raw: None,
                };
                self.push(StreamPart::Error { error });
                return;
            }
            ParseResult::Success { value, .. } => value,
        };
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        match value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "response.output_item.added" => self.item_added(&value),
            "response.output_item.done" => self.item_done(&value),
            "response.function_call_arguments.delta" => {
                if let Some(id) = self
                    .ongoing_tool_calls
                    .get(&key_of(value.get("output_index")))
                {
                    let id = id.clone();
                    self.push(StreamPart::ToolInputDelta {
                        id,
                        delta: text("delta"),
                        provider_metadata: None,
                    });
                }
            }
            "response.created" => {
                let response = value.get("response").cloned().unwrap_or(Value::Null);
                self.response_id = response.get("id").cloned().unwrap_or(Value::Null);
                self.push(StreamPart::ResponseMetadata(ResponseMetadata {
                    id: response
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    timestamp: response
                        .get("created_at")
                        .and_then(Value::as_f64)
                        .map(|s| (s * 1000.0) as i64),
                    model_id: response
                        .get("model")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                }));
            }
            "response.output_text.delta" => {
                self.push(StreamPart::TextDelta {
                    id: text("item_id"),
                    delta: text("delta"),
                    provider_metadata: None,
                });
                if self.config.logprobs_requested
                    && let Some(lp) = value
                        .get("logprobs")
                        .filter(|l| crate::anthropic_tools::truthy(l))
                {
                    self.logprobs.push(lp.clone());
                }
            }
            "response.reasoning_summary_part.added" => {
                let index = Self::summary_index(&value);
                let item_id = text("item_id");
                if index > 0 {
                    let mut ends = Vec::new();
                    let mut encrypted = Value::Null;
                    if let Some(active) = self.active_reasoning.get_mut(&item_id) {
                        active.summary_parts.insert(index, SummaryStatus::Active);
                        for (i, status) in active.summary_parts.iter_mut() {
                            if *status == SummaryStatus::CanConclude {
                                ends.push(*i);
                                *status = SummaryStatus::Concluded;
                            }
                        }
                        encrypted = active.encrypted_content.clone().unwrap_or(Value::Null);
                    }
                    for i in ends {
                        let provider_metadata = self.meta(json!({ "itemId": item_id }));
                        self.push(StreamPart::ReasoningEnd {
                            id: format!("{item_id}:{i}"),
                            provider_metadata,
                        });
                    }
                    let provider_metadata = self.meta(json!({
                        "itemId": item_id,
                        "reasoningEncryptedContent": encrypted,
                    }));
                    self.push(StreamPart::ReasoningStart {
                        id: format!("{item_id}:{index}"),
                        provider_metadata,
                    });
                }
            }
            "response.reasoning_summary_text.delta" => {
                let item_id = text("item_id");
                let provider_metadata = self.meta(json!({ "itemId": item_id }));
                self.push(StreamPart::ReasoningDelta {
                    id: format!("{item_id}:{}", Self::summary_index(&value)),
                    delta: text("delta"),
                    provider_metadata,
                });
            }
            "response.reasoning_summary_part.done" => {
                let item_id = text("item_id");
                let index = Self::summary_index(&value);
                if self.config.store {
                    let provider_metadata = self.meta(json!({ "itemId": item_id }));
                    self.push(StreamPart::ReasoningEnd {
                        id: format!("{item_id}:{index}"),
                        provider_metadata,
                    });
                    if let Some(active) = self.active_reasoning.get_mut(&item_id) {
                        active.summary_parts.insert(index, SummaryStatus::Concluded);
                    }
                } else if let Some(active) = self.active_reasoning.get_mut(&item_id) {
                    active
                        .summary_parts
                        .insert(index, SummaryStatus::CanConclude);
                }
            }
            "response.completed" | "response.incomplete" => {
                let response = value.get("response").cloned().unwrap_or(Value::Null);
                let reason = response
                    .get("incomplete_details")
                    .and_then(|d| d.get("reason"))
                    .and_then(Value::as_str);
                self.finish_reason = FinishReason {
                    unified: map_openai_response_finish_reason(reason, self.has_function_call),
                    raw: reason.map(str::to_string),
                };
                self.usage = response.get("usage").cloned();
                if let Some(tier) = response.get("service_tier").filter(|t| t.is_string()) {
                    self.service_tier = Some(tier.clone());
                }
            }
            "response.failed" => {
                let response = value.get("response").cloned().unwrap_or(Value::Null);
                let reason = response
                    .get("incomplete_details")
                    .and_then(|d| d.get("reason"))
                    .and_then(Value::as_str);
                self.finish_reason = FinishReason {
                    unified: match reason.filter(|r| !r.is_empty()) {
                        Some(r) => {
                            map_openai_response_finish_reason(Some(r), self.has_function_call)
                        }
                        None => UnifiedFinishReason::Error,
                    },
                    raw: Some(reason.unwrap_or("error").to_string()),
                };
                self.usage = response.get("usage").filter(|u| !u.is_null()).cloned();
            }
            "response.output_text.annotation.added" => {
                let annotation = value.get("annotation").cloned().unwrap_or(Value::Null);
                self.ongoing_annotations.push(annotation.clone());
                if let Some(source) =
                    annotation_source(&annotation, &self.config.provider_options_name)
                {
                    self.push(StreamPart::Source(source));
                }
            }
            "error" => self.push(StreamPart::Error {
                error: AiError::Value(value.clone()),
            }),
            _ => {}
        }
    }

    fn flush(&mut self) {
        let mut inner = Map::new();
        inner.insert("responseId".into(), self.response_id.clone());
        if !self.logprobs.is_empty() {
            inner.insert("logprobs".into(), Value::Array(self.logprobs.clone()));
        }
        if let Some(tier) = &self.service_tier {
            inner.insert("serviceTier".into(), tier.clone());
        }
        let provider_metadata = self.meta(Value::Object(inner));
        self.push(StreamPart::Finish {
            usage: convert_openai_responses_usage(self.usage.as_ref()),
            finish_reason: self.finish_reason.clone(),
            provider_metadata,
        });
    }
}

impl LanguageModelStream for OpenAIResponsesStream {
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
                None => {
                    self.done = true;
                    self.flush();
                }
            }
        }
    }
}
