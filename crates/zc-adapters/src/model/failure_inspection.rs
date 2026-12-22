//! Port of `apps/zcode-cli/packages/adapters/src/model/failure-inspection.ts` (394 lines): reads
//! status codes, headers, codes and context-overflow signals out of a thrown error.
//!
//! Differences from the TypeScript:
//! - The thrown value is its JSON record (`zc_aisdk::error::AiError::to_json`, or the record of
//!   an adapter error): `name`, `message`, `code`, `statusCode`, `responseHeaders`, `cause`, ...
//!   `APICallError.isInstance` is `name == "AI_APICallError"`, `RetryError.isInstance` is
//!   `name == "AI_RetryError"` (its `lastError` is the last of `errors`).
//! - A JSON tree has no cycles, so the `WeakSet` of seen objects has nothing to stop.
//! - `Headers` objects (the `forEach` form) are already plain records in the JSON form.
//! - Headers are `Vec<(name, value)>` in record order; `Date.now()` is a parameter.

use serde_json::Value;

/// Response headers as a record in insertion order (`Record<string, string>`).
pub type HeaderRecord = Vec<(String, String)>;

fn is_api_call_error(error: &Value) -> bool {
    error.get("name").and_then(Value::as_str) == Some("AI_APICallError")
}

/// `unwrapRetryError`.
pub fn unwrap_retry_error(error: &Value) -> &Value {
    if error.get("name").and_then(Value::as_str) == Some("AI_RetryError") {
        return error
            .get("errors")
            .and_then(Value::as_array)
            .and_then(|errors| errors.last())
            .unwrap_or(error);
    }
    error
}

fn number_property(record: Option<&Value>, key: &str) -> Option<f64> {
    record?.get(key)?.as_f64().filter(|n| n.is_finite())
}

fn string_property<'a>(record: Option<&'a Value>, key: &str) -> Option<&'a str> {
    record?.get(key)?.as_str().filter(|s| !s.is_empty())
}

fn as_record(value: Option<&Value>) -> Option<&Value> {
    value.filter(|v| v.is_object() || v.is_array())
}

fn cause_of(error: &Value) -> Option<&Value> {
    let cause = as_record(Some(error))?.get("cause")?;
    // `cause && cause !== error`: a falsy cause ends the walk.
    let falsy = match cause {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        _ => false,
    };
    if falsy { None } else { Some(cause) }
}

/// `getStatusCode`.
pub fn get_status_code(error: &Value) -> Option<f64> {
    if is_api_call_error(error)
        && let Some(code) = number_property(Some(error), "statusCode")
    {
        return Some(code);
    }
    let record = as_record(Some(error));
    if let Some(code) =
        number_property(record, "statusCode").or_else(|| number_property(record, "status"))
    {
        return Some(code);
    }
    let response = as_record(record.and_then(|r| r.get("response")));
    if let Some(status) =
        number_property(response, "status").or_else(|| number_property(response, "statusCode"))
    {
        return Some(status);
    }
    cause_of(error).and_then(get_status_code)
}

/// `getHttpResponseStatus`.
pub fn get_http_response_status(error: &Value) -> Option<f64> {
    if is_api_call_error(error)
        && let Some(code) = number_property(Some(error), "statusCode")
    {
        return Some(code);
    }
    let record = as_record(Some(error));
    if let Some(status) = number_property(record, "responseStatus") {
        return Some(status);
    }
    let response = as_record(record.and_then(|r| r.get("response")));
    if let Some(status) =
        number_property(response, "status").or_else(|| number_property(response, "statusCode"))
    {
        return Some(status);
    }
    cause_of(error).and_then(get_http_response_status)
}

/// `getApiCallResponseBody`: the parsed body of an API call error (`None` when it is not one,
/// or its body is not JSON).
pub fn get_api_call_response_body(error: &Value) -> Option<Value> {
    if !is_api_call_error(error) {
        return None;
    }
    match error.get("responseBody")? {
        Value::String(text) => serde_json::from_str(text).ok(),
        other => Some(other.clone()),
    }
}

/// `getApiCallErrorData`.
pub fn get_api_call_error_data(error: &Value) -> Option<&Value> {
    if is_api_call_error(error) {
        error.get("data")
    } else {
        None
    }
}

