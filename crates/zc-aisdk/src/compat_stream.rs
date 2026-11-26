//! The stream transform of `OpenAICompatibleChatLanguageModel.doStream` (`@ai-sdk/openai-compatible`
//! 2.0.60) and its chunk schema: chat completion chunks become `LanguageModelV3StreamPart`s.
//!
//! Part sequence, as in the SDK: `stream-start`; `raw` per chunk when asked; a failed chunk
//! (JSON or schema) is an `error` part and sets the finish reason to `error`; an error chunk
//! (`{ error: { message } }`) is an `error` part carrying the message string; the first valid
//! chunk yields `response-metadata`; reasoning (`reasoning_content` or `reasoning`) opens
//! `reasoning-0`, text closes it and opens `txt-0`; tool call deltas are assembled per `index`
//! (a delta whose `function.name` has not arrived yet is buffered) and stream `tool-input-start`
//! / `tool-input-delta`; at the end: `reasoning-end`, `text-end`, then per tool call
//! `tool-input-end` and `tool-call`, then `finish` with the usage of the last usage chunk.
//!
//! Differences: a JavaScript `TransformStream` that throws (`InvalidResponseDataError` for a tool
//! call without id or name) discards parts still queued in the stream pipeline; here every part
//! produced before the failure is delivered, then the error. Tool call indexes that are not
//! non-negative integers are treated like a missing index.

use std::collections::{BTreeMap, VecDeque};

use serde_json::{Map, Value, json};
use zc_rt::CancelToken;
use zc_schema::schema::{Schema, array, enum_, loose_object, number, object, string, union};

use crate::compat_chat::{
    compat_extra_content_schema, compat_response_metadata, compat_token_usage_schema,
    convert_openai_compatible_chat_usage, map_openai_compatible_finish_reason, prediction_metadata,
};
use crate::compat_prompt::js_truthy;
use crate::error::AiError;
use crate::http::{ErrorStructure, JsonEventStream, ParseResult};
use crate::types::{
    FinishReason, LanguageModelStream, StreamPart, ToolCall, UnifiedFinishReason, Warning,
};
use crate::util::generate_id;

/// `createOpenAICompatibleChatChunkSchema(errorSchema)`: the chunk or the provider's error.
pub fn compat_chat_chunk_schema(structure: &ErrorStructure) -> Schema {
    let base = loose_object([
        ("id", string().nullish()),
        ("created", number().nullish()),
        ("model", string().nullish()),
        (
            "choices",
            array(object([
                (
                    "delta",
                    object([
                        ("role", enum_(&["assistant", ""]).nullish()),
                        ("content", string().nullish()),
                        ("reasoning_content", string().nullish()),
                        ("reasoning", string().nullish()),
                        (
                            "tool_calls",
                            array(object([
                                ("index", number().nullish()),
                                ("id", string().nullish()),
                                (
                                    "function",
                                    object([
                                        ("name", string().nullish()),
                                        ("arguments", string().nullish()),
                                    ]),
                                ),
                                ("extra_content", compat_extra_content_schema()),
                            ]))
                            .nullish(),
                        ),
                    ])
                    .nullish(),
                ),
                ("finish_reason", string().nullish()),
            ])),
        ),
        ("usage", compat_token_usage_schema()),
    ]);
    union(vec![base, structure.error_schema.clone()])
}

struct PendingToolCall {
    id: Option<String>,
    buffered_arguments: String,
    thought_signature: Option<Value>,
}

struct ToolCallState {
    id: String,
    name: String,
    arguments: String,
    thought_signature: Option<Value>,
}

fn non_null<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|v| !v.is_null())
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    non_null(value, key).and_then(Value::as_str)
}

fn signature_of(delta: &Value) -> Option<Value> {
    delta
        .get("extra_content")
        .and_then(|e| non_null(e, "google"))
        .and_then(|g| non_null(g, "thought_signature"))
        .cloned()
}

/// The parts of one `doStream` call.
pub struct CompatChatStream {
    events: JsonEventStream,
    queue: VecDeque<StreamPart>,
    warnings: Option<Vec<Warning>>,
    metadata_key: String,
    include_raw: bool,
    finish_reason: FinishReason,
    usage: Option<Value>,
    is_first_chunk: bool,
    active_reasoning: bool,
    active_text: bool,
    tool_calls: BTreeMap<u64, ToolCallState>,
    pending: Vec<(u64, PendingToolCall)>,
    failed: Option<AiError>,
    done: bool,
}

