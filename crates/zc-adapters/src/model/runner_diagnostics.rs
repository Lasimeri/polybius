//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-diagnostics.ts` (542 lines): the
//! per-attempt stream diagnostics, their log records and the empty-completion predicates.
//!
//! Differences from the TypeScript:
//! - A stream chunk is the SDK's `TextStreamPart`; the record the TypeScript reads with
//!   `asRecord(chunk)` is its JSON (`TextStreamPart::to_json`). The usage of a `finish` chunk is
//!   read from the typed part (`totalUsage`), as `normalizeUsage` takes the SDK usage.
//! - A thrown value is its JSON record (see the error model in `lanes/t15/STATUS.md`);
//!   `toLogError` builds a log error from the record's `message`.
//! - Keys whose value is `undefined` are left out of the log records (JSON drops them too).

use std::fmt;

use serde_json::{Map, Value, json};
use zc_aisdk::stream_text::TextStreamPart;
use zc_contracts::Logger;
use zc_contracts::model::index::{ModelErrorCode, ModelFailureReason, ModelUsage};
use zc_shared::request_security_edition::verification_policy::summarize_request_verification_headers;

use super::errors::{AiSdkModelAdapterError, AiSdkModelAdapterErrorOptions};
use super::failure_classifier::ClassifiedModelFailure;
use super::provider_finish_business_error::{
    DetectProviderBusinessFinishErrorOptions, detect_provider_business_finish_error,
};
use super::runner_normalization::normalize_usage;
use super::runner_record::{as_record, string_property};
use super::runner_runtime::AiSdkGenerateTextResult;
use super::runner_status::{
    ModelStatusContext, model_status_context_to_log_context, to_log_context,
};

/// `StreamDiagnostics`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StreamDiagnostics {
    /// `chunkCounts` (chunk type to count, in first-seen order).
    pub chunk_counts: Map<String, Value>,
    /// `errorChunkCount`.
    pub error_chunk_count: i64,
    /// `finishReason`.
    pub finish_reason: Option<String>,
    /// `lastChunkType`.
    pub last_chunk_type: Option<String>,
    /// `lastErrorChunk`.
    pub last_error_chunk: Option<Value>,
    /// `lastFinishChunk`.
    pub last_finish_chunk: Option<Value>,
    /// `rawFinishReason`.
    pub raw_finish_reason: Option<Value>,
    /// `reasoningDeltaChars` (UTF-16 units).
    pub reasoning_delta_chars: i64,
    /// `hasReasoningContent`.
    pub has_reasoning_content: bool,
    /// `textDeltaChars` (UTF-16 units).
    pub text_delta_chars: i64,
    /// `toolCallCount`.
    pub tool_call_count: i64,
    /// `usage`.
    pub usage: Option<ModelUsage>,
}

/// `createStreamDiagnostics`.
pub fn create_stream_diagnostics() -> StreamDiagnostics {
    StreamDiagnostics::default()
}

fn utf16_len(value: Option<String>) -> i64 {
    value.map_or(0, |s| zc_json::utf16::len(&s) as i64)
}

