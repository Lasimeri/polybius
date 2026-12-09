//! Port of `apps/zcode-cli/packages/core/src/errors/error-payload.ts`: the projection of a thrown
//! error (a chain of records linked by `cause`, `lastError` or `error`) into the message, code,
//! detail, underlying error and attribution that events, telemetry and the model see.
//!
//! Differences from the original:
//! - The thrown value (`error: unknown`) is its record view, a `serde_json::Value`: an object is
//!   a record, anything else is not. A JSON tree has no cycles, so the original's `WeakSet` of
//!   seen records (and its `next === current` check) has nothing to find; the depth limit of 12
//!   stays. [`error_payload_record`] builds that view of a Rust error chain (`CoreError` with its
//!   type, code, context, recoverable and retryable flags; any other error with its message),
//!   which the original gets for free from property access on the thrown object.
//! - `ExecutionErrorPayloadProjection` declares its fields in the order the original builds the
//!   object (attribution, code, message, detail, underlying message, underlying detail), which
//!   is the order a serialized projection shows.
//! - The optional `fallbackMessage` parameters are `Option<&str>` (`None`: "Turn execution
//!   failed").
//!
//! Every expected value in the tests is pinned by `lanes/t8/step3_probe.ts`.

use std::error::Error;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_contracts::errors::index::CoreError;
use zc_contracts::events::session_events::{
    ErrorAttribution, ErrorAttributionSource, ErrorAttributionTransport,
};
use zc_contracts::telemetry::index::{ModelApiErrorPhase, ModelFailureExceptionKind};
use zc_json::number::{is_js_whitespace, to_js_string};

/// The fallback message of both projections.
const DEFAULT_FALLBACK_MESSAGE: &str = "Turn execution failed";

/// How deep a cause chain is followed.
const MAX_ERROR_PAYLOAD_DEPTH: usize = 12;

/// `ExecutionErrorPayloadProjection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionErrorPayloadProjection {
    /// `attribution`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<ErrorAttribution>,
    /// `code`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// `message`
    pub message: String,
    /// `detail`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// `underlyingErrorMessage`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlying_error_message: Option<String>,
    /// `underlyingErrorDetail`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlying_error_detail: Option<String>,
}

/// `ErrorPayloadRole`: a record that only wraps the real failure says `wrapper`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ErrorPayloadRole {
    /// `"primary"`
    #[serde(rename = "primary")]
    Primary,
    /// `"wrapper"`
    #[serde(rename = "wrapper")]
    Wrapper,
}

impl ErrorPayloadRole {
    /// The role's string.
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorPayloadRole::Primary => "primary",
            ErrorPayloadRole::Wrapper => "wrapper",
        }
    }
}

/// `withErrorPayloadRole(context, role)`: `{ ...context, errorPayloadRole: role }`.
pub fn with_error_payload_role(
    context: Option<&Map<String, Value>>,
    role: ErrorPayloadRole,
) -> Map<String, Value> {
    let mut out = context.cloned().unwrap_or_default();
    out.insert(
        "errorPayloadRole".to_string(),
        Value::String(role.as_str().to_string()),
    );
    out
}

/// `ErrorPayloadFrame`: what one record of the chain says.
#[derive(Debug, Clone, Default)]
struct ErrorPayloadFrame<'a> {
    code: Option<String>,
    context: Option<&'a Map<String, Value>>,
    context_code: Option<String>,
    detail: Option<String>,
    is_wrapper: bool,
    message: Option<String>,
    original_message: Option<String>,
    retryable: Option<bool>,
}

/// `selectExecutionErrorMessage(error, fallbackMessage?)`: the original (unsanitized) message
/// of the primary record.
pub fn select_execution_error_message(error: &Value, fallback_message: Option<&str>) -> String {
    let fallback_message = fallback_message.unwrap_or(DEFAULT_FALLBACK_MESSAGE);
    let frames = collect_error_payload_frames(error);
    select_primary_error_frame(&frames)
        .and_then(|frame| frame.original_message.clone())
        .or_else(|| read_original_text(Some(&Value::String(fallback_message.to_string()))))
        .unwrap_or_else(|| fallback_message.to_string())
}

