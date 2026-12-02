//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/model-errors.ts`: finish reasons and
//! errors of a model request (context overflow, media too large, the suspicious empty result,
//! provider business failures).
//!
//! A thrown value of unknown type is a `serde_json::Value`: the JSON form the contracts give it
//! (`ModelStreamEvent::Error`: `{"name", "message", ...}` for an `Error`). In that form an
//! `Error` is an object with a string `name` and a string `message`, and `isCoreError` is an
//! object that also has `type` and `code`. `normalizeStreamError` returns the runtime's
//! [`RuntimeError`]. Functions that throw return the error (`finalizeSuspiciousEmptyModelResult`
//! always does). The `{ modelId, providerId }` object is [`ModelErrorModel`]. The walks keep the
//! original's identity set (by address); a JSON tree has no shared nodes.

use std::collections::HashSet;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::model::{ModelErrorCode, ModelUsage};
use zc_json::number::is_js_whitespace;
use zc_json::stringify::{js_entries, to_string};
use zc_shared::request_security_edition::verification_policy::request_verification_diagnostics;

use super::data::{is_plain_record, string_property};
use super::provider_business_error::{
    create_core_error_from_provider_business_like, find_provider_business_failure_in_metadata,
};
use crate::runtime::types::RuntimeError;

/// `{ modelId, providerId }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelErrorModel<'a> {
    /// The model.
    pub model_id: &'a str,
    /// The provider.
    pub provider_id: &'a str,
}

/// `readRawFinishReason`: the provider's `rawFinishReason` when it is a string.
pub fn read_raw_finish_reason(provider_metadata: Option<&Map<String, Value>>) -> Option<String> {
    let provider_metadata = provider_metadata?;
    provider_metadata
        .get("rawFinishReason")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// `isContextExceededFinishReason`.
pub fn is_context_exceeded_finish_reason(
    finish_reason: Option<&str>,
    raw_finish_reason: Option<&str>,
) -> bool {
    is_model_context_exceeded_marker(finish_reason)
        || is_model_context_exceeded_marker(raw_finish_reason)
}

/// The `input` of [`create_model_context_exceeded_finish_error`].
#[derive(Debug, Clone, Copy)]
pub struct ModelContextExceededFinishErrorInput<'a> {
    /// `finishReason`.
    pub finish_reason: Option<&'a str>,
    /// `rawFinishReason`.
    pub raw_finish_reason: Option<&'a str>,
}