/// `recordStreamChunkDiagnostic`.
pub fn record_stream_chunk_diagnostic(diagnostics: &mut StreamDiagnostics, chunk: &TextStreamPart) {
    let record = as_record(&chunk.to_json());
    let chunk_type = string_property(&record, "type").unwrap_or_else(|| "object".into());
    diagnostics.last_chunk_type = Some(chunk_type.clone());
    let count = diagnostics
        .chunk_counts
        .get(&chunk_type)
        .and_then(Value::as_i64)
        .unwrap_or(0);
    diagnostics
        .chunk_counts
        .insert(chunk_type.clone(), json!(count + 1));

    if chunk_type == "text-delta" {
        diagnostics.text_delta_chars += utf16_len(string_property(&record, "text"));
        return;
    }

    if chunk_type.starts_with("reasoning-") {
        // An empty text can carry a valid reasoning signature; it must not be dropped as an
        // empty context overflow.
        diagnostics.has_reasoning_content = diagnostics.has_reasoning_content
            || !as_record(record.get("providerMetadata").unwrap_or(&Value::Null)).is_empty();
    }
    if chunk_type == "reasoning-delta" {
        diagnostics.reasoning_delta_chars += utf16_len(string_property(&record, "text"));
        diagnostics.has_reasoning_content = diagnostics.has_reasoning_content
            || string_property(&record, "delta")
                .or_else(|| string_property(&record, "text"))
                .is_some_and(|s| !s.is_empty());
        return;
    }

    if chunk_type == "tool-call" {
        diagnostics.tool_call_count += 1;
        return;
    }

    if chunk_type == "finish" {
        diagnostics.finish_reason =
            string_property(&record, "finishReason").or(diagnostics.finish_reason.take());
        diagnostics.raw_finish_reason = record
            .get("rawFinishReason")
            .filter(|v| !v.is_null())
            .cloned()
            .or_else(|| {
                as_record(record.get("providerMetadata").unwrap_or(&Value::Null))
                    .get("rawFinishReason")
                    .cloned()
            });
        diagnostics.last_finish_chunk = Some(Value::Object(record));
        let usage = match chunk {
            TextStreamPart::Finish { total_usage, .. } => Some(total_usage.as_ref()),
            _ => None,
        };
        diagnostics.usage = Some(normalize_usage(usage));
        return;
    }

    if chunk_type == "error" {
        diagnostics.error_chunk_count += 1;
        diagnostics.last_error_chunk = Some(Value::Object(record));
    }
}

/// `getGenerateTextResultMetadata`: the result itself (its response and steps are typed).
pub fn get_generate_text_result_metadata(
    result: Option<&AiSdkGenerateTextResult>,
) -> Option<&AiSdkGenerateTextResult> {
    result
}

/// The input of [`log_generate_text_diagnostics`].
pub struct LogGenerateTextDiagnosticsInput<'a> {
    /// `attempt`.
    pub attempt: i64,
    /// `completedAt`.
    pub completed_at: i64,
    /// `logger`.
    pub logger: Option<&'a dyn Logger>,
    /// `result`.
    pub result: &'a AiSdkGenerateTextResult,
    /// `startedAt`.
    pub started_at: i64,
    /// `statusContext`.
    pub status_context: &'a ModelStatusContext,
    /// `toolCallCount`.
    pub tool_call_count: i64,
    /// `usage`.
    pub usage: &'a ModelUsage,
}

fn put(fields: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        fields.insert(key.into(), value);
    }
}

fn number(value: f64) -> Value {
    zc_json::number::canonical(value).map_or(Value::Null, Value::Number)
}

/// `logGenerateTextDiagnostics`.
pub fn log_generate_text_diagnostics(input: LogGenerateTextDiagnosticsInput<'_>) {
    let step = input.result.final_step();
    let text_length = zc_json::utf16::len(&input.result.text()) as i64;
    let finish_reason = input.result.finish_reason().as_str().to_string();
    let mut context = model_status_context_to_log_context(input.status_context, input.attempt);
    context.insert(
        "durationMs".into(),
        json!(input.completed_at - input.started_at),
    );
    context.insert("event".into(), json!("model.sdk.generate.completed"));
    context.insert("finishReason".into(), json!(finish_reason));
    context.insert("module".into(), json!("adapters.model"));
    put(
        &mut context,
        "providerMetadataKeys",
        object_keys(
            &step
                .provider_metadata
                .clone()
                .map_or(Value::Null, Value::Object),
        ),
    );
    put(
        &mut context,
        "responseBody",
        summarize_provider_body(step.response.body.as_ref()),
    );
    context.insert("responseId".into(), json!(step.response.id));
    context.insert("status".into(), json!("completed"));
    context.insert("textLength".into(), json!(text_length));
    context.insert("toolCallCount".into(), json!(input.tool_call_count));
    context.insert("usage".into(), summarize_model_usage(input.usage));

    if let Some(logger) = input.logger {
        logger.info(
            "AI SDK generateText resolved",
            Some(&to_log_context(context.clone())),
        );
    }
    if is_suspicious_model_completion(
        Some(&finish_reason),
        text_length,
        input.tool_call_count,
        Some(input.usage),
    ) && let Some(logger) = input.logger
    {
        context.insert("event".into(), json!("model.sdk.generate.suspicious_empty"));
        logger.warn(
            "AI SDK generateText returned an empty non-stop result",
            Some(&to_log_context(context)),
        );
    }
}

