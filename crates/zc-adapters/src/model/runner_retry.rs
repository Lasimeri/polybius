//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-retry.ts` (278 lines): retry
//! delays, the backoff sleep and the normalization of a failure into the adapter error.
//!
//! Differences from the TypeScript:
//! - The thrown value is its JSON record; `error instanceof AiSdkModelAdapterError` is the
//!   `existing` argument of [`to_adapter_error`].
//! - `Math.random()` is the `random` argument of [`calculate_retry_delay`] (a value in [0, 1));
//!   [`random_unit`] gives one from the process's hasher seed.
//! - `sleep` takes the clock and the cancel token; an abort is `AiError::Cancelled` with the
//!   token's reason (the TypeScript rejects with the signal's reason or an `AbortError`).

use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_aisdk::error::AiError;
use zc_contracts::Logger;
use zc_contracts::model::index::{ModelErrorCode, ModelFailureReason};
use zc_rt::{CancelToken, Clock};

use super::errors::{AiSdkModelAdapterError, AiSdkModelAdapterErrorOptions, ModelErrorSource};
use super::failure_ai_sdk_provider_error::read_mapped_ai_sdk_provider_business_error;
use super::failure_classifier::{ClassifiedModelFailure, find_provider_business_error};
use super::failure_inspection::unwrap_retry_error;
use super::model_execution::{ProviderBusinessError, is_provider_business_error};
use super::model_request_headers::HeaderRecord;
use super::retry_policy::ResolvedAiSdkModelRetryOptions;
use super::runner_status::{
    ModelStatusContext, model_status_context_to_log_context, to_log_context,
};
use super::runner_telemetry::model_failure_attribution_fields;

const MAX_REASONABLE_RETRY_AFTER_MS: f64 = 5.0 * 60_000.0;
const RELIABLE_ATTRIBUTION_CONTEXT_KEYS: [&str; 10] = [
    "errorPhase",
    "exceptionKind",
    "providerCode",
    "providerRequestId",
    "reason",
    "responseBodySummary",
    "responseStatus",
    "retryable",
    "source",
    "statusCode",
];

/// `TerminalStreamChunkError`: the stream end wrapper copies only the message and would lose
/// the underlying network cause; the cause is exposed without changing text or retry policy.
#[derive(Debug, Clone)]
pub struct TerminalStreamChunkError {
    /// `adapterError`.
    pub adapter_error: AiSdkModelAdapterError,
}

impl TerminalStreamChunkError {
    /// `name`.
    pub const NAME: &'static str = "TerminalStreamChunkError";
}

impl std::fmt::Display for TerminalStreamChunkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.adapter_error.message)
    }
}

impl std::error::Error for TerminalStreamChunkError {}

/// A value in [0, 1) (`Math.random()`).
pub fn random_unit() -> f64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0),
    );
    (hasher.finish() >> 11) as f64 / (1u64 << 53) as f64
}

/// `calculateRetryDelay`.
pub fn calculate_retry_delay(
    retry: &ResolvedAiSdkModelRetryOptions,
    attempt: f64,
    retry_after_ms: Option<f64>,
    random: f64,
) -> f64 {
    let uncapped = retry.base_delay_ms * retry.backoff_factor.powf((attempt - 1.0).max(0.0));
    let capped = uncapped.min(retry.max_delay_ms);
    // Providers return retry-after values of tens of seconds to minutes; the old 60 s cap turned
    // a legal rate limit wait into a short local backoff.
    if let Some(value) = retry_after_ms.filter(|v| is_reasonable_retry_after_ms(*v, uncapped)) {
        return value;
    }
    if !retry.jitter || capped == 0.0 {
        return capped;
    }
    (capped * (0.5 + random * 0.5)).round()
}

/// `sleep`.
pub fn sleep(
    clock: &dyn Clock,
    delay_ms: f64,
    cancel: Option<&CancelToken>,
) -> Result<(), AiError> {
    if delay_ms <= 0.0 {
        if let Some(reason) = cancel.and_then(CancelToken::reason) {
            return Err(AiError::Cancelled(reason));
        }
        return Ok(());
    }
    let never = CancelToken::new();
    clock
        .sleep(
            Duration::from_millis(delay_ms as u64),
            cancel.unwrap_or(&never),
        )
        .map_err(AiError::from)
}

/// The input of [`log_retry_delay_decision`].
pub struct LogRetryDelayDecisionInput<'a> {
    /// `attempt`.
    pub attempt: i64,
    /// `canRetry`.
    pub can_retry: bool,
    /// `delayMs`.
    pub delay_ms: Option<f64>,
    /// `failure`.
    pub failure: &'a ClassifiedModelFailure,
    /// `logger`.
    pub logger: Option<&'a dyn Logger>,
    /// `responseHeaders`.
    pub response_headers: &'a HeaderRecord,
    /// `statusContext`.
    pub status_context: &'a ModelStatusContext,
}