/// `projectExecutionErrorPayload(error, fallbackMessage?)`.
pub fn project_execution_error_payload(
    error: &Value,
    fallback_message: Option<&str>,
) -> ExecutionErrorPayloadProjection {
    let fallback_message = fallback_message.unwrap_or(DEFAULT_FALLBACK_MESSAGE);
    let frames = collect_error_payload_frames(error);
    let primary_frame = select_primary_error_frame(&frames);
    let message = primary_frame
        .and_then(|frame| frame.message.clone())
        .or_else(|| sanitize_text(Some(fallback_message)))
        .unwrap_or_else(|| fallback_message.to_string());
    let code = select_error_code(primary_frame, &frames);
    let detail = build_error_detail(&frames, &message);
    // Keep the raw message and detail of the deepest record that is not a wrapper, so that
    // UI telemetry can find the concrete cause; neither the joined detail nor the error
    // handling changes.
    let underlying_frame = frames
        .iter()
        .rev()
        .find(|frame| !frame.is_wrapper)
        .or_else(|| frames.last());
    let attribution = project_error_attribution(&frames);

    ExecutionErrorPayloadProjection {
        attribution,
        code,
        message,
        detail,
        underlying_error_message: underlying_frame.and_then(|frame| frame.message.clone()),
        underlying_error_detail: underlying_frame.and_then(|frame| frame.detail.clone()),
    }
}