/// `summarizeFinishChunkForDiagnostics`.
pub fn summarize_finish_chunk_for_diagnostics(chunk: Option<&Value>) -> Option<Value> {
    let record = as_record(chunk.unwrap_or(&Value::Null));
    if record.is_empty() {
        return None;
    }
    let response = record.get("response").map(as_record);
    let provider_metadata = as_record(record.get("providerMetadata").unwrap_or(&Value::Null));
    let mut out = Map::new();
    put(
        &mut out,
        "chunkKeys",
        object_keys(&Value::Object(record.clone())),
    );
    put(
        &mut out,
        "finishReason",
        summarize_scalar(record.get("finishReason")),
    );
    put(
        &mut out,
        "rawFinishReason",
        summarize_scalar(record.get("rawFinishReason")),
    );
    put(
        &mut out,
        "providerMetadataKeys",
        object_keys(&Value::Object(provider_metadata)),
    );
    let body = response
        .as_ref()
        .and_then(|r| r.get("body"))
        .filter(|v| !v.is_null())
        .or_else(|| record.get("body"));
    put(&mut out, "responseBody", summarize_provider_body(body));
    put(
        &mut out,
        "responseStatus",
        summarize_scalar(response.as_ref().and_then(|r| r.get("status"))),
    );
    Some(Value::Object(out))
}

fn summarize_outbound_model_headers(headers: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(headers) = headers else {
        out.insert("outboundHeaderKeys".into(), json!([]));
        return out;
    };
    out.insert(
        "outboundHeaderKeys".into(),
        json!(headers.keys().collect::<Vec<_>>()),
    );
    out.extend(summarize_request_verification_headers(headers));
    out
}

fn summarize_finish_chunk_business_scan(
    provider_id: &str,
    provider_kind: Option<&str>,
    diagnostics: &StreamDiagnostics,
) -> Map<String, Value> {
    let finish_source = diagnostics
        .last_finish_chunk
        .clone()
        .unwrap_or_else(|| synthetic_finish_source(diagnostics));
    let finish_business_error =
        detect_provider_business_finish_error(DetectProviderBusinessFinishErrorOptions {
            provider_id,
            provider_kind,
            source: &finish_source,
        });
    let mut out = Map::new();
    out.insert(
        "finishBusinessErrorCode".into(),
        finish_business_error
            .as_ref()
            .and_then(|e| e.provider_code.as_ref())
            .map_or(Value::Null, |c| c.to_json()),
    );
    out.insert(
        "finishBusinessErrorMessage".into(),
        finish_business_error
            .as_ref()
            .map_or(Value::Null, |e| Value::String(e.provider_message.clone())),
    );
    put(
        &mut out,
        "finishChunk",
        summarize_finish_chunk_for_diagnostics(diagnostics.last_finish_chunk.as_ref()),
    );
    put(
        &mut out,
        "finishChunkPreview",
        summarize_raw_finish_chunk_preview(diagnostics.last_finish_chunk.as_ref()),
    );
    put(
        &mut out,
        "lastErrorChunk",
        summarize_finish_chunk_for_diagnostics(diagnostics.last_error_chunk.as_ref()),
    );
    out
}

/// The `{ type: "finish", finishReason, rawFinishReason }` stand-in of a missing finish chunk.
pub fn synthetic_finish_source(diagnostics: &StreamDiagnostics) -> Value {
    let mut source = Map::new();
    source.insert("type".into(), json!("finish"));
    put(
        &mut source,
        "finishReason",
        diagnostics.finish_reason.clone().map(Value::String),
    );
    put(
        &mut source,
        "rawFinishReason",
        diagnostics.raw_finish_reason.clone(),
    );
    Value::Object(source)
}

