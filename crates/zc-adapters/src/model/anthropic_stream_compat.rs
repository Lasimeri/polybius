//! Port of `apps/zcode-cli/packages/adapters/src/model/anthropic-stream-compat.ts` (378 lines):
//! a `fetch` wrapper for Anthropic-compatible services. On the request it restores two wire
//! shapes the AI SDK merges away; on the response it filters the SSE stream (bare
//! `tool_result` blocks dropped, a thinking signature sent at block start repeated as a
//! `signature_delta`) and strips unsigned thinking blocks from JSON bodies.
//!
//! Differences from the TypeScript: the `TransformStream` is a [`ResponseBody`] that decodes,
//! splits and re-encodes as the AI SDK reads; `response.clone().text()` is a full read of the
//! body, and an unchanged JSON response goes on with the bytes read.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_aisdk::error::AiError;
use zc_aisdk::fetch::{BytesBody, Fetch, FetchRequest, FetchResponse, ResponseBody, SharedFetch};
use zc_rt::CancelToken;

use super::model_execution::Utf8StreamDecoder;

/// The SSE frame separators (`/\r\n\r\n|\n\n|\r\r/`), in the alternation's order.
const SSE_FRAME_SEPARATORS: [&str; 3] = ["\r\n\r\n", "\n\n", "\r\r"];

struct AnthropicCompatFetch {
    base_fetch: SharedFetch,
}

impl Fetch for AnthropicCompatFetch {
    fn fetch(&self, request: FetchRequest, cancel: &CancelToken) -> Result<FetchResponse, AiError> {
        let response = self
            .base_fetch
            .fetch(apply_anthropic_request_body_compatibility(request), cancel)?;
        rewrite_anthropic_json_thinking_response(filter_anthropic_stream(response), cancel)
    }
}

/// `createAnthropicCompatFetch`.
pub fn create_anthropic_compat_fetch(base_fetch: SharedFetch) -> SharedFetch {
    Arc::new(AnthropicCompatFetch { base_fetch })
}

/// `createAnthropicStreamCompatFetch` (the same function).
pub fn create_anthropic_stream_compat_fetch(base_fetch: SharedFetch) -> SharedFetch {
    create_anthropic_compat_fetch(base_fetch)
}

fn apply_anthropic_request_body_compatibility(request: FetchRequest) -> FetchRequest {
    let Some(text) = request.body.as_deref() else {
        return request;
    };
    let Some(body) = safe_parse_record(text) else {
        return request;
    };
    let restored_selector_body = restore_memory_selector_message_boundaries(&body);
    let restored_system_body = restore_mid_conversation_system_string_content(
        restored_selector_body.as_ref().unwrap_or(&body),
    );
    let restored = match (restored_system_body, restored_selector_body) {
        (Some(body), _) | (None, Some(body)) => body,
        (None, None) => return request,
    };
    FetchRequest {
        body: Some(zc_json::stringify::to_string(&Value::Object(restored))),
        ..request
    }
}

/// `restoreMemorySelectorMessageBoundaries`; `None` is the body unchanged.
fn restore_memory_selector_message_boundaries(
    body: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    let messages = body.get("messages").and_then(Value::as_array)?;
    let first_message = messages.first().and_then(Value::as_object)?;
    let content = first_message.get("content").and_then(Value::as_array)?;
    if !is_memory_selector_output(body.get("output_config"))
        || first_message.get("role").and_then(Value::as_str) != Some("user")
        || content.len() != 2
        || !has_text_prefix(&content[0], "Available memories:\n")
        || !has_text_prefix(&content[1], "Select memories relevant to:\n")
    {
        return None;
    }
    // The AI SDK merges consecutive user messages before sending; the memory selector's
    // provider-visible baseline needs the manifest and the current query as two messages.
    let mut first = first_message.clone();
    first.insert("content".into(), json!([content[0].clone()]));
    let mut restored = vec![
        Value::Object(first),
        json!({ "role": "user", "content": [content[1].clone()] }),
    ];
    restored.extend(messages[1..].iter().cloned());
    let mut next = body.clone();
    next.insert("messages".into(), Value::Array(restored));
    Some(next)
}