/// `getResponseHeaders`.
pub fn get_response_headers(error: &Value) -> Option<HeaderRecord> {
    if is_api_call_error(error)
        && let Some(headers) = as_string_record(error.get("responseHeaders"))
    {
        return Some(headers);
    }
    let record = as_record(Some(error));
    if let Some(headers) = as_string_record(record.and_then(|r| r.get("responseHeaders")))
        .or_else(|| as_string_record(record.and_then(|r| r.get("headers"))))
    {
        return Some(headers);
    }
    let response = as_record(record.and_then(|r| r.get("response")));
    if let Some(headers) = as_string_record(response.and_then(|r| r.get("headers"))) {
        return Some(headers);
    }
    // The AI SDK or a stream chunk may wrap a ProviderBusinessError in `cause`; when the outer
    // APICallError has no responseHeaders the inner error must still be read.
    cause_of(error).and_then(get_response_headers)
}

/// `getErrorCode`.
pub fn get_error_code(error: &Value) -> Option<String> {
    if let Some(code) = string_property(as_record(Some(error)), "code") {
        return Some(code.to_string());
    }
    cause_of(error).and_then(get_error_code)
}

/// `isAbortFailure`.
pub fn is_abort_failure(error: &Value, abort_signal_aborted: bool) -> bool {
    if abort_signal_aborted {
        return true;
    }
    let record = as_record(Some(error));
    string_property(record, "name") == Some("AbortError")
        || string_property(record, "code") == Some("ABORT_ERR")
}

/// `isTimeoutFailure`.
pub fn is_timeout_failure(error: &Value, code: Option<&str>, status_code: Option<f64>) -> bool {
    if status_code == Some(408.0) {
        return true;
    }
    let normalized_code = code.map(str::to_uppercase);
    if matches!(
        normalized_code.as_deref(),
        Some(
            "ETIMEDOUT"
                | "ETIMEOUT"
                | "UND_ERR_CONNECT_TIMEOUT"
                | "UND_ERR_HEADERS_TIMEOUT"
                | "UND_ERR_BODY_TIMEOUT"
        )
    ) {
        return true;
    }
    let name = string_property(as_record(Some(error)), "name").map(str::to_lowercase);
    matches!(name.as_deref(), Some("timeouterror" | "timeout_error"))
}

/// `isContextExceededFailure`.
pub fn is_context_exceeded_failure(error: &Value) -> bool {
    let record = as_record(Some(error));
    let response_body = get_api_call_response_body(error);
    if is_context_exceeded_code(string_property(record, "code"))
        // A standard response body is first normalized into a ProviderBusinessError, whose real
        // provider code is in providerCode; the outer code is only the wrapper code.
        || is_context_exceeded_code(string_property(record, "providerCode"))
        || is_context_exceeded_code(standard_response_body_code(response_body.as_ref()))
        || is_context_exceeded_message(string_property(record, "message"))
        || is_context_exceeded_message(standard_response_body_message(response_body.as_ref()))
    {
        return true;
    }
    cause_of(error).is_some_and(is_context_exceeded_failure)
}

fn is_context_exceeded_code(value: Option<&str>) -> bool {
    let code = value.map(str::to_lowercase);
    matches!(
        code.as_deref(),
        Some(
            "context_length_exceeded"
                | "context_window_exceeded"
                | "model_context_exceeded"
                | "model_context_window_exceeded"
        )
    )
}

fn is_context_exceeded_message(value: Option<&str>) -> bool {
    let Some(message) = value.map(str::to_lowercase).filter(|m| !m.is_empty()) else {
        return false;
    };
    message == "model_context_window_exceeded"
        || (message.contains("context") && message.contains("exceed"))
        // Some OpenAI-compatible providers report the maximum context length and token counts
        // only in invalid_request text, without the word exceeded.
        || (message.contains("maximum context length")
            && message.contains("tokens")
            && (message.contains("requested") || message.contains("resulted")))
        // These texts of official providers clearly mean the input exceeds the context window;
        // phrase-level matching keeps generic 400/422 or max_tokens errors out.
        || message.contains("prompt is too long")
        || (message.contains("input token count")
            && message.contains("exceed")
            && message.contains("maximum number of tokens allowed"))
        || message.contains("range of input length should be")
        || (message.contains("total message token length")
            && message.contains("exceed")
            && message.contains("model limit"))
}

fn standard_response_body_code(body: Option<&Value>) -> Option<&str> {
    let record = as_record(body);
    let nested_error = as_record(record.and_then(|r| r.get("error")));
    string_property(nested_error, "code").or_else(|| string_property(record, "code"))
}