fn summarize_raw_finish_chunk_preview(chunk: Option<&Value>) -> Option<Value> {
    let chunk = chunk?;
    let serialized = zc_json::stringify::to_string(chunk);
    if zc_json::utf16::len(&serialized) <= 2_048 {
        return Some(chunk.clone());
    }
    Some(json!({
        "truncated": true,
        "preview": zc_json::utf16::slice(&serialized, 0, 2_048),
    }))
}

/// The input of [`log_stream_diagnostics`].
pub struct LogStreamDiagnosticsInput<'a> {
    /// `attempt`.
    pub attempt: i64,
    /// `diagnostics`.
    pub diagnostics: &'a StreamDiagnostics,
    /// `durationMs`.
    pub duration_ms: i64,
    /// `emittedError`.
    pub emitted_error: bool,
    /// `emittedEvent`.
    pub emitted_event: bool,
    /// `logger`.
    pub logger: Option<&'a dyn Logger>,
    /// `outboundHeaders`.
    pub outbound_headers: Option<&'a Map<String, Value>>,
    /// `statusContext`.
    pub status_context: &'a ModelStatusContext,
}

/// `logStreamDiagnostics`.
pub fn log_stream_diagnostics(input: LogStreamDiagnosticsInput<'_>) {
    let d = input.diagnostics;
    let mut context = model_status_context_to_log_context(input.status_context, input.attempt);
    context.insert("chunkCounts".into(), Value::Object(d.chunk_counts.clone()));
    context.insert("durationMs".into(), json!(input.duration_ms));
    context.insert("emittedError".into(), json!(input.emitted_error));
    context.insert("emittedEvent".into(), json!(input.emitted_event));
    context.insert("event".into(), json!("model.sdk.stream.completed"));
    context.insert("errorChunkCount".into(), json!(d.error_chunk_count));
    put(
        &mut context,
        "finishReason",
        d.finish_reason.clone().map(Value::String),
    );
    put(
        &mut context,
        "lastChunkType",
        d.last_chunk_type.clone().map(Value::String),
    );
    context.insert("module".into(), json!("adapters.model"));
    put(
        &mut context,
        "rawFinishReason",
        summarize_scalar(d.raw_finish_reason.as_ref()),
    );
    context.insert("reasoningDeltaChars".into(), json!(d.reasoning_delta_chars));
    context.insert("status".into(), json!("completed"));
    context.insert("textDeltaChars".into(), json!(d.text_delta_chars));
    context.insert("toolCallCount".into(), json!(d.tool_call_count));
    put(
        &mut context,
        "usage",
        d.usage.as_ref().map(summarize_model_usage),
    );

    let Some(logger) = input.logger else {
        return;
    };
    logger.info(
        "AI SDK stream completed",
        Some(&to_log_context(context.clone())),
    );
    if is_suspicious_stream_diagnostics(d) {
        context.insert("event".into(), json!("model.sdk.stream.suspicious_empty"));
        context.extend(summarize_outbound_model_headers(input.outbound_headers));
        context.extend(summarize_finish_chunk_business_scan(
            &input.status_context.provider_id,
            input.status_context.provider_kind.as_deref(),
            d,
        ));
        logger.warn(
            "AI SDK stream returned an empty non-stop result",
            Some(&to_log_context(context)),
        );
    }
}

/// The input of [`log_stream_failure_diagnostics`].
pub struct LogStreamFailureDiagnosticsInput<'a> {
    /// `attempt`.
    pub attempt: i64,
    /// `canRetry`.
    pub can_retry: bool,
    /// `diagnostics`.
    pub diagnostics: &'a StreamDiagnostics,
    /// `durationMs`.
    pub duration_ms: i64,
    /// `emittedError`.
    pub emitted_error: bool,
    /// `emittedEvent`.
    pub emitted_event: bool,
    /// `emittedRetryBoundaryEvent`.
    pub emitted_retry_boundary_event: bool,
    /// `error` (the thrown value's record).
    pub error: &'a Value,
    /// `failure`.
    pub failure: &'a ClassifiedModelFailure,
    /// `logger`.
    pub logger: Option<&'a dyn Logger>,
    /// `statusContext`.
    pub status_context: &'a ModelStatusContext,
}