/// `logRetryDelayDecision`: retry-after can break at the header, the error normalization or the
/// delay computation; the safe header summary and the final wait are logged in one place.
pub fn log_retry_delay_decision(input: LogRetryDelayDecisionInput<'_>) {
    let Some(logger) = input.logger else {
        return;
    };
    let mut fields = model_status_context_to_log_context(input.status_context, input.attempt);
    let headers = input.response_headers;
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            fields.insert(key.into(), value);
        }
    };
    put("canRetry", Some(json!(input.can_retry)));
    put("delayMs", input.delay_ms.map(number));
    put("event", Some(json!("model.retry.delay.resolved")));
    put(
        "nextAttempt",
        input.can_retry.then(|| json!(input.attempt + 1)),
    );
    put("reason", serde_json::to_value(input.failure.reason).ok());
    put(
        "retryAfterHeader",
        read_header(headers, "retry-after").map(|v| json!(v)),
    );
    put("retryAfterMs", input.failure.retry_after_ms.map(number));
    put(
        "retryAfterMsHeader",
        read_header(headers, "retry-after-ms").map(|v| json!(v)),
    );
    put(
        "retryAfterSource",
        Some(json!(retry_after_source(
            input.failure.retry_after_ms,
            headers
        ))),
    );
    put(
        "retryReason",
        serde_json::to_value(input.failure.retry_reason).ok(),
    );
    put(
        "status",
        Some(json!(if input.can_retry { "waiting" } else { "failed" })),
    );
    put("statusCode", input.failure.status_code.map(number));
    put(
        "xShouldRetryHeader",
        read_header(headers, "x-should-retry").map(|v| json!(v)),
    );
    logger.warn(
        "Model retry delay decision inspected",
        Some(&to_log_context(fields)),
    );
}

fn number(value: f64) -> Value {
    zc_json::number::canonical(value).map_or(Value::Null, Value::Number)
}

/// `toAdapterError`.
pub fn to_adapter_error(
    error: &Value,
    existing: Option<AiSdkModelAdapterError>,
    failure: &ClassifiedModelFailure,
    status_context: &ModelStatusContext,
    attempt: i64,
    additional_context: Option<&Map<String, Value>>,
) -> AiSdkModelAdapterError {
    let unwrapped = unwrap_retry_error(error);
    let provider_business_error = find_provider_business_error(unwrapped)
        .or_else(|| read_mapped_ai_sdk_provider_business_error(unwrapped));
    let mut normalized = Map::new();
    normalized.insert("attempt".into(), json!(attempt));
    normalized.insert("maxAttempts".into(), json!(status_context.max_attempts));
    normalized.insert("modelId".into(), json!(status_context.model_id));
    normalized.extend(model_failure_attribution_fields(
        unwrapped,
        failure,
        additional_context.and_then(|c| c.get("errorPhase")),
    ));
    if let Some(business) = &provider_business_error {
        normalized.extend(provider_business_error_context(business));
    }
    normalized.insert("providerId".into(), json!(status_context.provider_id));
    // Once the error leaves the adapter the protocol and transport cannot be derived again; the
    // safe facts are kept at the normalization boundary.
    if let Some(kind) = &status_context.provider_kind {
        normalized.insert("providerKind".into(), json!(kind));
    }
    normalized.insert(
        "reason".into(),
        serde_json::to_value(failure.reason).unwrap_or(Value::Null),
    );
    normalized.insert("requestId".into(), json!(status_context.request_id));
    normalized.insert("retryable".into(), json!(failure.retryable));
    // Retry-After lives only in the classification; the workflow quota stop notice computes its
    // resetAt from it, so it leaves with the normalized context.
    if let Some(retry_after_ms) = failure.retry_after_ms {
        normalized.insert("retryAfterMs".into(), number(retry_after_ms));
    }
    let source_error = provider_business_error
        .as_ref()
        .map(ProviderBusinessError::to_json)
        .unwrap_or_else(|| error.clone());
    normalized.insert(
        "source".into(),
        json!(model_failure_source(&source_error, failure, additional_context).as_str()),
    );
    if let Some(status) = failure.status_code {
        normalized.insert("statusCode".into(), number(status));
    }
    normalized.insert("traceId".into(), json!(status_context.trace_id));
    normalized.insert(
        "transport".into(),
        serde_json::to_value(status_context.transport).unwrap_or(Value::Null),
    );

    if let Some(existing) = existing {
        // The causal attribution of an existing adapter error may come from evidence closer to
        // the failure; a re-wrap with the runner's coarse classification would change attribution
        // and identity. Only missing attribution and the current request facts are added.
        let mut context = existing.context.clone().unwrap_or_default();
        context.extend(normalized);
        if let Some(additional) = additional_context {
            context.extend(additional.clone());
        }
        context.extend(existing_reliable_attribution_context(
            existing.context.as_ref(),
        ));
        return existing.enrich_context(context);
    }

    let mut context = normalized;
    if let Some(additional) = additional_context {
        context.extend(additional.clone());
    }
    AiSdkModelAdapterError::new(
        failure.code,
        failure.message.clone(),
        Some(AiSdkModelAdapterErrorOptions {
            cause: Some(error.clone()),
            context: Some(context),
            usage: None,
        }),
    )
}

