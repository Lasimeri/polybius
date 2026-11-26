//! Port of `packages/shared/src/zcode-api-retry-status.ts`: normalizing model retry payloads into
//! the API retry status of a task.
//!
//! Difference from the TypeScript: `ZCodeApiRetryStatus | null | undefined` is
//! `zc_json::Maybe<ZCodeApiRetryStatus>` (`Null` clears the retry state, `Absent` leaves it).

use serde_json::{Map, Value};
use zc_json::Maybe;

use crate::zcode_task_types_core::{ZCodeApiRetryKind, ZCodeApiRetryStatus};

/// `normalizeZCodeApiRetryStatus`.
pub fn normalize_zcode_api_retry_status(value: Option<&Value>) -> Maybe<ZCodeApiRetryStatus> {
    if value == Some(&Value::Null) {
        return Maybe::Null;
    }
    let empty = Map::new();
    let record = as_record(value).unwrap_or(&empty);
    if record.is_empty() {
        return Maybe::Absent;
    }
    let attempt = positive_integer_value(record.get("attempt")).unwrap_or_else(|| {
        (positive_integer_value(record.get("nextAttempt")).unwrap_or(2) as i64 - 1).max(1) as u64
    });
    let max_retries = non_negative_integer_value(record.get("maxRetries"))
        .unwrap_or_else(|| {
            positive_integer_value(record.get("maxAttempts")).unwrap_or(attempt + 1) - 1
        })
        .max(attempt);
    Maybe::Value(ZCodeApiRetryStatus {
        kind: ZCodeApiRetryKind::Value,
        attempt,
        max_retries,
        retry_delay_ms: non_negative_integer_value(record.get("retryDelayMs"))
            .or_else(|| non_negative_integer_value(record.get("delayMs")))
            .unwrap_or(0) as f64,
        error_status: non_negative_integer_value(record.get("errorStatus"))
            .or_else(|| non_negative_integer_value(record.get("statusCode")))
            .map(|status| status as i64),
        error: string_value(record.get("error"))
            .or_else(|| string_value(record.get("message")))
            .or_else(|| string_value(record.get("reason")))
            .unwrap_or_else(|| "Model retry scheduled".to_string()),
    })
}

/// `zcodeApiRetryFromModelNetworkStatusPayload`.
pub fn zcode_api_retry_from_model_network_status_payload(
    payload: &Map<String, Value>,
) -> Maybe<ZCodeApiRetryStatus> {
    let type_ = string_value(payload.get("type"));
    match type_.as_deref() {
        Some("model_retry_scheduled") => {
            return normalize_zcode_api_retry_status(Some(&Value::Object(payload.clone())));
        }
        Some("model_request_started") => {
            if let Some(stream_recovery_retry) =
                zcode_api_retry_from_stream_recovery_payload(payload.get("streamRecovery"))
            {
                return Maybe::Value(stream_recovery_retry);
            }
            if positive_integer_value(payload.get("attempt")).unwrap_or(1) <= 1 {
                return Maybe::Null;
            }
            // The request_started of an ordinary adapter retry only means the next request
            // started, not that it recovered; it stays undefined so the projection clears the
            // retry state only on the first valid model progress.
        }
        Some("model_request_completed") => return Maybe::Null,
        Some("model_request_failed") if payload.get("retryable") != Some(&Value::Bool(true)) => {
            return Maybe::Null;
        }
        _ => {}
    }
    Maybe::Absent
}

/// `isZCodeModelRetryRecoveryProgressPayload`.
pub fn is_zcode_model_retry_recovery_progress_payload(payload: &Map<String, Value>) -> bool {
    let kind = string_value(payload.get("kind"));
    let has_delta = || string_value(payload.get("delta")).is_some_and(|delta| !delta.is_empty());
    if matches!(kind.as_deref(), Some("text_delta" | "reasoning_delta")) {
        return has_delta();
    }
    let has_tool_call_id = string_value(payload.get("toolCallId"))
        .is_some_and(|tool_call_id| !tool_call_id.is_empty());
    if !has_tool_call_id {
        return false;
    }
    match kind.as_deref() {
        Some("tool_input_start" | "tool_input_end" | "tool_call") => true,
        Some("tool_input_delta") => has_delta(),
        _ => false,
    }
}

