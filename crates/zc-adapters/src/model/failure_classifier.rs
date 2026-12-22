//! Port of `apps/zcode-cli/packages/adapters/src/model/failure-classifier.ts` (633 lines): the
//! classification of a thrown model failure.
//!
//! Differences from the TypeScript:
//! - The thrown value is its JSON record (`model_execution::thrown_error_record`); `abortSignal`
//!   is whether the request's token fired. A JSON tree has no cycles, so the `WeakSet` guards
//!   have no Rust form.
//! - `isModelStreamIdleTimeoutError` of a record reads its `code` or `name`, as the TypeScript
//!   does on the error object.
//! - `ProviderBusinessError` instances are rebuilt from their records
//!   ([`provider_business_error_from_record`]).
//! - `unwrapped instanceof Error ? unwrapped.message : ...` is "the record has a string
//!   `message`".

use serde_json::{Map, Value};
use zc_contracts::model::index::{ModelErrorCode, ModelFailureReason, ModelRetryReason};

use super::failure_ai_sdk_provider_error::read_mapped_ai_sdk_provider_business_error;
use super::failure_inspection::{
    get_api_call_response_body, get_error_code, get_response_headers, get_status_code,
    is_abort_failure, is_context_exceeded_failure, is_network_failure,
    is_provider_marked_retryable, is_proxy_failure, is_timeout_failure, parse_retry_after_ms,
    unwrap_retry_error,
};
use super::failure_provider_business_codes::{
    get_provider_business_code_mapping, is_retryable_provider_business_network_failure,
    is_retryable_provider_business_timeout_failure,
};
use super::failure_tls::is_tls_failure;
use super::model_execution::{
    AiSdkProviderKind, ProviderBusinessError, ProviderBusinessErrorOptions, ProviderCode,
    is_provider_business_error, read_provider_business_failure_from_body,
};
use super::stream_idle_timeout::ModelStreamIdleTimeoutError;

const PROVIDER_BUSINESS_ERROR_WRAPPER_CODE: &str = "PROVIDER_BUSINESS_ERROR";

/// `ClassifiedModelFailure`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassifiedModelFailure {
    /// `code`.
    pub code: ModelErrorCode,
    /// `message`.
    pub message: String,
    /// `reason`.
    pub reason: ModelFailureReason,
    /// `retryReason`.
    pub retry_reason: ModelRetryReason,
    /// `retryable`.
    pub retryable: bool,
    /// `retryAfterMs`.
    pub retry_after_ms: Option<f64>,
    /// `statusCode`.
    pub status_code: Option<f64>,
}

/// `ProviderFailureDetails`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderFailureDetails {
    /// `providerErrorCode`.
    pub provider_error_code: Option<String>,
    /// `providerErrorMessage`.
    pub provider_error_message: Option<String>,
    /// `providerRequestId`.
    pub provider_request_id: Option<String>,
}

fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `inspectProviderFailure`: the classification reads the AI SDK's parsed error, the
/// observation path reads ProviderBusinessError; both are read so that status events and the
/// final error context keep the provider's diagnostic fields.
pub fn inspect_provider_failure(error: &Value) -> ProviderFailureDetails {
    let unwrapped = unwrap_retry_error(error);
    let business_error = find_provider_business_error(unwrapped)
        .or_else(|| read_mapped_ai_sdk_provider_business_error(unwrapped));
    if let Some(business_error) = business_error {
        return ProviderFailureDetails {
            provider_error_code: resolve_provider_business_code(&business_error),
            provider_error_message: Some(provider_business_message(&business_error)),
            provider_request_id: business_error.provider_request_id.clone(),
        };
    }
    let body = get_api_call_response_body(unwrapped).unwrap_or(Value::Null);
    match read_provider_business_failure_from_body(&body) {
        Some(detected) => ProviderFailureDetails {
            provider_error_code: detected.provider_code.map(|code| match code {
                ProviderCode::Number(n) => zc_json::number::to_js_string(n),
                ProviderCode::Text(text) => text,
            }),
            provider_error_message: detected.provider_message,
            provider_request_id: detected.provider_request_id,
        },
        None => ProviderFailureDetails::default(),
    }
}

fn failure(
    code: ModelErrorCode,
    message: impl Into<String>,
    reason: ModelFailureReason,
    retry_reason: ModelRetryReason,
    retryable: bool,
    retry_after_ms: Option<f64>,
    status_code: Option<f64>,
) -> ClassifiedModelFailure {
    ClassifiedModelFailure {
        code,
        message: message.into(),
        reason,
        retry_reason,
        retryable,
        retry_after_ms,
        status_code,
    }
}