fn existing_reliable_attribution_context(
    context: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    let mut reliable = Map::new();
    let Some(context) = context else {
        return reliable;
    };
    for key in RELIABLE_ATTRIBUTION_CONTEXT_KEYS {
        if let Some(value) = context.get(key) {
            reliable.insert(key.into(), value.clone());
        }
    }
    reliable
}

fn model_failure_source(
    error: &Value,
    failure: &ClassifiedModelFailure,
    additional_context: Option<&Map<String, Value>>,
) -> ModelErrorSource {
    use ModelFailureReason as R;
    let reason = failure.reason;
    if reason == R::Cancelled {
        return ModelErrorSource::Runtime;
    }
    if matches!(
        reason,
        R::NetworkError
            | R::ProxyError
            | R::StaleConnection
            | R::StreamIdleTimeout
            | R::Timeout
            | R::TlsError
    ) {
        return ModelErrorSource::Network;
    }
    if failure.status_code.is_some() || is_provider_business_error(error) {
        return ModelErrorSource::Provider;
    }
    if failure.code == ModelErrorCode::InvalidModelResponse {
        return ModelErrorSource::Provider;
    }
    // Once the SSE exists and the response body was entered, the upstream boundary is a fact
    // even without a status or code; judging only by status would call it runtime.
    let context_str = |key: &str| {
        additional_context
            .and_then(|c| c.get(key))
            .and_then(Value::as_str)
    };
    if context_str("streamFailurePhase") == Some("response_body")
        || matches!(
            context_str("errorPhase"),
            Some("response") | Some("stream") | Some("parse")
        )
    {
        return ModelErrorSource::Provider;
    }
    // invalid_request / unknown cover both local configuration checks before the request and
    // provider response failures; without upstream evidence they are runtime.
    if matches!(
        reason,
        R::InvalidRequest | R::ProviderNotConfigured | R::Unknown
    ) {
        return ModelErrorSource::Runtime;
    }
    ModelErrorSource::Provider
}

fn is_reasonable_retry_after_ms(value: f64, exponential_delay_ms: f64) -> bool {
    value.is_finite()
        && value >= 0.0
        && (value <= MAX_REASONABLE_RETRY_AFTER_MS || value < exponential_delay_ms)
}

fn retry_after_source(retry_after_ms: Option<f64>, headers: &HeaderRecord) -> &'static str {
    let x_should_retry = read_header(headers, "x-should-retry").map(|v| v.trim().to_lowercase());
    if matches!(x_should_retry.as_deref(), Some("false") | Some("0")) {
        return "blocked_by_x_should_retry";
    }
    if retry_after_ms.is_some() {
        return "provider_header";
    }
    if read_header(headers, "retry-after-ms").is_some()
        || read_header(headers, "retry-after").is_some_and(|v| !v.is_empty())
    {
        return "header_unparsed_or_ignored";
    }
    "missing"
}

fn read_header<'a>(headers: &'a HeaderRecord, name: &str) -> Option<&'a str> {
    let normalized_name = name.to_lowercase();
    headers
        .iter()
        .find(|(key, _)| key.to_lowercase() == normalized_name)
        .map(|(_, value)| value.as_str())
}

fn provider_business_error_context(error: &ProviderBusinessError) -> Map<String, Value> {
    let mut context = Map::new();
    if let Some(code) = &error.provider_code {
        context.insert("providerCode".into(), code.to_json());
    }
    if let Some(id) = &error.provider_request_id {
        context.insert("providerRequestId".into(), json!(id));
    }
    if let Some(summary) = &error.response_body_summary {
        context.insert("responseBodySummary".into(), Value::Object(summary.clone()));
    }
    if let Some(status) = error.response_status {
        context.insert("responseStatus".into(), json!(status));
    }
    context
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_follow_the_backoff_and_reasonable_retry_after() {
        let retry = ResolvedAiSdkModelRetryOptions {
            max_attempts: 3.0,
            base_delay_ms: 1000.0,
            backoff_factor: 2.0,
            max_delay_ms: 60_000.0,
            jitter: false,
        };
        assert_eq!(calculate_retry_delay(&retry, 3.0, None, 0.0), 4000.0);
        assert_eq!(
            calculate_retry_delay(&retry, 1.0, Some(90_000.0), 0.0),
            90_000.0
        );
        assert_eq!(
            calculate_retry_delay(&retry, 1.0, Some(400_000.0), 0.0),
            1000.0
        );
        let jitter = ResolvedAiSdkModelRetryOptions {
            jitter: true,
            ..retry
        };
        assert_eq!(calculate_retry_delay(&jitter, 1.0, None, 0.0), 500.0);
    }
}