/// `zcodeApiRetryFromStreamRecoveryPayload`.
pub fn zcode_api_retry_from_stream_recovery_payload(
    value: Option<&Value>,
) -> Option<ZCodeApiRetryStatus> {
    let empty = Map::new();
    let record = as_record(value).unwrap_or(&empty);
    let attempt = positive_integer_value(record.get("retryNumber"))?;
    // Every new request of core stream recovery is adapter attempt=1, and the old UI cleared the
    // retry state by mistake; streamRecovery.retryNumber shows 1/10, 2/10 instead.
    Some(ZCodeApiRetryStatus {
        kind: ZCodeApiRetryKind::Value,
        attempt,
        max_retries: non_negative_integer_value(record.get("maxRetries"))
            .unwrap_or(attempt)
            .max(attempt),
        retry_delay_ms: 0.0,
        error_status: None,
        error: string_value(record.get("message"))
            .unwrap_or_else(|| "Model stream recovery retry started".to_string()),
    })
}

fn as_record(value: Option<&Value>) -> Option<&Map<String, Value>> {
    match value {
        Some(Value::Object(record)) => Some(record),
        _ => None,
    }
}

fn string_value(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

/// `Number.isInteger(value) && value >= 0`.
fn non_negative_integer_value(value: Option<&Value>) -> Option<u64> {
    let number = value?.as_f64()?;
    (number.is_finite() && number.fract() == 0.0 && number >= 0.0).then_some(number as u64)
}

/// `Number.isInteger(value) && value > 0`.
fn positive_integer_value(value: Option<&Value>) -> Option<u64> {
    non_negative_integer_value(value).filter(|number| *number > 0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn normalizes_retry_payloads() {
        assert_eq!(
            normalize_zcode_api_retry_status(Some(&Value::Null)),
            Maybe::Null
        );
        assert_eq!(
            normalize_zcode_api_retry_status(Some(&json!({}))),
            Maybe::Absent
        );
        let Maybe::Value(status) = normalize_zcode_api_retry_status(Some(&json!({
            "nextAttempt": 3, "maxAttempts": 5, "delayMs": 1000, "statusCode": 429
        }))) else {
            panic!("a status");
        };
        assert_eq!((status.attempt, status.max_retries), (2, 4));
        assert_eq!(status.retry_delay_ms, 1000.0);
        assert_eq!(status.error_status, Some(429));
        assert_eq!(status.error, "Model retry scheduled");
        let started = json!({"type": "model_request_started", "attempt": 1});
        assert_eq!(
            zcode_api_retry_from_model_network_status_payload(started.as_object().expect("map")),
            Maybe::Null
        );
        let retried = json!({"type": "model_request_started", "attempt": 2});
        assert_eq!(
            zcode_api_retry_from_model_network_status_payload(retried.as_object().expect("map")),
            Maybe::Absent
        );
        let recovery = json!({"type": "model_request_started",
            "streamRecovery": {"retryNumber": 2, "maxRetries": 10}});
        assert!(matches!(
            zcode_api_retry_from_model_network_status_payload(recovery.as_object().expect("map")),
            Maybe::Value(ZCodeApiRetryStatus {
                attempt: 2,
                max_retries: 10,
                ..
            })
        ));
        let progress = json!({"kind": "tool_call", "toolCallId": "t"});
        assert!(is_zcode_model_retry_recovery_progress_payload(
            progress.as_object().expect("map")
        ));
        let empty_delta = json!({"kind": "text_delta", "delta": ""});
        assert!(!is_zcode_model_retry_recovery_progress_payload(
            empty_delta.as_object().expect("map")
        ));
    }
}