impl CompatChatStream {
    /// A stream over the parsed chunks of `events`.
    pub fn new(
        events: JsonEventStream,
        warnings: Vec<Warning>,
        metadata_key: String,
        include_raw: bool,
    ) -> Self {
        CompatChatStream {
            events,
            queue: VecDeque::new(),
            warnings: Some(warnings),
            metadata_key,
            include_raw,
            finish_reason: FinishReason {
                unified: UnifiedFinishReason::Other,
                raw: None,
            },
            usage: None,
            is_first_chunk: true,
            active_reasoning: false,
            active_text: false,
            tool_calls: BTreeMap::new(),
            pending: Vec::new(),
            failed: None,
            done: false,
        }
    }

    fn tool_calls_len(&self) -> u64 {
        self.tool_calls
            .keys()
            .next_back()
            .map_or(0, |last| last + 1)
    }

    fn close_reasoning(&mut self) {
        if self.active_reasoning {
            self.queue.push_back(StreamPart::ReasoningEnd {
                id: "reasoning-0".into(),
                provider_metadata: None,
            });
            self.active_reasoning = false;
        }
    }

    fn transform(&mut self, chunk: ParseResult) -> Result<(), AiError> {
        if self.include_raw {
            let raw_value = match &chunk {
                ParseResult::Success { raw_value, .. } => Some(raw_value.clone()),
                ParseResult::Failure { raw_value, .. } => raw_value.clone(),
            };
            self.queue.push_back(StreamPart::Raw { raw_value });
        }
        let value = match chunk {
            ParseResult::Failure { error, .. } => {
                self.finish_reason = FinishReason {
                    unified: UnifiedFinishReason::Error,
                    raw: None,
                };
                self.queue.push_back(StreamPart::Error { error });
                return Ok(());
            }
            ParseResult::Success { value, .. } => value,
        };
        if let Some(error) = value.get("error") {
            self.finish_reason = FinishReason {
                unified: UnifiedFinishReason::Error,
                raw: None,
            };
            let message = error.get("message").cloned().unwrap_or(Value::Null);
            self.queue.push_back(StreamPart::Error {
                error: AiError::Value(message),
            });
            return Ok(());
        }
        if self.is_first_chunk {
            self.is_first_chunk = false;
            self.queue
                .push_back(StreamPart::ResponseMetadata(compat_response_metadata(
                    &value,
                )));
        }
        if let Some(usage) = non_null(&value, "usage") {
            self.usage = Some(usage.clone());
        }
        let choice = value.get("choices").and_then(|c| c.get(0));
        if let Some(raw) = choice.and_then(|c| text_of(c, "finish_reason")) {
            self.finish_reason = FinishReason {
                unified: map_openai_compatible_finish_reason(Some(raw)),
                raw: Some(raw.to_string()),
            };
        }
        let Some(delta) = choice.and_then(|c| non_null(c, "delta")) else {
            return Ok(());
        };
        let reasoning = non_null(delta, "reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty());
        if let Some(reasoning) = reasoning {
            if !self.active_reasoning {
                self.queue.push_back(StreamPart::ReasoningStart {
                    id: "reasoning-0".into(),
                    provider_metadata: None,
                });
                self.active_reasoning = true;
            }
            self.queue.push_back(StreamPart::ReasoningDelta {
                id: "reasoning-0".into(),
                delta: reasoning.to_string(),
                provider_metadata: None,
            });
        }
        if let Some(content) = text_of(delta, "content").filter(|t| !t.is_empty()) {
            self.close_reasoning();
            if !self.active_text {
                self.queue.push_back(StreamPart::TextStart {
                    id: "txt-0".into(),
                    provider_metadata: None,
                });
                self.active_text = true;
            }
            self.queue.push_back(StreamPart::TextDelta {
                id: "txt-0".into(),
                delta: content.to_string(),
                provider_metadata: None,
            });
        }
        if let Some(Value::Array(deltas)) = non_null(delta, "tool_calls") {
            self.close_reasoning();
            for tool_delta in deltas {
                self.tool_call_delta(tool_delta)?;
            }
        }
        Ok(())
    }

    fn tool_call_delta(&mut self, delta: &Value) -> Result<(), AiError> {
        let explicit_index = non_null(delta, "index").and_then(Value::as_u64);
        let index = explicit_index.unwrap_or_else(|| self.tool_calls_len());
        let function = delta.get("function").cloned().unwrap_or(Value::Null);
        let arguments_delta = text_of(&function, "arguments");
        if !self.tool_calls.contains_key(&index) {
            if explicit_index.is_some() {
                let position = match self.pending.iter().position(|(i, _)| *i == index) {
                    Some(position) => {
                        let pending = &mut self.pending[position].1;
                        if pending.id.is_none() {
                            pending.id = text_of(delta, "id").map(str::to_string);
                        }
                        if pending.thought_signature.is_none() {
                            pending.thought_signature = signature_of(delta);
                        }
                        position
                    }
                    None => {
                        self.pending.push((
                            index,
                            PendingToolCall {
                                id: text_of(delta, "id").map(str::to_string),
                                buffered_arguments: String::new(),
                                thought_signature: signature_of(delta),
                            },
                        ));
                        self.pending.len() - 1
                    }
                };
                if let Some(arguments) = arguments_delta {
                    self.pending[position]
                        .1
                        .buffered_arguments
                        .push_str(arguments);
                }
                let Some(name) = text_of(&function, "name") else {
                    return Ok(());
                };
                let (_, pending) = self.pending.remove(position);
                let Some(id) = pending.id else {
                    return Err(AiError::InvalidResponseData {
                        data: delta.clone(),
                        message: "Expected 'id' to be a string.".into(),
                    });
                };
                self.queue.push_back(StreamPart::ToolInputStart {
                    id: id.clone(),
                    tool_name: name.to_string(),
                    provider_metadata: None,
                    provider_executed: None,
                    dynamic: None,
                    title: None,
                });
                self.tool_calls.insert(
                    index,
                    ToolCallState {
                        id,
                        name: name.to_string(),
                        arguments: pending.buffered_arguments,
                        thought_signature: pending.thought_signature,
                    },
                );
            } else {
                let Some(id) = text_of(delta, "id") else {
                    return Err(AiError::InvalidResponseData {
                        data: delta.clone(),
                        message: "Expected 'id' to be a string.".into(),
                    });
                };
                let Some(name) = text_of(&function, "name") else {
                    return Err(AiError::InvalidResponseData {
                        data: delta.clone(),
                        message: "Expected 'function.name' to be a string.".into(),
                    });
                };
                self.queue.push_back(StreamPart::ToolInputStart {
                    id: id.to_string(),
                    tool_name: name.to_string(),
                    provider_metadata: None,
                    provider_executed: None,
                    dynamic: None,
                    title: None,
                });
                self.tool_calls.insert(
                    index,
                    ToolCallState {
                        id: id.to_string(),
                        name: name.to_string(),
                        arguments: arguments_delta.unwrap_or_default().to_string(),
                        thought_signature: signature_of(delta),
                    },
                );
            }
            let call = &self.tool_calls[&index];
            if !call.arguments.is_empty() {
                self.queue.push_back(StreamPart::ToolInputDelta {
                    id: call.id.clone(),
                    delta: call.arguments.clone(),
                    provider_metadata: None,
                });
            }
            return Ok(());
        }
        let call = self.tool_calls.get_mut(&index).expect("checked above");
        if let Some(arguments) = arguments_delta {
            call.arguments.push_str(arguments);
        }
        self.queue.push_back(StreamPart::ToolInputDelta {
            id: call.id.clone(),
            delta: arguments_delta.unwrap_or_default().to_string(),
            provider_metadata: None,
        });
        Ok(())
    }

    fn flush(&mut self) -> Result<(), AiError> {
        if self.active_reasoning {
            self.queue.push_back(StreamPart::ReasoningEnd {
                id: "reasoning-0".into(),
                provider_metadata: None,
            });
        }
        if self.active_text {
            self.queue.push_back(StreamPart::TextEnd {
                id: "txt-0".into(),
                provider_metadata: None,
            });
        }
        if let Some((index, pending)) = self.pending.first() {
            return Err(AiError::InvalidResponseData {
                data: json!({
                    "index": index,
                    "id": pending.id,
                    "function": { "arguments": pending.buffered_arguments },
                }),
                message: "Expected 'function.name' to be a string.".into(),
            });
        }
        let calls = std::mem::take(&mut self.tool_calls);
        for call in calls.into_values() {
            self.queue.push_back(StreamPart::ToolInputEnd {
                id: call.id.clone(),
                provider_metadata: None,
            });
            let provider_metadata = call.thought_signature.filter(js_truthy).map(|signature| {
                let mut meta = Map::new();
                meta.insert(
                    self.metadata_key.clone(),
                    json!({ "thoughtSignature": signature }),
                );
                meta
            });
            let tool_call_id = if call.id.is_empty() {
                generate_id()
            } else {
                call.id
            };
            self.queue.push_back(StreamPart::ToolCall(ToolCall {
                tool_call_id,
                tool_name: call.name,
                input: call.arguments,
                provider_executed: None,
                dynamic: None,
                provider_metadata,
            }));
        }
        self.queue.push_back(StreamPart::Finish {
            usage: convert_openai_compatible_chat_usage(self.usage.as_ref()),
            finish_reason: self.finish_reason.clone(),
            provider_metadata: Some(prediction_metadata(&self.metadata_key, self.usage.as_ref())),
        });
        Ok(())
    }
}

impl LanguageModelStream for CompatChatStream {
    fn next(&mut self, cancel: &CancelToken) -> Result<Option<StreamPart>, AiError> {
        loop {
            if let Some(warnings) = self.warnings.take() {
                return Ok(Some(StreamPart::StreamStart { warnings }));
            }
            if let Some(part) = self.queue.pop_front() {
                return Ok(Some(part));
            }
            if let Some(error) = self.failed.take() {
                self.done = true;
                return Err(error);
            }
            if self.done {
                return Ok(None);
            }
            match self.events.next(cancel) {
                Ok(Some(chunk)) => {
                    if let Err(error) = self.transform(chunk) {
                        self.failed = Some(error);
                    }
                }
                Ok(None) => {
                    if let Err(error) = self.flush() {
                        self.failed = Some(error);
                    } else {
                        self.done = true;
                    }
                }
                Err(error) => {
                    self.done = true;
                    return Err(error);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat_provider::default_openai_compatible_error_structure;
    use crate::fetch::BytesBody;

    fn parts(body: &str) -> (Vec<String>, Option<String>) {
        let events = JsonEventStream::new(
            Box::new(BytesBody::chunked(body.as_bytes().to_vec(), 5)),
            compat_chat_chunk_schema(&default_openai_compatible_error_structure()),
        );
        let mut stream = CompatChatStream::new(events, Vec::new(), "p".into(), false);
        let cancel = CancelToken::new();
        let mut out = Vec::new();
        loop {
            match stream.next(&cancel) {
                Ok(Some(part)) => out.push(zc_json::stringify::to_string(&part.to_json())),
                Ok(None) => return (out, None),
                Err(error) => return (out, Some(error.message())),
            }
        }
    }

    #[test]
    fn text_then_finish() {
        let (out, error) = parts(concat!(
            "data: {\"id\":\"a\",\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        ));
        assert_eq!(error, None);
        assert_eq!(
            out,
            vec![
                r#"{"type":"stream-start","warnings":[]}"#,
                r#"{"type":"response-metadata","id":"a"}"#,
                r#"{"type":"text-start","id":"txt-0"}"#,
                r#"{"type":"text-delta","id":"txt-0","delta":"hi"}"#,
                r#"{"type":"text-end","id":"txt-0"}"#,
                r#"{"type":"finish","finishReason":{"unified":"stop","raw":"stop"},"usage":{"inputTokens":{},"outputTokens":{}},"providerMetadata":{"p":{}}}"#,
            ]
        );
    }

    #[test]
    fn tool_call_without_id_fails_the_stream() {
        let (out, error) = parts(
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"function\":{\"name\":\"t\"}}]}}]}\n\n",
        );
        assert_eq!(error.as_deref(), Some("Expected 'id' to be a string."));
        assert_eq!(out.len(), 2);
    }
}