fn error_message(record: &Value) -> Option<String> {
    record
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// `classifyModelFailure`.
pub fn classify_model_failure(error: &Value, abort_signal_aborted: bool) -> ClassifiedModelFailure {
    use ModelErrorCode as E;
    use ModelFailureReason as R;
    use ModelRetryReason as T;

    let unwrapped = unwrap_retry_error(error);
    let status_code = get_status_code(unwrapped);
    let code = get_error_code(unwrapped);
    let headers = get_response_headers(unwrapped);
    let retry_after_ms = parse_retry_after_ms(headers.as_ref(), wall_ms());
    let code_str = code.as_deref();

    if code_str == Some("invalid_model_response") {
        return failure(
            E::InvalidModelResponse,
            error_message(unwrapped)
                .unwrap_or_else(|| "Model returned an invalid response.".into()),
            R::InvalidRequest,
            T::NetworkError,
            false,
            None,
            status_code,
        );
    }
    if code_str == Some("invalid_model_request") {
        return failure(
            E::InvalidModelRequest,
            error_message(unwrapped)
                .unwrap_or_else(|| "Model request configuration is invalid.".into()),
            R::InvalidRequest,
            T::NetworkError,
            false,
            None,
            status_code,
        );
    }
    if is_abort_failure(unwrapped, abort_signal_aborted) {
        return failure(
            E::ModelRequestCancelled,
            "Model request was cancelled.",
            R::Cancelled,
            T::NetworkError,
            false,
            None,
            status_code,
        );
    }
    if is_model_stream_idle_timeout_record(unwrapped) {
        return failure(
            E::ModelRequestTimeout,
            error_message(unwrapped).unwrap_or_default(),
            R::StreamIdleTimeout,
            T::StreamIdleTimeout,
            true,
            retry_after_ms,
            status_code,
        );
    }

    // A ProviderBusinessError thrown early by the fetch layer bypasses APICallError; retry-after
    // must pass on through the business error normalization.
    let direct = find_provider_business_error(unwrapped).or_else(|| {
        is_provider_business_error(unwrapped)
            .then(|| provider_business_error_from_record(unwrapped))
            .flatten()
    });
    if let Some(found) =
        direct.and_then(|e| classify_provider_business_failure(&e, status_code, retry_after_ms))
    {
        return found;
    }

    // The AI SDK keeps a request error in APICallError.data.error and gives a streamed SSE
    // error as the parsed error object; both AI SDK outputs are read here.
    if let Some(found) = read_mapped_ai_sdk_provider_business_error(unwrapped)
        .and_then(|e| classify_provider_business_failure(&e, status_code, retry_after_ms))
    {
        return found;
    }

    // The AI SDK sometimes wraps a 403 JSON (such as 3007) in APICallError; without reading the
    // response body before the generic 403 branch the user would see "Provider authentication
    // failed.".
    if let Some(found) = classify_provider_business_failure_from_api_call_body(
        unwrapped,
        status_code,
        retry_after_ms,
    ) {
        return found;
    }

    if is_timeout_failure(unwrapped, code_str, status_code) {
        return failure(
            E::ModelRequestTimeout,
            "Model request timed out.",
            R::Timeout,
            T::Timeout,
            true,
            retry_after_ms,
            status_code,
        );
    }
    match status_code {
        Some(429.0) => {
            return failure(
                E::ModelRateLimited,
                "Provider rate limited the model request.",
                R::RateLimited,
                T::RateLimited,
                true,
                retry_after_ms,
                status_code,
            );
        }
        Some(529.0) => {
            return failure(
                E::ModelRequestFailed,
                "Provider is overloaded.",
                R::ProviderOverloaded,
                T::ProviderOverloaded,
                true,
                retry_after_ms,
                status_code,
            );
        }
        Some(401.0) | Some(403.0) => {
            return failure(
                E::ProviderNotConfigured,
                "Provider authentication failed.",
                R::AuthFailed,
                T::AuthRefresh,
                false,
                None,
                status_code,
            );
        }
        Some(400.0) | Some(422.0) => {
            let context_exceeded = is_context_exceeded_failure(unwrapped);
            return failure(
                if context_exceeded {
                    E::ModelContextExceeded
                } else {
                    E::InvalidModelRequest
                },
                if context_exceeded {
                    "Model request exceeded the provider context window."
                } else {
                    "Provider rejected the model request."
                },
                if context_exceeded {
                    R::ContextExceeded
                } else {
                    R::InvalidRequest
                },
                T::NetworkError,
                false,
                None,
                status_code,
            );
        }
        _ => {}
    }
    if is_context_exceeded_failure(unwrapped) {
        return failure(
            E::ModelContextExceeded,
            "Model request exceeded the provider context window.",
            R::ContextExceeded,
            T::NetworkError,
            false,
            None,
            status_code,
        );
    }
    if status_code.is_some_and(|s| s >= 500.0) {
        return failure(
            E::ModelRequestFailed,
            "Provider returned a server error.",
            R::ServerError,
            T::ServerError,
            true,
            retry_after_ms,
            status_code,
        );
    }
    if is_tls_failure(code_str) {
        return failure(
            E::ModelRequestFailed,
            "TLS validation failed for the provider request.",
            R::TlsError,
            T::NetworkError,
            false,
            None,
            status_code,
        );
    }
    if is_proxy_failure(code_str) {
        return failure(
            E::ModelRequestFailed,
            "Proxy connection failed for the provider request.",
            R::ProxyError,
            T::NetworkError,
            true,
            retry_after_ms,
            status_code,
        );
    }
    if is_network_failure(code_str) {
        return failure(
            E::ModelRequestFailed,
            "Network connection failed for the provider request.",
            R::NetworkError,
            T::NetworkError,
            true,
            retry_after_ms,
            status_code,
        );
    }
    let retryable = is_provider_marked_retryable(unwrapped);
    failure(
        E::ModelRequestFailed,
        if retryable {
            "Provider marked the model request as retryable."
        } else {
            "Model request failed."
        },
        if retryable {
            R::ServerError
        } else {
            R::Unknown
        },
        if retryable {
            T::ServerError
        } else {
            T::NetworkError
        },
        retryable,
        retry_after_ms,
        status_code,
    )
}

/// `isModelStreamIdleTimeoutError` over a record.
pub fn is_model_stream_idle_timeout_record(error: &Value) -> bool {
    let code = error.get("code").and_then(Value::as_str);
    let name = error.get("name").and_then(Value::as_str);
    code == Some(ModelStreamIdleTimeoutError::CODE)
        || name == Some(ModelStreamIdleTimeoutError::NAME)
}

/// `isRetryableFailure`.
pub fn is_retryable_failure(failure: &ClassifiedModelFailure) -> bool {
    failure.retryable && failure.reason != ModelFailureReason::Cancelled
}

fn classify_provider_business_failure_from_api_call_body(
    error: &Value,
    status_code: Option<f64>,
    retry_after_ms: Option<f64>,
) -> Option<ClassifiedModelFailure> {
    let body = get_api_call_response_body(error)?;
    let detected = read_provider_business_failure_from_body(&body)?;
    let effective = status_code.or(detected.status_code.map(f64::from));
    let status = effective.and_then(|s| u16::try_from(s as i64).ok());
    classify_provider_business_failure(
        &ProviderBusinessError::new(ProviderBusinessErrorOptions {
            provider_code: detected.provider_code,
            provider_id: "unknown".into(),
            provider_kind: Some(AiSdkProviderKind::OpenAICompatible),
            provider_message: detected.provider_message,
            provider_request_id: detected.provider_request_id,
            response_body_summary: Some(detected.response_body_summary),
            response_headers: None,
            response_status: status,
            status_code: status,
        }),
        effective,
        retry_after_ms,
    )
}

fn classify_provider_business_failure(
    error: &ProviderBusinessError,
    status_code: Option<f64>,
    retry_after_ms: Option<f64>,
) -> Option<ClassifiedModelFailure> {
    use ModelErrorCode as E;
    use ModelFailureReason as R;
    use ModelRetryReason as T;

    let message = provider_business_message(error);
    let provider_code = resolve_provider_business_code(error);
    let effective_status_code = resolve_provider_business_status_code(error, status_code);
    if let Some(mapped) = provider_code
        .as_deref()
        .and_then(get_provider_business_code_mapping)
    {
        return Some(failure(
            mapped.code,
            message,
            mapped.reason,
            mapped.retry_reason,
            mapped.retryable,
            retry_after_ms,
            effective_status_code,
        ));
    }
    if is_context_exceeded_failure(&error.to_json()) {
        return Some(failure(
            E::ModelContextExceeded,
            "Model request exceeded the provider context window.",
            R::ContextExceeded,
            T::NetworkError,
            false,
            retry_after_ms,
            effective_status_code,
        ));
    }
    if is_retryable_provider_business_timeout_failure(
        error,
        provider_code.as_deref(),
        effective_status_code,
    ) {
        return Some(failure(
            E::ModelRequestTimeout,
            message,
            R::Timeout,
            T::Timeout,
            true,
            retry_after_ms,
            effective_status_code,
        ));
    }
    let retry_reason = if effective_status_code.is_some_and(|s| s >= 500.0) {
        T::ServerError
    } else {
        T::NetworkError
    };
    let classified = match effective_status_code {
        Some(401.0) | Some(403.0) => Some((
            E::ProviderNotConfigured,
            R::AuthFailed,
            T::AuthRefresh,
            false,
        )),
        Some(404.0) => Some((E::ModelNotFound, R::InvalidRequest, T::NetworkError, false)),
        Some(400.0) | Some(422.0) => Some((
            E::InvalidModelRequest,
            R::InvalidRequest,
            T::NetworkError,
            false,
        )),
        Some(429.0) => Some((E::ModelRateLimited, R::RateLimited, T::RateLimited, true)),
        _ => None,
    };
    if let Some((code, reason, retry, retryable)) = classified {
        return Some(failure(
            code,
            message,
            reason,
            retry,
            retryable,
            retry_after_ms,
            effective_status_code,
        ));
    }
    if is_retryable_provider_business_network_failure(error, provider_code.as_deref()) {
        return Some(failure(
            E::ModelRequestFailed,
            message,
            R::NetworkError,
            T::NetworkError,
            true,
            retry_after_ms,
            effective_status_code,
        ));
    }
    if effective_status_code.is_some_and(|s| s >= 500.0) {
        return Some(failure(
            E::ModelRequestFailed,
            message,
            R::ServerError,
            retry_reason,
            true,
            retry_after_ms,
            effective_status_code,
        ));
    }
    Some(failure(
        E::ModelRequestFailed,
        message,
        R::Unknown,
        retry_reason,
        false,
        retry_after_ms,
        effective_status_code,
    ))
}

/// Rebuilds a `ProviderBusinessError` from its record.
pub fn provider_business_error_from_record(record: &Value) -> Option<ProviderBusinessError> {
    let object = record.as_object()?;
    let provider_kind = match object.get("providerKind").and_then(Value::as_str) {
        Some("openai") => AiSdkProviderKind::OpenAI,
        Some("anthropic") => AiSdkProviderKind::Anthropic,
        _ => AiSdkProviderKind::OpenAICompatible,
    };
    let status = |key: &str| {
        object
            .get(key)
            .and_then(Value::as_f64)
            .and_then(|s| u16::try_from(s as i64).ok())
    };
    Some(ProviderBusinessError {
        provider_code: match object.get("providerCode") {
            Some(Value::Number(n)) => n.as_f64().map(ProviderCode::Number),
            Some(Value::String(s)) => Some(ProviderCode::Text(s.clone())),
            _ => None,
        },
        provider_id: object
            .get("providerId")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        provider_kind,
        provider_message: object
            .get("providerMessage")
            .or_else(|| object.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("Provider returned a business error.")
            .to_string(),
        provider_request_id: object
            .get("providerRequestId")
            .and_then(Value::as_str)
            .map(str::to_string),
        response_body_summary: object
            .get("responseBodySummary")
            .and_then(Value::as_object)
            .cloned(),
        response_headers: object
            .get("responseHeaders")
            .and_then(Value::as_object)
            .map(|headers| {
                headers
                    .iter()
                    .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                    .collect()
            }),
        response_status: status("responseStatus"),
        status_code: status("statusCode"),
    })
}

/// `findProviderBusinessError`: the AI SDK may wrap the fetch layer's ProviderBusinessError in
/// `cause`; the outer APICallError alone would lose providerCode, message and headers.
pub fn find_provider_business_error(error: &Value) -> Option<ProviderBusinessError> {
    let mut current = Some(error);
    let mut depth = 0;
    while let Some(value) = current {
        if is_provider_business_error(value) {
            return provider_business_error_from_record(value);
        }
        depth += 1;
        if depth > 64 {
            return None;
        }
        current = value.get("cause").filter(|cause| cause.is_object());
    }
    None
}

fn normalize_provider_code(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Number(n) => n
            .as_f64()
            .filter(|n| n.is_finite())
            .map(|n| zc_json::number::to_js_string(n.trunc())),
        Value::String(text) => {
            let normalized = text.trim();
            if normalized.is_empty()
                || normalized.to_uppercase() == PROVIDER_BUSINESS_ERROR_WRAPPER_CODE
            {
                None
            } else {
                Some(normalized.to_string())
            }
        }
        _ => None,
    }
}

fn provider_business_message(error: &ProviderBusinessError) -> String {
    error.provider_message.clone()
}

fn resolve_provider_business_code(error: &ProviderBusinessError) -> Option<String> {
    let direct = normalize_provider_code(
        error
            .provider_code
            .as_ref()
            .map(ProviderCode::to_json)
            .as_ref(),
    );
    if direct.is_some() {
        return direct;
    }
    // A ProviderBusinessError may be wrapped twice by the AI SDK or the adapter; the outer code
    // is the wrapper type and the real BigModel code (1234, 1261) is only deep inside the body
    // summary.
    read_nested_provider_code(error.response_body_summary.as_ref())
}

fn resolve_provider_business_status_code(
    error: &ProviderBusinessError,
    status_code: Option<f64>,
) -> Option<f64> {
    normalize_http_failure_status(status_code)
        .or_else(|| normalize_http_failure_status(error.status_code.map(f64::from)))
        .or_else(|| normalize_http_failure_status(error.response_status.map(f64::from)))
        .or_else(|| read_nested_status_code(error.response_body_summary.as_ref()))
}

fn read_nested_provider_code(value: Option<&Map<String, Value>>) -> Option<String> {
    let records = collect_nested_records(value);
    first_normalized_record_value(&records, "providerCode")
        .or_else(|| first_normalized_record_value(&records, "error_code"))
        .or_else(|| first_normalized_record_value(&records, "code"))
        .or_else(|| first_bracketed_provider_code(&records))
}

fn read_nested_status_code(value: Option<&Map<String, Value>>) -> Option<f64> {
    let records = collect_nested_records(value);
    for key in ["statusCode", "status", "responseStatus"] {
        for record in &records {
            let status = record
                .get(key)
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite());
            if normalize_http_failure_status(status).is_some() {
                return status;
            }
        }
    }
    None
}