/// `projectErrorAttribution(frames)`.
fn project_error_attribution(frames: &[ErrorPayloadFrame<'_>]) -> Option<ErrorAttribution> {
    let contexts: Vec<&Map<String, Value>> =
        frames.iter().filter_map(|frame| frame.context).collect();
    let reason = select_context_text(&contexts, &["reason"]);
    let error_phase = select_error_phase(&contexts);
    let exception_kind = select_exception_kind(&contexts);
    let provider_id = select_context_text(&contexts, &["providerId", "provider"]);
    let model_id = select_context_text(&contexts, &["modelId", "model"]);
    let provider_kind = select_context_text(&contexts, &["providerKind"]);
    let transport = select_transport(&contexts);
    let status_code = select_status_code(&contexts);
    let provider_error_code = select_context_code(&contexts, &["providerCode"]).or_else(|| {
        frames
            .iter()
            .filter_map(|frame| frame.code.as_deref())
            .find(|code| !code.is_empty() && code.bytes().all(|byte| byte.is_ascii_digit()))
            .map(str::to_string)
    });
    let retryable =
        select_context_boolean(&contexts, "retryable").or_else(|| select_frame_retryable(frames));
    let source = select_source(&contexts);

    let attribution = ErrorAttribution {
        source,
        reason,
        error_phase,
        exception_kind,
        provider_id,
        model_id,
        provider_kind,
        transport,
        status_code,
        provider_error_code,
        retryable,
        ..ErrorAttribution::default()
    };

    (attribution != ErrorAttribution::default()).then_some(attribution)
}

/// `selectErrorPhase(contexts)`.
fn select_error_phase(contexts: &[&Map<String, Value>]) -> Option<ModelApiErrorPhase> {
    match select_context_text(contexts, &["errorPhase"]).as_deref() {
        Some("prepare") => Some(ModelApiErrorPhase::Prepare),
        Some("configuration") => Some(ModelApiErrorPhase::Configuration),
        Some("connect") => Some(ModelApiErrorPhase::Connect),
        Some("response") => Some(ModelApiErrorPhase::Response),
        Some("stream") => Some(ModelApiErrorPhase::Stream),
        Some("parse") => Some(ModelApiErrorPhase::Parse),
        Some("validation") => Some(ModelApiErrorPhase::Validation),
        Some("unhandled") => Some(ModelApiErrorPhase::Unhandled),
        _ => None,
    }
}

/// `selectExceptionKind(contexts)`.
fn select_exception_kind(contexts: &[&Map<String, Value>]) -> Option<ModelFailureExceptionKind> {
    match select_context_text(contexts, &["exceptionKind"]).as_deref() {
        Some("api_call") => Some(ModelFailureExceptionKind::ApiCall),
        Some("generic") => Some(ModelFailureExceptionKind::Generic),
        Some("protocol") => Some(ModelFailureExceptionKind::Protocol),
        Some("provider_business") => Some(ModelFailureExceptionKind::ProviderBusiness),
        Some("transport") => Some(ModelFailureExceptionKind::Transport),
        Some("type_error") => Some(ModelFailureExceptionKind::TypeError),
        Some("validation") => Some(ModelFailureExceptionKind::Validation),
        _ => None,
    }
}

/// `selectContextText(contexts, keys)`: the first usable text, context by context.
fn select_context_text(contexts: &[&Map<String, Value>], keys: &[&str]) -> Option<String> {
    for context in contexts {
        for key in keys {
            if let Some(value) = sanitize_attribution_text(context.get(*key)) {
                return Some(value);
            }
        }
    }
    None
}

/// `selectContextCode(contexts, keys)`.
fn select_context_code(contexts: &[&Map<String, Value>], keys: &[&str]) -> Option<String> {
    for context in contexts {
        for key in keys {
            if let Some(value) = read_code(context.get(*key)) {
                return sanitize_attribution_text(Some(&Value::String(value)));
            }
        }
    }
    None
}

/// `selectContextBoolean(contexts, key)`.
fn select_context_boolean(contexts: &[&Map<String, Value>], key: &str) -> Option<bool> {
    contexts
        .iter()
        .find_map(|context| context.get(key).and_then(Value::as_bool))
}

/// `selectFrameRetryable(frames)`.
fn select_frame_retryable(frames: &[ErrorPayloadFrame<'_>]) -> Option<bool> {
    frames
        .iter()
        .find(|frame| !frame.is_wrapper && frame.retryable.is_some())
        .and_then(|frame| frame.retryable)
}

/// `selectStatusCode(contexts)`: `statusCode ?? status`, an integer from 100 to 599.
fn select_status_code(contexts: &[&Map<String, Value>]) -> Option<i64> {
    for context in contexts {
        let value = nullish_get(context, "statusCode").or_else(|| nullish_get(context, "status"));
        if let Some(number) = value.and_then(Value::as_f64)
            && number.is_finite()
            && number.fract() == 0.0
            && (100.0..=599.0).contains(&number)
        {
            // An integer from 100 to 599 converts exactly.
            return Some(number as i64);
        }
    }
    None
}

/// `selectTransport(contexts)`.
fn select_transport(contexts: &[&Map<String, Value>]) -> Option<ErrorAttributionTransport> {
    match select_context_text(contexts, &["transport"]).as_deref() {
        Some("http") => Some(ErrorAttributionTransport::Http),
        Some("sse") => Some(ErrorAttributionTransport::Sse),
        Some("websocket") => Some(ErrorAttributionTransport::Websocket),
        _ => None,
    }
}

/// `selectSource(contexts)`.
fn select_source(contexts: &[&Map<String, Value>]) -> Option<ErrorAttributionSource> {
    match select_context_text(contexts, &["source"]).as_deref() {
        Some("provider") => Some(ErrorAttributionSource::Provider),
        Some("runtime") => Some(ErrorAttributionSource::Runtime),
        Some("tool") => Some(ErrorAttributionSource::Tool),
        Some("network") => Some(ErrorAttributionSource::Network),
        _ => None,
    }
}

/// `sanitizeAttributionText(value)`: the trimmed text, at most 160 UTF-16 units.
fn sanitize_attribution_text(value: Option<&Value>) -> Option<String> {
    let text = read_string(value)?;
    if zc_json::utf16::len(&text) <= 160 {
        return Some(text);
    }
    Some(zc_json::utf16::slice(&text, 0, 160))
}

/// `collectErrorPayloadFrames(error)`: the records of the chain, at most 12.
fn collect_error_payload_frames(error: &Value) -> Vec<ErrorPayloadFrame<'_>> {
    let mut frames = Vec::new();
    let mut current = error;

    for _depth in 0..MAX_ERROR_PAYLOAD_DEPTH {
        let Some(record) = current.as_object() else {
            break;
        };
        frames.push(to_error_payload_frame(record));

        let next = nullish_get(record, "cause")
            .or_else(|| nullish_get(record, "lastError"))
            .or_else(|| nullish_get(record, "error"));
        let Some(next) = next.filter(|next| is_truthy(next)) else {
            break;
        };
        current = next;
    }

    frames
}

/// `toErrorPayloadFrame(entry)`.
fn to_error_payload_frame(entry: &Map<String, Value>) -> ErrorPayloadFrame<'_> {
    let context = entry.get("context").and_then(Value::as_object);
    let original_message = read_original_text(entry.get("message"));
    let message = sanitize_text(original_message.as_deref());
    let role = read_error_payload_role(entry.get("errorPayloadRole")).or_else(|| {
        read_error_payload_role(context.and_then(|context| context.get("errorPayloadRole")))
    });
    let code = read_code(entry.get("providerCode"))
        .or_else(|| read_code(context.and_then(|context| context.get("providerCode"))))
        .or_else(|| read_code(entry.get("code")));
    let context_code = read_code(context.and_then(|context| context.get("code")));
    let detail = sanitize_text(read_string(entry.get("detail")).as_deref())
        .or_else(|| sanitize_text(read_string(entry.get("errorDetails")).as_deref()))
        .or_else(|| sanitize_text(read_string(entry.get("details")).as_deref()));
    let is_wrapper = role == Some(ErrorPayloadRole::Wrapper);
    let retryable = entry.get("retryable").and_then(Value::as_bool);

    ErrorPayloadFrame {
        code,
        context,
        context_code,
        detail,
        is_wrapper,
        message,
        original_message,
        retryable,
    }
}