/// `logStreamFailureDiagnostics`.
pub fn log_stream_failure_diagnostics(input: LogStreamFailureDiagnosticsInput<'_>) {
    let Some(logger) = input.logger else {
        return;
    };
    let d = input.diagnostics;
    let mut context = model_status_context_to_log_context(input.status_context, input.attempt);
    context.insert("chunkCounts".into(), Value::Object(d.chunk_counts.clone()));
    context.insert("durationMs".into(), json!(input.duration_ms));
    context.insert("emittedError".into(), json!(input.emitted_error));
    context.insert("emittedEvent".into(), json!(input.emitted_event));
    context.insert(
        "emittedRetryBoundaryEvent".into(),
        json!(input.emitted_retry_boundary_event),
    );
    context.insert("errorAfterFinish".into(), json!(d.finish_reason.is_some()));
    context.insert("errorChunkCount".into(), json!(d.error_chunk_count));
    context.insert("event".into(), json!("model.sdk.stream.failed"));
    put(
        &mut context,
        "finishReason",
        d.finish_reason.clone().map(Value::String),
    );
    put(
        &mut context,
        "lastChunkType",
        d.last_chunk_type.clone().map(Value::String),
    );
    context.insert("module".into(), json!("adapters.model"));
    put(
        &mut context,
        "rawFinishReason",
        summarize_scalar(d.raw_finish_reason.as_ref()),
    );
    context.insert("reason".into(), json!(input.failure.reason.as_str()));
    context.insert("reasoningDeltaChars".into(), json!(d.reasoning_delta_chars));
    context.insert("retryable".into(), json!(input.can_retry));
    context.insert(
        "status".into(),
        json!(if input.failure.reason == ModelFailureReason::Cancelled {
            "cancelled"
        } else {
            "failed"
        }),
    );
    put(
        &mut context,
        "statusCode",
        input.failure.status_code.map(number),
    );
    context.insert("statusMessage".into(), json!(input.failure.message));
    context.insert("textDeltaChars".into(), json!(d.text_delta_chars));
    context.insert("toolCallCount".into(), json!(d.tool_call_count));
    put(
        &mut context,
        "usage",
        d.usage.as_ref().map(summarize_model_usage),
    );
    let error = to_log_error(input.error);
    logger.error(
        "AI SDK stream failed",
        Some(&error),
        Some(&to_log_context(context)),
    );
}

/// The input of [`log_ignored_stream_chunk`].
pub struct LogIgnoredStreamChunkInput<'a> {
    /// `attempt`.
    pub attempt: i64,
    /// `chunk`.
    pub chunk: &'a TextStreamPart,
    /// `logger`.
    pub logger: Option<&'a dyn Logger>,
    /// `statusContext`.
    pub status_context: &'a ModelStatusContext,
}

/// `logIgnoredStreamChunk`.
pub fn log_ignored_stream_chunk(input: LogIgnoredStreamChunkInput<'_>) {
    let Some(logger) = input.logger else {
        return;
    };
    let mut context = model_status_context_to_log_context(input.status_context, input.attempt);
    context.extend(summarize_stream_chunk(&input.chunk.to_json()));
    context.insert("event".into(), json!("model.sdk.stream.chunk_ignored"));
    context.insert("module".into(), json!("adapters.model"));
    context.insert("status".into(), json!("completed"));
    logger.debug(
        "AI SDK stream chunk was ignored",
        Some(&to_log_context(context)),
    );
}