fn first_normalized_record_value(records: &[&Map<String, Value>], key: &str) -> Option<String> {
    records
        .iter()
        .find_map(|record| normalize_provider_code(record.get(key)))
}

fn first_bracketed_provider_code(records: &[&Map<String, Value>]) -> Option<String> {
    records.iter().find_map(|record| {
        read_big_model_bracketed_provider_code(record.get("message"))
            .or_else(|| read_big_model_bracketed_provider_code(record.get("providerMessage")))
    })
}

/// Breadth-first walk over the nested objects (arrays are walked, not collected).
fn collect_nested_records(value: Option<&Map<String, Value>>) -> Vec<&Map<String, Value>> {
    let mut result = Vec::new();
    let mut queue: std::collections::VecDeque<&Value> = std::collections::VecDeque::new();
    let Some(root) = value else {
        return result;
    };
    result.push(root);
    queue.extend(root.values().filter(|v| v.is_object() || v.is_array()));
    while let Some(current) = queue.pop_front() {
        match current {
            Value::Array(items) => queue.extend(items.iter()),
            Value::Object(record) => {
                result.push(record);
                queue.extend(record.values().filter(|v| v.is_object() || v.is_array()));
            }
            _ => {}
        }
    }
    result
}

fn normalize_http_failure_status(value: Option<f64>) -> Option<f64> {
    value.filter(|v| (400.0..=599.0).contains(v))
}