/// `selectPrimaryErrorFrame(frames)`: the first record with a message that is not a wrapper,
/// else the first with a message.
fn select_primary_error_frame<'f, 'a>(
    frames: &'f [ErrorPayloadFrame<'a>],
) -> Option<&'f ErrorPayloadFrame<'a>> {
    frames
        .iter()
        .find(|frame| frame.message.is_some() && !frame.is_wrapper)
        .or_else(|| frames.iter().find(|frame| frame.message.is_some()))
}

/// `selectErrorCode(primaryFrame, frames)`.
fn select_error_code(
    primary_frame: Option<&ErrorPayloadFrame<'_>>,
    frames: &[ErrorPayloadFrame<'_>],
) -> Option<String> {
    let primary_candidates = match primary_frame {
        Some(frame) if frame.is_wrapper => [frame.context_code.as_ref(), frame.code.as_ref()],
        Some(frame) => [frame.code.as_ref(), frame.context_code.as_ref()],
        None => [None, None],
    };
    primary_candidates
        .into_iter()
        .chain(
            frames
                .iter()
                .filter(|frame| !frame.is_wrapper)
                .map(|frame| frame.code.as_ref()),
        )
        .chain(frames.iter().map(|frame| frame.context_code.as_ref()))
        .chain(frames.iter().map(|frame| frame.code.as_ref()))
        .flatten()
        .find(|code| !code.is_empty())
        .cloned()
}

/// `buildErrorDetail(frames, message)`: every distinct message, detail and context line of
/// the chain except the projected message, one per line.
fn build_error_detail(frames: &[ErrorPayloadFrame<'_>], message: &str) -> Option<String> {
    let detail_lines: Vec<String> = unique_strings(frames.iter().flat_map(|frame| {
        [
            frame.message.clone(),
            frame.detail.clone(),
            format_context_detail(frame.context),
        ]
    }))
    .into_iter()
    .filter(|line| line != message)
    .collect();

    (!detail_lines.is_empty()).then(|| detail_lines.join("\n"))
}

/// `formatContextDetail(context)`.
fn format_context_detail(context: Option<&Map<String, Value>>) -> Option<String> {
    let context = context?;

    let detail_parts: Vec<String> = [
        format_context_part(
            "provider",
            nullish_get(context, "providerId").or_else(|| context.get("provider")),
        ),
        format_context_part("provider_code", context.get("providerCode")),
        format_context_part(
            "model",
            nullish_get(context, "modelId").or_else(|| context.get("model")),
        ),
        format_context_part("request", context.get("requestId")),
        format_context_part("code", context.get("code")),
        format_context_part("reason", context.get("reason")),
        format_context_part(
            "status",
            nullish_get(context, "statusCode").or_else(|| context.get("status")),
        ),
        format_context_part("retryable", context.get("retryable")),
    ]
    .into_iter()
    .flatten()
    .collect();

    (!detail_parts.is_empty()).then(|| detail_parts.join(" "))
}

/// `formatContextPart(label, value)`: `label=value` for a non-blank text (trimmed), a finite
/// number or a boolean.
fn format_context_part(label: &str, value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => {
            let trimmed = text.trim_matches(is_js_whitespace);
            (!trimmed.is_empty()).then(|| format!("{label}={trimmed}"))
        }
        Value::Number(number) => number
            .as_f64()
            .filter(|number| number.is_finite())
            .map(|number| format!("{label}={}", to_js_string(number))),
        Value::Bool(flag) => Some(format!("{label}={flag}")),
        _ => None,
    }
}

/// `readCode(value)`: a non-blank text (trimmed) or a finite non-zero number.
fn read_code(value: Option<&Value>) -> Option<String> {
    if let Some(as_string) = read_string(value) {
        return Some(as_string);
    }
    value
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite() && *number != 0.0)
        .map(to_js_string)
}