fn summarize_provider_body(body: Option<&Value>) -> Option<Value> {
    let body = body?;
    Some(match body {
        Value::Null => json!({ "type": "null" }),
        Value::String(text) => json!({
            "length": zc_json::utf16::len(text),
            "preview": zc_json::utf16::slice(text, 0, 500),
            "type": "string",
        }),
        Value::Bool(_) | Value::Number(_) => {
            let kind = if body.is_boolean() {
                "boolean"
            } else {
                "number"
            };
            let mut out = Map::new();
            out.insert("type".into(), json!(kind));
            put(&mut out, "value", summarize_scalar(Some(body)));
            Value::Object(out)
        }
        Value::Object(_) | Value::Array(_) => {
            let record = as_record(body);
            let mut out = Map::new();
            put(&mut out, "code", summarize_scalar(record.get("code")));
            put(
                &mut out,
                "error",
                summarize_provider_error(record.get("error")),
            );
            put(&mut out, "keys", object_keys(body));
            put(&mut out, "message", summarize_scalar(record.get("message")));
            put(&mut out, "msg", summarize_scalar(record.get("msg")));
            put(&mut out, "status", summarize_scalar(record.get("status")));
            put(
                &mut out,
                "success",
                record.get("success").filter(|v| v.is_boolean()).cloned(),
            );
            out.insert(
                "type".into(),
                json!(if body.is_array() { "array" } else { "object" }),
            );
            Value::Object(out)
        }
    })
}

fn summarize_provider_error(error: Option<&Value>) -> Option<Value> {
    let record = match error {
        Some(Value::Object(record)) => record,
        // An array has no code, message or type: only its index keys remain.
        Some(array @ Value::Array(_)) => {
            let mut out = Map::new();
            put(&mut out, "keys", object_keys(array));
            return Some(Value::Object(out));
        }
        other => return summarize_scalar(other),
    };
    let mut out = Map::new();
    put(&mut out, "code", summarize_scalar(record.get("code")));
    put(
        &mut out,
        "keys",
        object_keys(&Value::Object(record.clone())),
    );
    put(&mut out, "message", summarize_scalar(record.get("message")));
    put(&mut out, "type", summarize_scalar(record.get("type")));
    Some(Value::Object(out))
}

fn summarize_stream_chunk(chunk: &Value) -> Map<String, Value> {
    let record = as_record(chunk);
    let mut out = Map::new();
    put(&mut out, "chunkKeys", object_keys(chunk));
    out.insert(
        "chunkType".into(),
        json!(string_property(&record, "type").unwrap_or_else(|| "object".into())),
    );
    put(
        &mut out,
        "finishReason",
        summarize_scalar(record.get("finishReason")),
    );
    put(
        &mut out,
        "rawFinishReason",
        summarize_scalar(record.get("rawFinishReason")),
    );
    out
}

fn summarize_model_usage(usage: &ModelUsage) -> Value {
    let mut out = Map::new();
    let mut int = |key: &str, value: Option<i64>| put(&mut out, key, value.map(|v| json!(v)));
    int("cacheReadTokens", usage.cache_read_tokens);
    int("cacheWriteTokens", usage.cache_write_tokens);
    int("inputTokens", usage.input_tokens);
    int("outputTokens", usage.output_tokens);
    int("reasoningTokens", usage.reasoning_tokens);
    put(
        &mut out,
        "serverToolUse",
        usage
            .server_tool_use
            .as_ref()
            .and_then(|s| serde_json::to_value(s).ok()),
    );
    put(
        &mut out,
        "totalTokens",
        usage.total_tokens.map(|v| json!(v)),
    );
    Value::Object(out)
}

fn summarize_scalar(value: Option<&Value>) -> Option<Value> {
    let value = value?;
    Some(match value {
        Value::Null | Value::String(_) | Value::Number(_) | Value::Bool(_) => value.clone(),
        Value::Array(items) => json!(format!("[array:{}]", items.len())),
        Value::Object(_) => json!("[object]"),
    })
}

fn object_keys(value: &Value) -> Option<Value> {
    match value {
        Value::Object(record) => Some(json!(record.keys().take(20).collect::<Vec<_>>())),
        Value::Array(items) => Some(json!(
            (0..items.len().min(20))
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
        )),
        _ => None,
    }
}

/// `isSuspiciousStreamDiagnostics`.
pub fn is_suspicious_stream_diagnostics(diagnostics: &StreamDiagnostics) -> bool {
    is_suspicious_model_completion(
        diagnostics.finish_reason.as_deref(),
        diagnostics.text_delta_chars,
        diagnostics.tool_call_count,
        diagnostics.usage.as_ref(),
    )
}