/// `/^\[(\d{4})\](?=\[)/` over the trimmed text.
fn read_big_model_bracketed_provider_code(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?.trim();
    let bytes = text.as_bytes();
    if bytes.len() >= 7
        && bytes[0] == b'['
        && bytes[1..5].iter().all(u8::is_ascii_digit)
        && bytes[5] == b']'
        && bytes[6] == b'['
    {
        return Some(text[1..5].to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn classifies_status_codes_and_business_errors() {
        let server = classify_model_failure(
            &json!({"name": "AI_APICallError", "message": "x", "statusCode": 500, "isRetryable": true}),
            false,
        );
        assert_eq!(server.reason, ModelFailureReason::ServerError);
        assert!(server.retryable);
        let business = json!({
            "name": "ProviderBusinessError", "message": "busy", "code": "PROVIDER_BUSINESS_ERROR",
            "isProviderBusinessError": true, "providerCode": "1302", "providerId": "p",
            "providerKind": "openai-compatible", "providerMessage": "busy", "responseStatus": 200,
        });
        let wrapped = json!({"name": "AI_APICallError", "message": "x", "cause": business});
        let classified = classify_model_failure(&wrapped, false);
        assert_eq!(classified.code, ModelErrorCode::ModelRateLimited);
        assert_eq!(classified.message, "busy");
        assert_eq!(
            read_big_model_bracketed_provider_code(Some(&json!("[1261][x]"))).as_deref(),
            Some("1261")
        );
        let cancelled =
            classify_model_failure(&json!({"name": "AbortError", "message": "a"}), false);
        assert_eq!(cancelled.reason, ModelFailureReason::Cancelled);
    }
}