fn standard_response_body_message(body: Option<&Value>) -> Option<&str> {
    let record = as_record(body);
    let nested_error = as_record(record.and_then(|r| r.get("error")));
    string_property(nested_error, "message").or_else(|| string_property(record, "message"))
}

/// `isProxyFailure`.
pub fn is_proxy_failure(code: Option<&str>) -> bool {
    code.is_some_and(|c| c.to_uppercase().contains("PROXY"))
}

/// `isNetworkFailure`.
pub fn is_network_failure(code: Option<&str>) -> bool {
    let normalized = code.map(str::to_uppercase);
    matches!(
        normalized.as_deref(),
        Some(
            "ECONNRESET"
                | "ECONNREFUSED"
                | "EAI_AGAIN"
                | "ENOTFOUND"
                | "ENETUNREACH"
                | "EHOSTUNREACH"
                | "UND_ERR_SOCKET"
                | "UND_ERR_CONNECT_TIMEOUT"
        )
    )
}

/// `isProviderMarkedRetryable`.
pub fn is_provider_marked_retryable(error: &Value) -> bool {
    as_record(Some(error))
        .and_then(|r| r.get("isRetryable"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// JavaScript `Math.round`.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// `parseRetryAfterMs`; `now_wall_ms` is `Date.now()`.
pub fn parse_retry_after_ms(headers: Option<&HeaderRecord>, now_wall_ms: i64) -> Option<f64> {
    let headers = headers?;
    // Some providers return retry-after together with x-should-retry=false; then retry-after is
    // only diagnostic and must not make the adapter wait.
    if is_should_retry_header_false(headers) {
        return None;
    }

    if let Some(ms) = parse_numeric_header_ms(find_header_value(headers, "retry-after-ms")) {
        return Some(ms);
    }

    let value = find_header_value(headers, "retry-after")?.trim();
    if value.is_empty() {
        return None;
    }

    let seconds = zc_json::number::parse_js_number(value);
    if seconds.is_finite() {
        return Some(js_round(seconds * 1000.0).max(0.0));
    }

    let timestamp = zc_json::date::parse_date(value)?;
    Some(((timestamp - now_wall_ms) as f64).max(0.0))
}

fn find_header_value<'a>(headers: &'a HeaderRecord, name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.to_lowercase() == name)
        .map(|(_, value)| value.as_str())
}

fn is_should_retry_header_false(headers: &HeaderRecord) -> bool {
    let value = find_header_value(headers, "x-should-retry").map(|v| v.trim().to_lowercase());
    matches!(value.as_deref(), Some("false" | "0"))
}

fn parse_numeric_header_ms(value: Option<&str>) -> Option<f64> {
    let value = value.filter(|v| !v.is_empty())?;
    let milliseconds = zc_json::number::parse_js_number(value.trim());
    if milliseconds.is_finite() {
        Some(js_round(milliseconds).max(0.0))
    } else {
        None
    }
}

fn as_string_record(value: Option<&Value>) -> Option<HeaderRecord> {
    let record = value?.as_object()?;
    let entries: HeaderRecord = record
        .iter()
        .filter_map(|(key, value)| value.as_str().map(|v| (key.clone(), v.to_string())))
        .collect();
    if entries.is_empty() {
        None
    } else {
        Some(entries)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_status_headers_and_context_overflow_through_causes() {
        let error = json!({
            "name": "AI_RetryError",
            "errors": [{
                "name": "AI_APICallError",
                "message": "bad",
                "statusCode": 400,
                "responseHeaders": {"retry-after": "2"},
                "responseBody": "{\"error\":{\"code\":\"context_length_exceeded\"}}"
            }]
        });
        let last = unwrap_retry_error(&error);
        assert_eq!(get_status_code(last), Some(400.0));
        assert!(is_context_exceeded_failure(last));
        let headers = get_response_headers(last);
        assert_eq!(parse_retry_after_ms(headers.as_ref(), 0), Some(2000.0));
        let wrapped = json!({"message": "x", "cause": {"code": "ECONNRESET"}});
        assert_eq!(get_error_code(&wrapped).as_deref(), Some("ECONNRESET"));
        assert!(is_network_failure(Some("econnreset")));
        let stop = vec![
            ("retry-after".to_string(), "5".to_string()),
            ("X-Should-Retry".to_string(), "false".to_string()),
        ];
        assert_eq!(parse_retry_after_ms(Some(&stop), 0), None);
    }
}