/// `restoreMidConversationSystemStringContent`; `None` is the body unchanged.
fn restore_mid_conversation_system_string_content(
    body: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    let messages = body.get("messages").and_then(Value::as_array)?;
    let mut changed = false;
    let messages: Vec<Value> = messages
        .iter()
        .map(|value| {
            let Some(message) = value
                .as_object()
                .filter(|m| m.get("role").and_then(Value::as_str) == Some("system"))
            else {
                return value.clone();
            };
            let Some(text) = single_plain_text_block(message.get("content")) else {
                return value.clone();
            };
            changed = true;
            let mut next = message.clone();
            next.insert("content".into(), json!(text));
            Value::Object(next)
        })
        .collect();
    // The final messages[] keeps string content; the AI SDK expands the same plain text into a
    // one-block array. Only that wire shape is restored: the top-level system[], blocks with
    // cache_control and other roles stay as they are.
    if !changed {
        return None;
    }
    let mut next = body.clone();
    next.insert("messages".into(), Value::Array(messages));
    Some(next)
}

fn single_plain_text_block(value: Option<&Value>) -> Option<&str> {
    let blocks = value?.as_array().filter(|b| b.len() == 1)?;
    let block = blocks[0].as_object()?;
    if block.get("type").and_then(Value::as_str) != Some("text") {
        return None;
    }
    let text = block.get("text").and_then(Value::as_str)?;
    if block.keys().any(|key| key != "type" && key != "text") {
        return None;
    }
    Some(text)
}

fn is_memory_selector_output(value: Option<&Value>) -> bool {
    let format = value
        .and_then(Value::as_object)
        .and_then(|config| config.get("format"))
        .and_then(Value::as_object);
    let required = format
        .and_then(|f| f.get("schema"))
        .and_then(Value::as_object)
        .and_then(|schema| schema.get("required"))
        .and_then(Value::as_array);
    format.and_then(|f| f.get("type")).and_then(Value::as_str) == Some("json_schema")
        && required.is_some_and(|r| r.contains(&json!("selected_memories")))
}

fn has_text_prefix(value: &Value, prefix: &str) -> bool {
    value.as_object().is_some_and(|block| {
        block.get("type").and_then(Value::as_str) == Some("text")
            && block
                .get("text")
                .and_then(Value::as_str)
                .is_some_and(|text| text.starts_with(prefix))
    })
}

fn content_type(response: &FetchResponse) -> String {
    response
        .headers
        .get("content-type")
        .map(str::to_lowercase)
        .unwrap_or_default()
}

/// `filterAnthropicStream`.
fn filter_anthropic_stream(mut response: FetchResponse) -> FetchResponse {
    if !content_type(&response).contains("event-stream") {
        return response;
    }
    response.headers.remove("content-length");
    response.headers.remove("content-encoding");
    let inner = std::mem::replace(&mut response.body, Box::new(BytesBody::new(Vec::new())));
    response.body = Box::new(AnthropicStreamCompatBody {
        inner,
        decoder: Utf8StreamDecoder::default(),
        state: AnthropicStreamCompatState::default(),
        pending: String::new(),
        out: Vec::new(),
        position: 0,
        finished: false,
    });
    response
}

/// `rewriteAnthropicJsonThinkingResponse`.
fn rewrite_anthropic_json_thinking_response(
    mut response: FetchResponse,
    cancel: &CancelToken,
) -> Result<FetchResponse, AiError> {
    let content_type = content_type(&response);
    if !(content_type.contains("application/json") || content_type.contains("+json")) {
        return Ok(response);
    }
    let bytes = response.read_all(usize::MAX, cancel)?;
    let sanitized = safe_parse_record(&String::from_utf8_lossy(&bytes))
        .and_then(|parsed| sanitize_json_thinking_blocks(&parsed));
    match sanitized {
        Some(value) => {
            response.headers.remove("content-length");
            response.headers.remove("content-encoding");
            response.body = Box::new(BytesBody::new(
                zc_json::stringify::to_string(&Value::Object(value)).into_bytes(),
            ));
        }
        None => response.body = Box::new(BytesBody::new(bytes)),
    }
    Ok(response)
}

/// `sanitizeJsonThinkingBlocks`; `None` is "not changed".
fn sanitize_json_thinking_blocks(value: &Map<String, Value>) -> Option<Map<String, Value>> {
    let content = value.get("content").and_then(Value::as_array)?;
    let kept: Vec<Value> = content
        .iter()
        .filter(|block| !is_unsigned_thinking_block(block))
        .cloned()
        .collect();
    if kept.len() == content.len() {
        return None;
    }
    let mut next = value.clone();
    next.insert("content".into(), Value::Array(kept));
    Some(next)
}

fn is_unsigned_thinking_block(value: &Value) -> bool {
    let Some(block) = value
        .as_object()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("thinking"))
    else {
        return false;
    };
    // Some Anthropic-compatible services return unsigned thinking blocks in non-streaming JSON.
    // The AI SDK checks the signature against the native schema and rejects the whole response;
    // the uncheckable thinking blocks are dropped so text, usage and stop_reason still parse.
    !block.get("signature").is_some_and(Value::is_string)
        && !block.get("redactedData").is_some_and(Value::is_string)
}