/// `readErrorPayloadRole(value)`.
fn read_error_payload_role(value: Option<&Value>) -> Option<ErrorPayloadRole> {
    match value.and_then(Value::as_str) {
        Some("primary") => Some(ErrorPayloadRole::Primary),
        Some("wrapper") => Some(ErrorPayloadRole::Wrapper),
        _ => None,
    }
}

/// `readString(value)`: a string's trimmed text, unless it is blank.
fn read_string(value: Option<&Value>) -> Option<String> {
    let trimmed = value?.as_str()?.trim_matches(is_js_whitespace);
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// `readOriginalText(value)`: a string that is not blank, as it is.
fn read_original_text(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    (!text.trim_matches(is_js_whitespace).is_empty()).then(|| text.to_string())
}

/// `sanitizeText(message)`: whitespace runs (`/\s+/g`) as one space, trimmed, at most 500
/// UTF-16 units (497 and `...` beyond).
fn sanitize_text(message: Option<&str>) -> Option<String> {
    let message = message?;
    let mut collapsed = String::with_capacity(message.len());
    let mut in_whitespace = false;
    for character in message.chars() {
        if is_js_whitespace(character) {
            if !in_whitespace {
                collapsed.push(' ');
            }
            in_whitespace = true;
        } else {
            collapsed.push(character);
            in_whitespace = false;
        }
    }
    let compact = collapsed.trim_matches(is_js_whitespace);
    if compact.is_empty() {
        return None;
    }
    if zc_json::utf16::len(compact) <= 500 {
        return Some(compact.to_string());
    }
    Some(format!("{}...", zc_json::utf16::slice(compact, 0, 497)))
}

/// `uniqueStrings(values)`: the present, non-empty values, each once, in order.
fn unique_strings(values: impl IntoIterator<Item = Option<String>>) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for value in values.into_iter().flatten() {
        if !value.is_empty() && !result.contains(&value) {
            result.push(value);
        }
    }
    result
}

/// `record[key] ?? undefined`: the value unless it is absent or `null`.
fn nullish_get<'a>(record: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    record.get(key).filter(|value| !value.is_null())
}