const CONTEXT_LIMIT_FINISH_REASONS: [&str; 6] = [
    "context_exceeded",
    "context_length_exceeded",
    "context_window_exceeded",
    "model_context_exceeded",
    "model_context_window_exceeded",
    "prompt_too_long",
];

fn is_empty_completion_retry_exclusion(value: &str) -> bool {
    CONTEXT_LIMIT_FINISH_REASONS.contains(&value)
        || matches!(value, "refusal" | "content-filter" | "content_filter")
}

/// The input of [`create_empty_context_exceeded_error`].
pub struct CreateEmptyContextExceededErrorInput<'a> {
    /// `finishReason`.
    pub finish_reason: Option<&'a str>,
    /// `rawFinishReason`.
    pub raw_finish_reason: Option<&'a Value>,
    /// `hasAssistantContent`.
    pub has_assistant_content: bool,
    /// `toolCallCount`.
    pub tool_call_count: i64,
    /// `usage`.
    pub usage: Option<&'a ModelUsage>,
}

/// `createEmptyContextExceededError`.
pub fn create_empty_context_exceeded_error(
    input: CreateEmptyContextExceededErrorInput<'_>,
) -> Option<AiSdkModelAdapterError> {
    // Only an explicit overflow without any output is converted; any partial output stays with
    // the caller, the core's continuation policy must not move here.
    if input.has_assistant_content || input.tool_call_count > 0 {
        return None;
    }
    let finish_reason = input.finish_reason.map(|s| Value::String(s.to_string()));
    let matches = [finish_reason.as_ref(), input.raw_finish_reason]
        .into_iter()
        .flatten()
        .any(|reason| {
            reason.as_str().is_some_and(|s| {
                CONTEXT_LIMIT_FINISH_REASONS.contains(&s.trim().to_lowercase().as_str())
            })
        });
    if !matches {
        return None;
    }
    // Take the existing failure path before the success terminal state, so no useless Continue
    // and no stale successful request identity remain; reported usage settles with the failure.
    let mut context = Map::new();
    put(&mut context, "finishReason", finish_reason);
    put(
        &mut context,
        "rawFinishReason",
        input.raw_finish_reason.cloned(),
    );
    Some(AiSdkModelAdapterError::new(
        ModelErrorCode::ModelContextExceeded,
        "Model request exceeded the provider context window.",
        Some(AiSdkModelAdapterErrorOptions {
            cause: None,
            context: Some(context),
            usage: input.usage.cloned(),
        }),
    ))
}

fn excludes_empty_completion_retry(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|s| is_empty_completion_retry_exclusion(&s.trim().to_lowercase()))
}

/// The input of [`is_zero_output_model_completion`].
pub struct IsZeroOutputModelCompletionInput<'a> {
    /// `finishReason`.
    pub finish_reason: Option<&'a str>,
    /// `rawFinishReason`.
    pub raw_finish_reason: Option<&'a Value>,
    /// `reasoningLength`.
    pub reasoning_length: i64,
    /// `textLength`.
    pub text_length: i64,
    /// `toolCallCount`.
    pub tool_call_count: i64,
    /// `usage`.
    pub usage: Option<&'a ModelUsage>,
}

/// `isZeroOutputModelCompletion`.
pub fn is_zero_output_model_completion(input: IsZeroOutputModelCompletionInput<'_>) -> bool {
    // Context overflow, refusal and content filtering carry an explicit reason; zero output with
    // them used to be retried as is. These go straight to the core; the ordinary output budget
    // and other reasons keep the existing empty-response retry boundary.
    let finish_reason = input.finish_reason.map(|s| Value::String(s.to_string()));
    if excludes_empty_completion_retry(finish_reason.as_ref())
        || excludes_empty_completion_retry(input.raw_finish_reason)
    {
        return false;
    }
    input.finish_reason.is_some()
        && input.reasoning_length == 0
        && is_suspicious_model_completion(
            input.finish_reason,
            input.text_length,
            input.tool_call_count,
            input.usage,
        )
}