#[derive(Default)]
struct AnthropicStreamCompatState {
    pending_thinking_signatures: HashMap<String, String>,
    suppressed_indexes: HashSet<String>,
}

/// `createAnthropicStreamCompatTransform` as a body read by the AI SDK.
struct AnthropicStreamCompatBody {
    inner: Box<dyn ResponseBody>,
    decoder: Utf8StreamDecoder,
    state: AnthropicStreamCompatState,
    pending: String,
    out: Vec<u8>,
    position: usize,
    finished: bool,
}

impl ResponseBody for AnthropicStreamCompatBody {
    fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> Result<usize, AiError> {
        loop {
            if self.position < self.out.len() {
                let rest = &self.out[self.position..];
                let count = rest.len().min(buf.len());
                buf[..count].copy_from_slice(&rest[..count]);
                self.position += count;
                if self.position == self.out.len() {
                    self.out.clear();
                    self.position = 0;
                }
                return Ok(count);
            }
            if self.finished {
                return Ok(0);
            }
            let mut chunk = vec![0u8; 16 * 1024];
            let count = self.inner.read(&mut chunk, cancel)?;
            if count == 0 {
                // flush
                self.pending.push_str(&self.decoder.finish());
                self.emit_complete_frames();
                if !self.pending.is_empty() {
                    let frame = std::mem::take(&mut self.pending);
                    emit_frame(&frame, "", &mut self.out, &mut self.state);
                }
                self.finished = true;
            } else {
                let text = self.decoder.decode(&chunk[..count]);
                self.pending.push_str(&text);
                self.emit_complete_frames();
            }
        }
    }
}

impl AnthropicStreamCompatBody {
    /// `emitCompleteFrames`.
    fn emit_complete_frames(&mut self) {
        while let Some((index, separator)) = find_frame_separator(&self.pending) {
            let frame = self.pending[..index].to_string();
            self.pending = self.pending[index + separator.len()..].to_string();
            emit_frame(&frame, separator, &mut self.out, &mut self.state);
        }
    }
}

/// The leftmost match of `SSE_FRAME_SEPARATOR_PATTERN`.
fn find_frame_separator(text: &str) -> Option<(usize, &'static str)> {
    let bytes = text.as_bytes();
    (0..bytes.len()).find_map(|index| {
        SSE_FRAME_SEPARATORS
            .iter()
            .find(|sep| bytes[index..].starts_with(sep.as_bytes()))
            .map(|sep| (index, *sep))
    })
}

/// A frame decision: `Keep` is `true`, `Drop` is `false`.
enum FrameDecision {
    Keep,
    Drop,
    SignatureDelta { index: Value, signature: String },
}

/// `emitFrame`.
fn emit_frame(
    frame: &str,
    separator: &str,
    out: &mut Vec<u8>,
    state: &mut AnthropicStreamCompatState,
) {
    match decide_frame(frame, state) {
        FrameDecision::Drop => return,
        FrameDecision::SignatureDelta { index, signature } => {
            out.extend_from_slice(
                create_signature_delta_frame(&index, &signature, separator).as_bytes(),
            );
        }
        FrameDecision::Keep => {}
    }
    out.extend_from_slice(frame.as_bytes());
    out.extend_from_slice(separator.as_bytes());
}

