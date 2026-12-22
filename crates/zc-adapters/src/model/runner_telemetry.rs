//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-telemetry.ts` (126 lines): the
//! failure attribution fields of status events and adapter errors.
//!
//! The thrown value is its JSON record; `error instanceof Error ? error.name` is the record's
//! `name`, and `APICallError.isInstance` is `name == "AI_APICallError"`.

use serde_json::{Map, Value, json};
use zc_contracts::model::index::ModelErrorCode;
use zc_contracts::telemetry::index::{ModelApiErrorPhase, ModelFailureExceptionKind};

use super::failure_classifier::{
    ClassifiedModelFailure, find_provider_business_error, inspect_provider_failure,
};
use super::model_request_headers::HeaderRecord;
use zc_contracts::model::index::ModelFailureReason;

const MODEL_API_ERROR_PHASES: [&str; 8] = [
    "prepare",
    "configuration",
    "connect",
    "response",
    "stream",
    "parse",
    "validation",
    "unhandled",
];

fn parse_phase(value: &str) -> Option<ModelApiErrorPhase> {
    if !MODEL_API_ERROR_PHASES.contains(&value) {
        return None;
    }
    serde_json::from_value(json!(value)).ok()
}

/// `readModelFailureErrorPhase`: `error.context.errorPhase` when it is a known phase.
pub fn read_model_failure_error_phase(error: &Value) -> Option<ModelApiErrorPhase> {
    error
        .get("context")
        .and_then(|context| context.get("errorPhase"))
        .and_then(Value::as_str)
        .and_then(parse_phase)
}

/// `modelFailureAttributionFields`: the model status records the raw exception type and phase,
/// but the terminal error payload once lost them; only low-cardinality categories are kept, so
/// provider exception names never enter the error payload.
pub fn model_failure_attribution_fields(
    error: &Value,
    failure: &ClassifiedModelFailure,
    error_phase: Option<&Value>,
) -> Map<String, Value> {
    let mut fields = Map::new();
    if let Some(phase) = error_phase
        .and_then(Value::as_str)
        .filter(|phase| MODEL_API_ERROR_PHASES.contains(phase))
    {
        fields.insert("errorPhase".into(), json!(phase));
    }
    fields.insert(
        "exceptionKind".into(),
        serde_json::to_value(classify_model_failure_exception_kind(error, failure))
            .unwrap_or(Value::Null),
    );
    fields
}

fn classify_model_failure_exception_kind(
    error: &Value,
    failure: &ClassifiedModelFailure,
) -> ModelFailureExceptionKind {
    let transport_failure = matches!(
        failure.reason,
        ModelFailureReason::NetworkError
            | ModelFailureReason::ProxyError
            | ModelFailureReason::StaleConnection
            | ModelFailureReason::StreamIdleTimeout
            | ModelFailureReason::Timeout
            | ModelFailureReason::TlsError
    );
    if transport_failure {
        return ModelFailureExceptionKind::Transport;
    }
    if find_provider_business_error(error).is_some() {
        return ModelFailureExceptionKind::ProviderBusiness;
    }
    let name = error_name(error);
    if name.as_deref() == Some("AI_APICallError") {
        return ModelFailureExceptionKind::ApiCall;
    }
    match name.as_deref() {
        Some("AiSdkModelAdapterError") | Some("ModelProtocolError") => {
            ModelFailureExceptionKind::Protocol
        }
        Some("TypeError") => ModelFailureExceptionKind::TypeError,
        Some(name)
            if ["validation", "zod", "parseerror", "jsonparse"]
                .iter()
                .any(|needle| name.to_lowercase().contains(needle)) =>
        {
            ModelFailureExceptionKind::Validation
        }
        _ => ModelFailureExceptionKind::Generic,
    }
}

fn error_name(error: &Value) -> Option<String> {
    let name = error.get("name")?.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The status fields of a failure (`modelFailureStatusFields`).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelFailureStatusFields {
    /// `errorCode`.
    pub error_code: ModelErrorCode,
    /// `errorPhase`.
    pub error_phase: ModelApiErrorPhase,
    /// `exceptionType`.
    pub exception_type: Option<String>,
    /// `providerErrorCode`.
    pub provider_error_code: Option<String>,
    /// `providerErrorMessage`.
    pub provider_error_message: Option<String>,
    /// `providerRequestId`.
    pub provider_request_id: Option<String>,
    /// `retryAfterMs`.
    pub retry_after_ms: Option<f64>,
}

/// `modelFailureStatusFields`.
pub fn model_failure_status_fields(
    error: &Value,
    failure: &ClassifiedModelFailure,
    error_phase: ModelApiErrorPhase,
) -> ModelFailureStatusFields {
    let details = inspect_provider_failure(error);
    ModelFailureStatusFields {
        error_code: failure.code,
        error_phase,
        exception_type: exception_type(error),
        provider_error_code: details.provider_error_code,
        provider_error_message: details.provider_error_message,
        provider_request_id: details.provider_request_id,
        retry_after_ms: failure.retry_after_ms,
    }
}

/// `providerRequestIdFromHeaders`.
pub fn provider_request_id_from_headers(headers: &HeaderRecord) -> Option<String> {
    for candidate in [
        "x-request-id",
        "request-id",
        "x-amzn-requestid",
        "x-amz-request-id",
        "cf-ray",
    ] {
        let value = headers
            .iter()
            .find(|(name, _)| name.to_lowercase() == candidate)
            .map(|(_, value)| value.trim());
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            return Some(zc_json::utf16::slice(value, 0, 256));
        }
    }
    None
}

fn exception_type(error: &Value) -> Option<String> {
    error_name(error).map(|name| zc_json::utf16::slice(&name, 0, 128))
}