fn is_suspicious_model_completion(
    finish_reason: Option<&str>,
    text_length: i64,
    tool_call_count: i64,
    usage: Option<&ModelUsage>,
) -> bool {
    text_length == 0
        && tool_call_count == 0
        && is_non_stop_finish(finish_reason)
        && is_zero_usage(usage)
}

fn is_non_stop_finish(finish_reason: Option<&str>) -> bool {
    let normalized = finish_reason.map(|s| s.trim().to_lowercase());
    !matches!(
        normalized.as_deref(),
        Some("stop") | Some("tool-calls") | Some("tool_calls")
    )
}

fn is_zero_usage(usage: Option<&ModelUsage>) -> bool {
    let Some(usage) = usage else {
        return true;
    };
    let server_tool_use = usage.server_tool_use.as_ref().map_or(0, |s| {
        s.web_search_requests.unwrap_or(0) + s.web_fetch_requests.unwrap_or(0)
    });
    if server_tool_use > 0 {
        return false;
    }
    let total = usage.total_tokens.unwrap_or_else(|| {
        usage.input_tokens.unwrap_or(0)
            + usage.output_tokens.unwrap_or(0)
            + usage.cache_read_tokens.unwrap_or(0)
            + usage.cache_write_tokens.unwrap_or(0)
            + usage.reasoning_tokens.unwrap_or(0)
    });
    total == 0
}

/// A log error built from a thrown value's record (`toLogError`).
#[derive(Debug, Clone)]
pub struct LogError {
    /// The error name.
    pub name: String,
    /// The message.
    pub message: String,
}

impl fmt::Display for LogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LogError {}

fn to_log_error(error: &Value) -> LogError {
    if let Value::Object(record) = error
        && let Some(message) = record.get("message").and_then(Value::as_str)
    {
        return LogError {
            name: record
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Error")
                .to_string(),
            message: message.to_string(),
        };
    }
    let message = match error {
        Value::String(text) => text.clone(),
        other => zc_json::stringify::to_string(other),
    };
    LogError {
        name: "Error".into(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_output_excludes_the_explicit_reasons() {
        let base = |finish: &'static str| IsZeroOutputModelCompletionInput {
            finish_reason: Some(finish),
            raw_finish_reason: None,
            reasoning_length: 0,
            text_length: 0,
            tool_call_count: 0,
            usage: None,
        };
        assert!(is_zero_output_model_completion(base("length")));
        assert!(!is_zero_output_model_completion(base("stop")));
        assert!(!is_zero_output_model_completion(base("Content_Filter")));
        assert!(!is_zero_output_model_completion(base("prompt_too_long")));
    }

    #[test]
    fn context_exceeded_only_without_output() {
        let raw = json!("model_context_window_exceeded");
        let error = create_empty_context_exceeded_error(CreateEmptyContextExceededErrorInput {
            finish_reason: Some("other"),
            raw_finish_reason: Some(&raw),
            has_assistant_content: false,
            tool_call_count: 0,
            usage: None,
        })
        .expect("an explicit overflow without output converts");
        assert_eq!(error.code, ModelErrorCode::ModelContextExceeded);
        assert_eq!(
            error.context.map(Value::Object),
            Some(json!({"finishReason": "other", "rawFinishReason": raw}))
        );
        assert!(
            create_empty_context_exceeded_error(CreateEmptyContextExceededErrorInput {
                finish_reason: Some("prompt_too_long"),
                raw_finish_reason: None,
                has_assistant_content: true,
                tool_call_count: 0,
                usage: None,
            })
            .is_none()
        );
    }

    #[test]
    fn chunk_diagnostics_count_types_and_text() {
        let mut d = create_stream_diagnostics();
        record_stream_chunk_diagnostic(
            &mut d,
            &TextStreamPart::TextDelta {
                id: "t".into(),
                text: "ab".into(),
                provider_metadata: None,
            },
        );
        record_stream_chunk_diagnostic(&mut d, &TextStreamPart::Start);
        assert_eq!(d.text_delta_chars, 2);
        assert_eq!(
            Value::Object(d.chunk_counts),
            json!({"text-delta": 1, "start": 1})
        );
        assert_eq!(d.last_chunk_type.as_deref(), Some("start"));
    }
}