/// `createModelContextExceededFinishError`.
pub fn create_model_context_exceeded_finish_error(
    input: ModelContextExceededFinishErrorInput<'_>,
) -> CoreError {
    let mut context = Map::new();
    if let Some(finish_reason) = input.finish_reason {
        context.insert("finishReason".to_string(), json!(finish_reason));
    }
    if let Some(raw_finish_reason) = input.raw_finish_reason {
        context.insert("rawFinishReason".to_string(), json!(raw_finish_reason));
    }
    create_core_error(
        CoreErrorType::ModelContextExceeded,
        "Model request exceeded the provider context window.",
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            retryable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

/// The `input` of [`create_compact_rapid_refill_error`].
#[derive(Debug, Clone, Copy)]
pub struct CompactRapidRefillErrorInput {
    /// `consecutiveRapidRefills`.
    pub consecutive_rapid_refills: i64,
    /// `maxConsecutiveRapidRefills`.
    pub max_consecutive_rapid_refills: i64,
    /// `toolTurnThreshold`.
    pub tool_turn_threshold: i64,
    /// `toolTurnsSinceCompact`.
    pub tool_turns_since_compact: i64,
}

/// `createCompactRapidRefillError`: the breaker of automatic compaction.
pub fn create_compact_rapid_refill_error(input: CompactRapidRefillErrorInput) -> CoreError {
    let mut context = Map::new();
    context.insert(
        "consecutiveRapidRefills".to_string(),
        json!(input.consecutive_rapid_refills),
    );
    context.insert(
        "maxConsecutiveRapidRefills".to_string(),
        json!(input.max_consecutive_rapid_refills),
    );
    context.insert("reason".to_string(), json!("compact_rapid_refill_breaker"));
    context.insert(
        "toolTurnsSinceCompact".to_string(),
        json!(input.tool_turns_since_compact),
    );
    context.insert(
        "toolTurnThreshold".to_string(),
        json!(input.tool_turn_threshold),
    );
    create_core_error(
        CoreErrorType::ModelContextExceeded,
        &format!(
            "Autocompact stopped because the context refilled within fewer than {} tool turns after compaction {} times in a row. A file or tool output may be too large. Read it in smaller chunks, or start a new session.",
            input.tool_turn_threshold, input.max_consecutive_rapid_refills
        ),
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            retryable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

/// `isSuspiciousEmptyModelResult`: no text, no tool calls, a finish that is no stop, no usage.
pub fn is_suspicious_empty_model_result(
    finish_reason: Option<&str>,
    response_length: i64,
    tool_call_count: i64,
    usage: Option<&ModelUsage>,
) -> bool {
    response_length == 0
        && tool_call_count == 0
        && is_non_stop_finish(finish_reason)
        && is_zero_usage(usage)
}

/// `SUSPICIOUS_EMPTY_MODEL_RESULT_MESSAGE`.
const SUSPICIOUS_EMPTY_MODEL_RESULT_MESSAGE: &str =
    "Model returned no text, no tool calls, and no usage before completing the turn.";

/// `createSuspiciousEmptyModelResultError`.
pub fn create_suspicious_empty_model_result_error(
    finish_reason: Option<&str>,
    raw_finish_reason: Option<&str>,
    model: Option<ModelErrorModel<'_>>,
) -> CoreError {
    let mut context = Map::new();
    if let Some(finish_reason) = finish_reason {
        context.insert("finishReason".to_string(), json!(finish_reason));
    }
    if let Some(model) = model {
        context.insert("modelId".to_string(), json!(model.model_id));
        context.insert("providerId".to_string(), json!(model.provider_id));
    }
    if let Some(raw_finish_reason) = raw_finish_reason {
        context.insert("rawFinishReason".to_string(), json!(raw_finish_reason));
    }
    // The UI and turn errors recognize an empty completion by these keys to show their text and
    // the Coding Plan recovery action; monitoring aggregates it apart from provider and SSE
    // failures, so it carries structure, not only a display mark.
    context.insert("reason".to_string(), json!("empty_model_response"));
    context.insert("source".to_string(), json!("provider"));
    context.insert("suspiciousEmpty".to_string(), json!(true));
    create_core_error(
        CoreErrorType::ModelError,
        SUSPICIOUS_EMPTY_MODEL_RESULT_MESSAGE,
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            retryable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    )
}

/// The `input` of [`build_suspicious_empty_diagnostics`]: the named fields and the rest of the
/// record (`& Record<string, unknown>`).
#[derive(Debug, Clone, Copy)]
pub struct SuspiciousEmptyDiagnosticsInput<'a> {
    /// `finishReason`.
    pub finish_reason: Option<&'a str>,
    /// `providerMetadata`.
    pub provider_metadata: Option<&'a Map<String, Value>>,
    /// `rawFinishReason`.
    pub raw_finish_reason: Option<&'a str>,
    /// `outboundHeaderKeys`.
    pub outbound_header_keys: Option<&'a [String]>,
    /// The other keys of the record.
    pub rest: Option<&'a Map<String, Value>>,
}

/// `buildSuspiciousEmptyDiagnostics`: the diagnostics of an empty stream end, for the logs of
/// core and adapters and the error attribution of the UI.
pub fn build_suspicious_empty_diagnostics(
    input: SuspiciousEmptyDiagnosticsInput<'_>,
) -> Map<String, Value> {
    let business_failure = find_provider_business_failure_in_metadata(input.provider_metadata);
    let mut record = Map::new();
    record.insert("finishReason".to_string(), json!(input.finish_reason));
    record.insert(
        "providerMetadata".to_string(),
        input
            .provider_metadata
            .map_or(Value::Null, |metadata| Value::Object(metadata.clone())),
    );
    record.insert(
        "rawFinishReason".to_string(),
        json!(input.raw_finish_reason),
    );
    if let Some(keys) = input.outbound_header_keys {
        record.insert("outboundHeaderKeys".to_string(), json!(keys));
    }
    if let Some(rest) = input.rest {
        record.extend(rest.clone());
    }

    let mut diagnostics = Map::new();
    diagnostics.insert("finishReason".to_string(), json!(input.finish_reason));
    diagnostics.insert(
        "rawFinishReason".to_string(),
        json!(input.raw_finish_reason),
    );
    diagnostics.insert(
        "outboundHeaderKeys".to_string(),
        json!(input.outbound_header_keys.unwrap_or_default()),
    );
    diagnostics.extend(request_verification_diagnostics(&record));
    let provider_metadata_keys: Vec<&String> = input
        .provider_metadata
        .map(|metadata| {
            js_entries(metadata)
                .into_iter()
                .take(20)
                .map(|(key, _)| key)
                .collect()
        })
        .unwrap_or_default();
    diagnostics.insert(
        "providerMetadataKeys".to_string(),
        json!(provider_metadata_keys),
    );
    diagnostics.insert(
        "providerBusinessCodeFromMetadata".to_string(),
        json!(
            business_failure
                .as_ref()
                .and_then(|failure| failure.provider_code.clone())
        ),
    );
    diagnostics.insert(
        "providerBusinessMessageFromMetadata".to_string(),
        json!(
            business_failure
                .as_ref()
                .map(|failure| failure.message.clone())
        ),
    );
    diagnostics.insert(
        "responseBodySummaryFromMetadata".to_string(),
        business_failure
            .and_then(|failure| failure.response_body_summary)
            .map_or(Value::Null, Value::Object),
    );
    diagnostics
}

/// The `input` of [`finalize_suspicious_empty_model_result`].
#[derive(Debug, Clone, Copy)]
pub struct FinalizeSuspiciousEmptyModelResultInput<'a> {
    /// `finishReason`.
    pub finish_reason: Option<&'a str>,
    /// `model`.
    pub model: ModelErrorModel<'a>,
    /// `providerMetadata`.
    pub provider_metadata: Option<&'a Map<String, Value>>,
    /// `rawFinishReason`.
    pub raw_finish_reason: Option<&'a str>,
}

/// `finalizeSuspiciousEmptyModelResult`: the error the original always throws, a provider
/// business error recovered from the metadata or the suspicious empty error.
pub fn finalize_suspicious_empty_model_result(
    input: FinalizeSuspiciousEmptyModelResultInput<'_>,
) -> CoreError {
    if let Some(provider_business_error) = try_create_provider_business_model_error_from_metadata(
        input.provider_metadata,
        Some(input.model),
    ) {
        return provider_business_error;
    }

    create_suspicious_empty_model_result_error(
        input.finish_reason,
        input.raw_finish_reason,
        Some(input.model),
    )
}

/// `tryCreateProviderBusinessModelErrorFromMetadata`: an adapter sometimes turns a business
/// error into an empty finish with zero usage, which core first reports as suspicious empty;
/// the provider code (3007 for example) is recovered from the metadata before the anomaly
/// guard, so the UI shows the business error's text.
pub fn try_create_provider_business_model_error_from_metadata(
    provider_metadata: Option<&Map<String, Value>>,
    model: Option<ModelErrorModel<'_>>,
) -> Option<CoreError> {
    let failure = find_provider_business_failure_in_metadata(provider_metadata)?;

    let mut context = Map::new();
    if let Some(model) = model {
        context.insert("modelId".to_string(), json!(model.model_id));
        context.insert("providerId".to_string(), json!(model.provider_id));
    }
    if let Some(provider_code) = failure.provider_code.filter(|code| !code.is_empty()) {
        context.insert("providerCode".to_string(), json!(provider_code));
    }
    context.insert("source".to_string(), json!("provider"));
    if let Some(summary) = failure.response_body_summary {
        context.insert("responseBodySummary".to_string(), Value::Object(summary));
    }
    Some(create_core_error(
        CoreErrorType::ModelError,
        &failure.message,
        Some(CreateCoreErrorOptions {
            context: Some(context),
            recoverable: Some(true),
            retryable: Some(false),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// `isNonStopFinish`.
fn is_non_stop_finish(finish_reason: Option<&str>) -> bool {
    let normalized =
        finish_reason.map(|reason| reason.trim_matches(is_js_whitespace).to_lowercase());
    !matches!(
        normalized.as_deref(),
        Some("stop" | "tool-calls" | "tool_calls")
    )
}

/// `isZeroUsage`.
fn is_zero_usage(usage: Option<&ModelUsage>) -> bool {
    let Some(usage) = usage else {
        return true;
    };
    let total = usage.total_tokens.unwrap_or_else(|| {
        usage.input_tokens.unwrap_or(0)
            + usage.output_tokens.unwrap_or(0)
            + usage.cache_read_tokens.unwrap_or(0)
            + usage.cache_write_tokens.unwrap_or(0)
            + usage.reasoning_tokens.unwrap_or(0)
    });
    total == 0
}

/// `normalizeStreamError`: a provider business error, the error itself, or an `Error` carrying
/// the value as text.
pub fn normalize_stream_error(error: &Value) -> RuntimeError {
    if let Some(provider_business_error) = create_core_error_from_provider_business_like(error) {
        return RuntimeError::from(provider_business_error);
    }

    if let Some(record) = error.as_object()
        && let (Some(name), Some(message)) = (
            record.get("name").and_then(Value::as_str),
            record.get("message").and_then(Value::as_str),
        )
    {
        let mut thrown = RuntimeError::named(name, message);
        if let (RuntimeError::Thrown(thrown), Some(code)) =
            (&mut thrown, record.get("code").and_then(Value::as_str))
        {
            thrown.code = Some(code.to_string());
        }
        return thrown;
    }

    RuntimeError::new(match error {
        Value::String(text) => text.clone(),
        _ => to_string(error),
    })
}

/// `MODEL_CONTEXT_EXCEEDED_MARKERS`.
fn model_context_exceeded_markers() -> [&'static str; 7] {
    [
        CoreErrorType::ModelContextExceeded.as_str(),
        ModelErrorCode::ModelContextExceeded.as_str(),
        "context_exceeded",
        "context_length_exceeded",
        "context_window_exceeded",
        "model_context_window_exceeded",
        "prompt_too_long",
    ]
}

/// `MODEL_MEDIA_TOO_LARGE_MARKERS`.
const MODEL_MEDIA_TOO_LARGE_MARKERS: [&str; 4] = [
    "media_too_large",
    "media_payload_too_large",
    "image_too_large",
    "document_too_large",
];

/// `record.cause ?? record.lastError ?? record.error`.
fn next_in_chain(record: &Map<String, Value>) -> Option<&Value> {
    ["cause", "lastError", "error"]
        .into_iter()
        .find_map(|key| record.get(key).filter(|value| !value.is_null()))
}

/// `isModelContextExceededError`: the error or one of its first six causes reports a context
/// overflow.
pub fn is_model_context_exceeded_error(error: &Value) -> bool {
    let mut current = Some(error);
    let mut seen: HashSet<*const Value> = HashSet::new();

    for _depth in 0..=6 {
        let Some(value) = current.filter(|value| !value.is_null()) else {
            return false;
        };
        if !value.is_object() && !value.is_array() {
            return false;
        }
        if !seen.insert(value as *const Value) {
            return false;
        }
        let Some(record) = value.as_object() else {
            return false;
        };

        if record.contains_key("type")
            && record.contains_key("code")
            && string_property(record, "type") == Some(CoreErrorType::ModelContextExceeded.as_str())
        {
            return true;
        }

        if is_model_context_exceeded_marker(string_property(record, "type"))
            || is_model_context_exceeded_marker(string_property(record, "code"))
            || is_model_context_exceeded_marker(string_property(record, "reason"))
            || is_model_context_exceeded_marker(string_property(record, "stopReason"))
            || is_model_context_exceeded_message(string_property(record, "message"))
        {
            return true;
        }

        let context = record
            .get("context")
            .filter(|context| is_plain_record(context))
            .and_then(Value::as_object);
        if let Some(context) = context
            && (is_model_context_exceeded_marker(string_property(context, "type"))
                || is_model_context_exceeded_marker(string_property(context, "code"))
                || is_model_context_exceeded_marker(string_property(context, "reason")))
        {
            return true;
        }

        current = next_in_chain(record);
    }

    false
}

/// `isModelContextExceededMarker`.
pub fn is_model_context_exceeded_marker(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        let value = value.trim_matches(is_js_whitespace).to_lowercase();
        model_context_exceeded_markers().contains(&value.as_str())
    })
}

/// `isModelMediaTooLargeError`: the error or one of its first six causes reports media too
/// large.
pub fn is_model_media_too_large_error(error: &Value) -> bool {
    let mut current = Some(error);
    let mut seen: HashSet<*const Value> = HashSet::new();

    for _depth in 0..=6 {
        let Some(value) = current.filter(|value| !value.is_null()) else {
            return false;
        };
        if !value.is_object() && !value.is_array() {
            return false;
        }
        if !seen.insert(value as *const Value) {
            return false;
        }
        let Some(record) = value.as_object() else {
            return false;
        };

        if is_model_media_too_large_marker(string_property(record, "type"))
            || is_model_media_too_large_marker(string_property(record, "code"))
            || is_model_media_too_large_marker(string_property(record, "reason"))
            || is_model_media_too_large_message(string_property(record, "message"))
        {
            return true;
        }

        let context = record
            .get("context")
            .filter(|context| is_plain_record(context))
            .and_then(Value::as_object);
        if let Some(context) = context
            && (is_model_media_too_large_marker(string_property(context, "type"))
                || is_model_media_too_large_marker(string_property(context, "code"))
                || is_model_media_too_large_marker(string_property(context, "reason")))
        {
            return true;
        }

        current = next_in_chain(record);
    }

    false
}

/// `isModelMediaTooLargeMarker`.
fn is_model_media_too_large_marker(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        let value = value.trim_matches(is_js_whitespace).to_lowercase();
        MODEL_MEDIA_TOO_LARGE_MARKERS.contains(&value.as_str())
    })
}

/// `isModelContextExceededMessage`.
fn is_model_context_exceeded_message(value: Option<&str>) -> bool {
    let message = value
        .map(|value| value.trim_matches(is_js_whitespace).to_lowercase())
        .unwrap_or_default();
    if message.is_empty() {
        return false;
    }
    (message.contains("context") && message.contains("exceed"))
        || (message.contains("context") && message.contains("too long"))
        || (message.contains("prompt") && message.contains("too long"))
}

/// `isModelMediaTooLargeMessage`.
fn is_model_media_too_large_message(value: Option<&str>) -> bool {
    let message = value
        .map(|value| value.trim_matches(is_js_whitespace).to_lowercase())
        .unwrap_or_default();
    if message.is_empty() {
        return false;
    }
    (message.contains("media") || message.contains("image") || message.contains("document"))
        && (message.contains("too large") || message.contains("exceed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core(error: &CoreError) -> Value {
        json!({
            "type": error.type_.as_str(),
            "code": error.code,
            "message": error.message,
            "context": error.context,
            "recoverable": error.recoverable,
            "retryable": error.retryable,
        })
    }

    fn same(actual: Value, expected: &str) {
        assert_eq!(to_string(&actual), expected);
    }

    const MODEL: ModelErrorModel<'static> = ModelErrorModel {
        model_id: "m",
        provider_id: "p",
    };

    // Every expected value below is printed by the original: lanes/t6/batch2_probe.ts.

    #[test]
    fn finish_reasons() {
        assert_eq!(read_raw_finish_reason(None), None);
        assert_eq!(
            read_raw_finish_reason(json!({"rawFinishReason": "length"}).as_object()).as_deref(),
            Some("length")
        );
        assert_eq!(
            read_raw_finish_reason(json!({"rawFinishReason": 3}).as_object()),
            None
        );
        assert!(!is_context_exceeded_finish_reason(Some("stop"), None));
        assert!(is_context_exceeded_finish_reason(
            Some(" Context_Length_Exceeded "),
            None
        ));
        assert!(is_context_exceeded_finish_reason(
            None,
            Some("prompt_too_long")
        ));
        assert!(is_context_exceeded_finish_reason(
            Some("MODEL_CONTEXT_EXCEEDED"),
            None
        ));
    }

    #[test]
    fn context_errors() {
        same(
            core(&create_model_context_exceeded_finish_error(
                ModelContextExceededFinishErrorInput {
                    finish_reason: Some("length"),
                    raw_finish_reason: None,
                },
            )),
            r#"{"type":"model_context_exceeded","code":"MODEL_CONTEXT_EXCEEDED","message":"Model request exceeded the provider context window.","context":{"finishReason":"length"},"recoverable":true,"retryable":true}"#,
        );
        same(
            core(&create_compact_rapid_refill_error(
                CompactRapidRefillErrorInput {
                    consecutive_rapid_refills: 3,
                    max_consecutive_rapid_refills: 3,
                    tool_turn_threshold: 2,
                    tool_turns_since_compact: 1,
                },
            )),
            r#"{"type":"model_context_exceeded","code":"MODEL_CONTEXT_EXCEEDED","message":"Autocompact stopped because the context refilled within fewer than 2 tool turns after compaction 3 times in a row. A file or tool output may be too large. Read it in smaller chunks, or start a new session.","context":{"consecutiveRapidRefills":3,"maxConsecutiveRapidRefills":3,"reason":"compact_rapid_refill_breaker","toolTurnsSinceCompact":1,"toolTurnThreshold":2},"recoverable":true,"retryable":true}"#,
        );
    }

    #[test]
    fn suspicious_empty_results() {
        let usage = |value: Value| -> ModelUsage { serde_json::from_value(value).expect("usage") };
        assert!(is_suspicious_empty_model_result(Some("length"), 0, 0, None));
        assert!(!is_suspicious_empty_model_result(Some("stop"), 0, 0, None));
        assert!(!is_suspicious_empty_model_result(
            Some(" Tool_Calls "),
            0,
            0,
            None
        ));
        assert!(is_suspicious_empty_model_result(
            None,
            0,
            0,
            Some(&usage(json!({"inputTokens": 0, "outputTokens": 0})))
        ));
        assert!(!is_suspicious_empty_model_result(
            None,
            0,
            0,
            Some(&usage(json!({"inputTokens": 5})))
        ));
        assert!(is_suspicious_empty_model_result(
            None,
            0,
            0,
            Some(&usage(json!({"totalTokens": 0, "inputTokens": 5})))
        ));
        assert!(!is_suspicious_empty_model_result(Some("other"), 1, 0, None));
        assert!(!is_suspicious_empty_model_result(Some("other"), 0, 1, None));
        same(
            core(&create_suspicious_empty_model_result_error(
                None,
                Some("x"),
                Some(MODEL),
            )),
            r#"{"type":"model_error","code":"MODEL_ERROR","message":"Model returned no text, no tool calls, and no usage before completing the turn.","context":{"modelId":"m","providerId":"p","rawFinishReason":"x","reason":"empty_model_response","source":"provider","suspiciousEmpty":true},"recoverable":true,"retryable":true}"#,
        );
        same(
            core(&create_suspicious_empty_model_result_error(
                Some("other"),
                None,
                None,
            )),
            r#"{"type":"model_error","code":"MODEL_ERROR","message":"Model returned no text, no tool calls, and no usage before completing the turn.","context":{"finishReason":"other","reason":"empty_model_response","source":"provider","suspiciousEmpty":true},"recoverable":true,"retryable":true}"#,
        );
    }

    #[test]
    fn diagnostics() {
        let metadata = json!({"b": 1, "a": {"success": false, "msg": "busy", "code": 1305}});
        same(
            Value::Object(build_suspicious_empty_diagnostics(
                SuspiciousEmptyDiagnosticsInput {
                    finish_reason: None,
                    provider_metadata: metadata.as_object(),
                    raw_finish_reason: Some("r"),
                    outbound_header_keys: None,
                    rest: None,
                },
            )),
            r#"{"finishReason":null,"rawFinishReason":"r","outboundHeaderKeys":[],"providerMetadataKeys":["b","a"],"providerBusinessCodeFromMetadata":"1305","providerBusinessMessageFromMetadata":"busy","responseBodySummaryFromMetadata":{"success":false,"msg":"busy","code":1305}}"#,
        );
        let keys = ["x-a".to_string()];
        same(
            Value::Object(build_suspicious_empty_diagnostics(
                SuspiciousEmptyDiagnosticsInput {
                    finish_reason: Some("f"),
                    provider_metadata: None,
                    raw_finish_reason: None,
                    outbound_header_keys: Some(&keys),
                    rest: None,
                },
            )),
            r#"{"finishReason":"f","rawFinishReason":null,"outboundHeaderKeys":["x-a"],"providerMetadataKeys":[],"providerBusinessCodeFromMetadata":null,"providerBusinessMessageFromMetadata":null,"responseBodySummaryFromMetadata":null}"#,
        );
    }

    #[test]
    fn finalized_and_business_errors() {
        let suspicious = r#"{"type":"model_error","code":"MODEL_ERROR","message":"Model returned no text, no tool calls, and no usage before completing the turn.","context":{"finishReason":"other","modelId":"m","providerId":"p","reason":"empty_model_response","source":"provider","suspiciousEmpty":true},"recoverable":true,"retryable":true}"#;
        let ok = json!({"ok": true});
        let plan = json!({"zai": {"code": 3007, "message": "plan"}});
        let cases = [
            (None, suspicious),
            (ok.as_object(), suspicious),
            (
                plan.as_object(),
                r#"{"type":"model_error","code":"MODEL_ERROR","message":"plan","context":{"modelId":"m","providerId":"p","providerCode":"3007","source":"provider","responseBodySummary":{"code":3007,"message":"plan"}},"recoverable":true,"retryable":false}"#,
            ),
        ];
        for (metadata, expected) in cases {
            same(
                core(&finalize_suspicious_empty_model_result(
                    FinalizeSuspiciousEmptyModelResultInput {
                        finish_reason: Some("other"),
                        model: MODEL,
                        provider_metadata: metadata,
                        raw_finish_reason: None,
                    },
                )),
                expected,
            );
        }
        assert!(
            try_create_provider_business_model_error_from_metadata(
                json!({"ok": 1}).as_object(),
                None
            )
            .is_none()
        );
        let failing = json!({"e": {"success": false}});
        same(
            core(
                &try_create_provider_business_model_error_from_metadata(
                    failing.as_object(),
                    Some(MODEL),
                )
                .expect("an error"),
            ),
            r#"{"type":"model_error","code":"MODEL_ERROR","message":"Provider returned a business error.","context":{"modelId":"m","providerId":"p","source":"provider","responseBodySummary":{"success":false}},"recoverable":true,"retryable":false}"#,
        );
    }

    #[test]
    fn normalized_stream_errors() {
        let shape = |error: RuntimeError| -> (String, String, Option<String>) {
            let core_type = match &error {
                RuntimeError::Thrown(thrown) => thrown
                    .core
                    .as_ref()
                    .map(|core| core.type_.as_str().to_string()),
                RuntimeError::Cancelled(_) => None,
            };
            (error.name().to_string(), error.message(), core_type)
        };
        assert_eq!(
            shape(normalize_stream_error(&json!("boom"))),
            ("Error".to_string(), "boom".to_string(), None)
        );
        assert_eq!(
            shape(normalize_stream_error(&json!(42))),
            ("Error".to_string(), "42".to_string(), None)
        );
        assert_eq!(
            shape(normalize_stream_error(&Value::Null)),
            ("Error".to_string(), "null".to_string(), None)
        );
        assert_eq!(
            shape(normalize_stream_error(&json!({"reason": "x"}))),
            ("Error".to_string(), "{\"reason\":\"x\"}".to_string(), None)
        );
        assert_eq!(
            shape(normalize_stream_error(
                &json!({"isProviderBusinessError": true, "message": "quota", "code": 1113})
            )),
            (
                "Error".to_string(),
                "quota".to_string(),
                Some("model_error".to_string())
            )
        );
    }

    #[test]
    fn error_walks() {
        let cases = [
            (
                json!({"type": "model_context_exceeded", "code": "MODEL_CONTEXT_EXCEEDED", "message": "m"}),
                true,
                false,
            ),
            (json!({"code": " Context_Window_Exceeded "}), true, false),
            (json!({"stopReason": "prompt_too_long"}), true, false),
            (
                json!({"message": "This model's maximum context length was exceeded"}),
                true,
                false,
            ),
            (json!({"message": "Prompt is too long"}), true, false),
            (
                json!({"context": {"reason": "context_exceeded"}}),
                true,
                false,
            ),
            (
                json!({"cause": {"lastError": {"error": {"code": "context_length_exceeded"}}}}),
                true,
                false,
            ),
            (
                json!({"cause": {"cause": {"cause": {"cause": {"cause": {"cause": {"cause": {"code": "prompt_too_long"}}}}}}}}),
                false,
                false,
            ),
            (json!({"type": "image_too_large"}), false, true),
            (json!({"message": "Image exceeds the limit"}), false, true),
            (
                json!({"context": {"code": "media_payload_too_large"}}),
                false,
                true,
            ),
            (json!("context exceeded"), false, false),
            (
                json!({"cause": null, "lastError": {"reason": "document_too_large"}}),
                false,
                true,
            ),
        ];
        for (error, context, media) in cases {
            assert_eq!(is_model_context_exceeded_error(&error), context, "{error}");
            assert_eq!(is_model_media_too_large_error(&error), media, "{error}");
        }
    }
}