/// JavaScript truthiness of a JSON value.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The record view of a Rust error chain that the projection reads (what the original reads
/// by property access on the thrown object): a `CoreError` gives `message`, `type`, `code`,
/// `context`, `recoverable`, `retryable` and its `cause`; any other error its `message`
/// (`Display`) and its `source()` as `cause`. The chain is cut after 12 records, as the
/// projection never reads further.
pub fn error_payload_record(error: &(dyn Error + 'static)) -> Value {
    let mut chain: Vec<&(dyn Error + 'static)> = vec![error];
    let mut next = error.source();
    while let Some(cause) = next
        && chain.len() < MAX_ERROR_PAYLOAD_DEPTH
    {
        chain.push(cause);
        next = cause.source();
    }
    let mut record: Option<Value> = None;
    for link in chain.into_iter().rev() {
        let mut entry = Map::new();
        entry.insert("message".to_string(), Value::String(link.to_string()));
        if let Some(core) = link.downcast_ref::<CoreError>() {
            entry.insert(
                "type".to_string(),
                Value::String(core.type_.as_str().to_string()),
            );
            entry.insert("code".to_string(), Value::String(core.code.clone()));
            if let Some(context) = &core.context {
                entry.insert("context".to_string(), Value::Object(context.clone()));
            }
            entry.insert("recoverable".to_string(), Value::Bool(core.recoverable));
            entry.insert("retryable".to_string(), Value::Bool(core.retryable));
        }
        if let Some(cause) = record.take() {
            entry.insert("cause".to_string(), cause);
        }
        record = Some(Value::Object(entry));
    }
    record.unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};

    use super::*;

    fn deep_chain(n: usize) -> Value {
        let mut node = json!({ "message": format!("m{n}") });
        for index in (0..n).rev() {
            node = json!({ "message": format!("m{index}"), "cause": node });
        }
        node
    }

    /// lanes/t8/step3_probe.ts `project.*` and `select.*`.
    #[test]
    fn projections_are_the_originals() {
        let long_text = "word ".repeat(150);
        let long_cut = format!("{}...", &long_text.trim_end()[..497]);
        let r160 = "r".repeat(160);
        let r200 = "r".repeat(200);
        let cases: Vec<(&str, Value, Option<&str>, String, String)> = vec![
                (
                    "undefined",
                    Value::Null,
                    None,
                    r#"{"message":"Turn execution failed"}"#.to_string(),
                    "Turn execution failed".to_string(),
                ),
                (
                    "string",
                    json!("boom"),
                    None,
                    r#"{"message":"Turn execution failed"}"#.to_string(),
                    "Turn execution failed".to_string(),
                ),
                (
                    "plain",
                    json!({ "message": "  boom  \n  x" }),
                    None,
                    r#"{"message":"boom x","underlyingErrorMessage":"boom x"}"#.to_string(),
                    "  boom  \n  x".to_string(),
                ),
                (
                    "fallback_ws",
                    Value::Null,
                    Some("  a \t b  "),
                    r#"{"message":"a b"}"#.to_string(),
                    "  a \t b  ".to_string(),
                ),
                (
                    "fallback_blank",
                    json!({}),
                    Some("   "),
                    r#"{"message":"   "}"#.to_string(),
                    "   ".to_string(),
                ),
                (
                    "wrapper_chain",
                    json!({
                        "message": "Outer",
                        "errorPayloadRole": "wrapper",
                        "code": "OUTER",
                        "context": { "code": "CTX", "providerId": "zai", "modelId": "glm", "statusCode": 429, "retryable": true, "reason": "rate limited", "requestId": "r1" },
                        "cause": { "message": "Inner failure", "code": "1302", "detail": " d  1 ", "retryable": false, "cause": { "message": "deep", "errorDetails": "ed" } }
                    }),
                    None,
                    r#"{"attribution":{"reason":"rate limited","providerId":"zai","modelId":"glm","statusCode":429,"providerErrorCode":"1302","retryable":true},"code":"1302","message":"Inner failure","detail":"Outer\nprovider=zai model=glm request=r1 code=CTX reason=rate limited status=429 retryable=true\nd 1\ndeep\ned","underlyingErrorMessage":"deep","underlyingErrorDetail":"ed"}"#.to_string(),
                    "Inner failure".to_string(),
                ),
                (
                    "context_role",
                    json!({
                        "message": "Wrapped",
                        "context": { "errorPayloadRole": "wrapper", "providerCode": 0, "status": 503, "errorPhase": "stream", "exceptionKind": "transport", "transport": "sse", "source": "provider", "providerKind": "openai" },
                        "lastError": { "message": "Last", "providerCode": 1214, "details": "x" }
                    }),
                    None,
                    r#"{"attribution":{"source":"provider","errorPhase":"stream","exceptionKind":"transport","providerKind":"openai","transport":"sse","statusCode":503,"providerErrorCode":"1214"},"code":"1214","message":"Last","detail":"Wrapped\nprovider_code=0 status=503\nx","underlyingErrorMessage":"Last","underlyingErrorDetail":"x"}"#.to_string(),
                    "Last".to_string(),
                ),
                (
                    "invalid_attr",
                    json!({
                        "message": "Bad",
                        "context": { "statusCode": 99, "errorPhase": "nope", "exceptionKind": "nope", "transport": "tcp", "source": "user", "reason": r200, "retryable": "yes", "code": 7, "provider": "p", "model": "m" },
                        "error": { "message": "Bad" }
                    }),
                    None,
                    format!(
                        r#"{{"attribution":{{"reason":"{r160}","providerId":"p","modelId":"m"}},"code":"7","message":"Bad","detail":"provider=p model=m code=7 reason={r200} status=99 retryable=yes","underlyingErrorMessage":"Bad"}}"#
                    ),
                    "Bad".to_string(),
                ),
                (
                    "falsy_cause",
                    json!({ "message": "A", "cause": "", "lastError": { "message": "B" } }),
                    None,
                    r#"{"message":"A","underlyingErrorMessage":"A"}"#.to_string(),
                    "A".to_string(),
                ),
                (
                    "deep",
                    deep_chain(20),
                    None,
                    r#"{"message":"m0","detail":"m1\nm2\nm3\nm4\nm5\nm6\nm7\nm8\nm9\nm10\nm11","underlyingErrorMessage":"m11"}"#.to_string(),
                    "m0".to_string(),
                ),
                (
                    "long",
                    json!({ "message": long_text, "detail": long_text }),
                    None,
                    format!(
                        r#"{{"message":"{long_cut}","underlyingErrorMessage":"{long_cut}","underlyingErrorDetail":"{long_cut}"}}"#
                    ),
                    long_text.clone(),
                ),
                (
                    "numbers",
                    json!({ "message": "N", "code": 0, "context": { "statusCode": 404.5, "status": 404, "retryable": false, "providerCode": "  " } }),
                    None,
                    r#"{"attribution":{"retryable":false},"message":"N","detail":"status=404.5 retryable=false","underlyingErrorMessage":"N"}"#.to_string(),
                    "N".to_string(),
                ),
                (
                    "no_message",
                    json!({ "code": "C1", "context": { "providerId": "x" }, "cause": { "message": "  " } }),
                    None,
                    r#"{"attribution":{"providerId":"x"},"code":"C1","message":"Turn execution failed","detail":"provider=x"}"#.to_string(),
                    "Turn execution failed".to_string(),
                ),
            ];
        for (name, error, fallback, projection, selected) in cases {
            assert_eq!(
                serde_json::to_string(&project_execution_error_payload(&error, fallback))
                    .expect("projection serializes"),
                projection,
                "{name}"
            );
            assert_eq!(
                select_execution_error_message(&error, fallback),
                selected,
                "{name}"
            );
        }
    }

    /// lanes/t8/step3_probe.ts `project.core_error` / `select.core_error`: a `CoreError`
    /// with a cause, through its record view.
    #[test]
    fn a_core_error_chain_projects_as_the_originals() {
        let mut context = Map::new();
        context.insert("providerId".to_string(), json!("zai"));
        let error = create_core_error(
            CoreErrorType::ToolExecutionFailed,
            "Tool failed",
            Some(CreateCoreErrorOptions {
                cause: Some(Arc::new(std::io::Error::other("root cause"))),
                context: Some(context),
                recoverable: None,
                retryable: Some(true),
            }),
        );
        let record = error_payload_record(&error);
        assert_eq!(
            serde_json::to_string(&project_execution_error_payload(&record, None))
                .expect("projection serializes"),
            r#"{"attribution":{"providerId":"zai","retryable":true},"code":"TOOL_EXECUTION_FAILED","message":"Tool failed","detail":"provider=zai\nroot cause","underlyingErrorMessage":"root cause"}"#
        );
        assert_eq!(select_execution_error_message(&record, None), "Tool failed");
    }

    /// lanes/t8/step3_probe.ts `role.*`.
    #[test]
    fn the_payload_role_is_set_as_the_original_sets_it() {
        assert_eq!(
            serde_json::to_string(&with_error_payload_role(None, ErrorPayloadRole::Wrapper))
                .expect("serializes"),
            r#"{"errorPayloadRole":"wrapper"}"#
        );
        let context = json!({ "a": 1, "errorPayloadRole": "primary", "b": 2 });
        assert_eq!(
            serde_json::to_string(&with_error_payload_role(
                context.as_object(),
                ErrorPayloadRole::Wrapper
            ))
            .expect("serializes"),
            r#"{"a":1,"errorPayloadRole":"wrapper","b":2}"#
        );
    }
}