/// `decideFrame`.
fn decide_frame(frame: &str, state: &mut AnthropicStreamCompatState) -> FrameDecision {
    let Some(data) = read_sse_data(frame).filter(|d| d != "[DONE]") else {
        return FrameDecision::Keep;
    };
    let Some(parsed) = safe_parse_record(&data) else {
        return FrameDecision::Keep;
    };
    let type_ = parsed.get("type").and_then(Value::as_str);
    if type_ == Some("message_start") {
        state.pending_thinking_signatures.clear();
        state.suppressed_indexes.clear();
        return FrameDecision::Keep;
    }
    let Some(index_value) = parsed.get("index").filter(|i| i.is_number()) else {
        return FrameDecision::Keep;
    };
    let index = zc_json::number::to_js_string(index_value.as_f64().unwrap_or(0.0));

    if type_ == Some("content_block_start") {
        let block = parsed.get("content_block").and_then(Value::as_object);
        let block_type = block.and_then(|b| b.get("type")).and_then(Value::as_str);
        if block_type == Some("thinking")
            && let Some(signature) = block
                .and_then(|b| b.get("signature"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        {
            state
                .pending_thinking_signatures
                .insert(index.clone(), signature.to_string());
        }
        // Some Anthropic-compatible APIs expose provider-internal image tool results as
        // assistant-side bare tool_result blocks. AI SDK rejects that non-standard shape.
        if block_type == Some("tool_result") {
            state.suppressed_indexes.insert(index);
            return FrameDecision::Drop;
        }
    }

    if type_ == Some("content_block_delta")
        && parsed
            .get("delta")
            .and_then(Value::as_object)
            .and_then(|d| d.get("type"))
            .and_then(Value::as_str)
            == Some("signature_delta")
    {
        state.pending_thinking_signatures.remove(&index);
    }

    let mut missing_signature_delta = None;
    if type_ == Some("content_block_stop") {
        // Some Anthropic-compatible services put the final signature on the thinking start,
        // but the AI SDK reads signatures only from signature_delta; the standard event is added
        // only when the native delta is missing.
        if let Some(signature) = state
            .pending_thinking_signatures
            .remove(&index)
            .filter(|s| !s.is_empty())
        {
            missing_signature_delta = Some(FrameDecision::SignatureDelta {
                index: index_value.clone(),
                signature,
            });
        }
    }

    if state.suppressed_indexes.contains(&index) {
        if type_ == Some("content_block_stop") {
            state.suppressed_indexes.remove(&index);
        }
        return FrameDecision::Drop;
    }
    missing_signature_delta.unwrap_or(FrameDecision::Keep)
}

/// `createSignatureDeltaFrame`.
fn create_signature_delta_frame(index: &Value, signature: &str, separator: &str) -> String {
    let frame_separator = if separator.is_empty() {
        "\n\n"
    } else {
        separator
    };
    let line_ending = match frame_separator {
        "\r\n\r\n" => "\r\n",
        "\r\r" => "\r",
        _ => "\n",
    };
    let data = zc_json::stringify::to_string(&json!({
        "type": "content_block_delta",
        "index": index,
        "delta": { "type": "signature_delta", "signature": signature },
    }));
    format!("event: content_block_delta{line_ending}data: {data}{frame_separator}")
}

/// `readSseData`.
fn read_sse_data(frame: &str) -> Option<String> {
    let normalized = frame.replace("\r\n", "\n").replace('\r', "\n");
    let data_lines: Vec<&str> = normalized
        .split('\n')
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|value| value.strip_prefix(' ').unwrap_or(value))
        .collect();
    (!data_lines.is_empty()).then(|| data_lines.join("\n"))
}

fn safe_parse_record(value: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str::<Value>(value) {
        Ok(Value::Object(record)) => Some(record),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(body: &str, chunk: usize) -> String {
        let mut stream = AnthropicStreamCompatBody {
            inner: Box::new(BytesBody::chunked(body.as_bytes().to_vec(), chunk)),
            decoder: Utf8StreamDecoder::default(),
            state: AnthropicStreamCompatState::default(),
            pending: String::new(),
            out: Vec::new(),
            position: 0,
            finished: false,
        };
        let bytes = zc_aisdk::fetch::read_body_to_end(&mut stream, usize::MAX, &CancelToken::new())
            .expect("the body reads");
        String::from_utf8(bytes).expect("the output is UTF-8")
    }

    #[test]
    fn adds_the_start_signature_and_drops_bare_tool_results() {
        let body = concat!(
            "data: {\"type\":\"message_start\"}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"signature\":\"sig\"}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_result\"}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
            "data: [DONE]",
        );
        let expected = concat!(
            "data: {\"type\":\"message_start\"}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"signature\":\"sig\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"sig\"}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "data: [DONE]",
        );
        assert_eq!(run(body, 7), expected);
        assert_eq!(run(body, 4096), expected);
    }

    #[test]
    fn restores_mid_conversation_system_strings_and_drops_unsigned_thinking() {
        let request = FetchRequest {
            url: "http://127.0.0.1/v1/messages".into(),
            method: "POST".into(),
            headers: Vec::new(),
            body: Some(
                r#"{"messages":[{"role":"system","content":[{"type":"text","text":"s"}]}]}"#.into(),
            ),
        };
        let out = apply_anthropic_request_body_compatibility(request);
        assert_eq!(
            out.body.as_deref(),
            Some(r#"{"messages":[{"role":"system","content":"s"}]}"#)
        );
        let json = safe_parse_record(
            r#"{"content":[{"type":"thinking","thinking":"x"},{"type":"text","text":"t"}]}"#,
        )
        .expect("an object");
        let sanitized = sanitize_json_thinking_blocks(&json).expect("a block is dropped");
        assert_eq!(
            sanitized["content"],
            json!([{ "type": "text", "text": "t" }])
        );
    }
}
