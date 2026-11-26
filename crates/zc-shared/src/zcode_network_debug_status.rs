//! Port of `packages/shared/src/zcode-network-debug-status.ts`: the `task_network_debug_status`
//! stream event built from a model network status payload.
//!
//! Difference from the TypeScript: the parameter object is [`ZCodeTaskNetworkDebugStatusParams`],
//! and the result is the event struct itself (`Extract<ZCodeStreamEvent, { type: ... }>`).

use serde_json::{Map, Value};

use crate::zcode_task_types_core::{
    InputId, QueryId, TraceId, ZCodeTaskNetworkDebugStatus, ZCodeTaskNetworkDebugStatusTag,
    ZCodeTaskNetworkDebugStatusType,
};

/// The input of [`zcode_task_network_debug_status_from_payload`].
#[derive(Debug, Clone, Copy)]
pub struct ZCodeTaskNetworkDebugStatusParams<'a> {
    /// The task.
    pub task_id: &'a str,
    /// The trace.
    pub trace_id: &'a TraceId,
    /// The input.
    pub input_id: Option<&'a InputId>,
    /// The query.
    pub query_id: Option<&'a QueryId>,
    /// The event id.
    pub event_id: Option<&'a str>,
    /// The status payload.
    pub payload: &'a Map<String, Value>,
}

/// `MODEL_NETWORK_STATUS_TYPES`.
fn network_status_type_value(value: Option<&Value>) -> Option<ZCodeTaskNetworkDebugStatusType> {
    match value?.as_str()? {
        "model_request_started" => Some(ZCodeTaskNetworkDebugStatusType::ModelRequestStarted),
        "model_request_completed" => Some(ZCodeTaskNetworkDebugStatusType::ModelRequestCompleted),
        "model_request_failed" => Some(ZCodeTaskNetworkDebugStatusType::ModelRequestFailed),
        "model_retry_scheduled" => Some(ZCodeTaskNetworkDebugStatusType::ModelRetryScheduled),
        "model_stream_stalled" => Some(ZCodeTaskNetworkDebugStatusType::ModelStreamStalled),
        _ => None,
    }
}

fn status_type_text(status_type: ZCodeTaskNetworkDebugStatusType) -> &'static str {
    match status_type {
        ZCodeTaskNetworkDebugStatusType::ModelRequestStarted => "model_request_started",
        ZCodeTaskNetworkDebugStatusType::ModelRequestCompleted => "model_request_completed",
        ZCodeTaskNetworkDebugStatusType::ModelRequestFailed => "model_request_failed",
        ZCodeTaskNetworkDebugStatusType::ModelRetryScheduled => "model_retry_scheduled",
        ZCodeTaskNetworkDebugStatusType::ModelStreamStalled => "model_stream_stalled",
    }
}

/// `zcodeTaskNetworkDebugStatusFromPayload`: `None` when the payload is no model network status.
pub fn zcode_task_network_debug_status_from_payload(
    params: ZCodeTaskNetworkDebugStatusParams<'_>,
) -> Option<ZCodeTaskNetworkDebugStatus> {
    let payload = params.payload;
    let status_type = network_status_type_value(payload.get("type"))?;

    let request_headers = string_record_value(payload.get("requestHeaders"));
    let response_headers = string_record_value(payload.get("responseHeaders"));
    let empty = Map::new();
    let model = as_record(payload.get("model")).unwrap_or(&empty);
    let request_id = string_value(payload.get("requestId"));
    let query_id = string_value(payload.get("queryId"));
    let resolved_query_id = params.query_id.cloned().or(query_id);
    let attempt = positive_integer_value(payload.get("attempt"));
    let timestamp = string_value(payload.get("timestamp"));
    let event_key = params.event_id.map_or_else(
        || {
            [
                params.trace_id.clone(),
                params
                    .input_id
                    .cloned()
                    .unwrap_or_else(|| "no-input".to_string()),
                status_type_text(status_type).to_string(),
                request_id
                    .clone()
                    .unwrap_or_else(|| "no-request".to_string()),
                attempt.map_or_else(|| "no-attempt".to_string(), |attempt| attempt.to_string()),
                timestamp.clone().unwrap_or_else(|| "no-time".to_string()),
            ]
            .join(":")
        },
        str::to_string,
    );

    let request_header_count = non_negative_integer_value(payload.get("requestHeaderCount"))
        .unwrap_or(request_headers.len() as u64);
    let response_header_count = non_negative_integer_value(payload.get("responseHeaderCount"))
        .unwrap_or(response_headers.len() as u64);
    Some(ZCodeTaskNetworkDebugStatus {
        type_: ZCodeTaskNetworkDebugStatusTag::Value,
        task_id: params.task_id.to_string(),
        trace_id: params.trace_id.clone(),
        input_id: params.input_id.filter(|id| !id.is_empty()).cloned(),
        query_id: resolved_query_id.filter(|id| !id.is_empty()),
        event_key,
        event_id: params
            .event_id
            .filter(|id| !id.is_empty())
            .map(str::to_string),
        status_type,
        request_id,
        provider_id: string_value(model.get("providerId")),
        model_id: string_value(model.get("modelId")),
        provider_kind: string_value(payload.get("providerKind")),
        transport: string_value(payload.get("transport")),
        base_url: string_value(payload.get("baseURL")),
        query_source: string_value(payload.get("querySource")),
        attempt,
        max_attempts: positive_integer_value(payload.get("maxAttempts")),
        next_attempt: positive_integer_value(payload.get("nextAttempt")),
        retryable: payload.get("retryable").and_then(Value::as_bool),
        status_code: non_negative_integer_value(payload.get("statusCode")),
        duration_ms: non_negative_number_value(payload.get("durationMs")),
        delay_ms: non_negative_number_value(payload.get("delayMs")),
        idle_ms: non_negative_number_value(payload.get("idleMs")),
        timeout_ms: non_negative_number_value(payload.get("timeoutMs")),
        reason: string_value(payload.get("reason")),
        message: string_value(payload.get("message")),
        timestamp,
        request_headers,
        response_headers,
        request_header_count,
        response_header_count,
    })
}

fn as_record(value: Option<&Value>) -> Option<&Map<String, Value>> {
    match value {
        Some(Value::Object(record)) => Some(record),
        _ => None,
    }
}

/// The string entries of a record, in `Object.entries` order.
fn string_record_value(value: Option<&Value>) -> Map<String, Value> {
    let Some(record) = as_record(value) else {
        return Map::new();
    };
    zc_json::stringify::js_entries(record)
        .into_iter()
        .filter(|(_, entry)| entry.is_string())
        .map(|(key, entry)| (key.clone(), entry.clone()))
        .collect()
}

fn string_value(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn non_negative_number_value(value: Option<&Value>) -> Option<f64> {
    let number = value?.as_f64()?;
    (number.is_finite() && number >= 0.0).then_some(number)
}

fn non_negative_integer_value(value: Option<&Value>) -> Option<u64> {
    non_negative_number_value(value)
        .filter(|number| number.fract() == 0.0)
        .map(|number| number as u64)
}

fn positive_integer_value(value: Option<&Value>) -> Option<u64> {
    non_negative_integer_value(value).filter(|number| *number > 0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn builds_the_event() {
        let payload = json!({"type": "model_retry_scheduled", "requestId": "r", "attempt": 2,
            "model": {"providerId": "p", "modelId": "m"}, "delayMs": 1.5,
            "requestHeaders": {"b": "1", "a": 2, "1": "x"}});
        let trace_id = "t".to_string();
        let event =
            zcode_task_network_debug_status_from_payload(ZCodeTaskNetworkDebugStatusParams {
                task_id: "task",
                trace_id: &trace_id,
                input_id: None,
                query_id: None,
                event_id: None,
                payload: payload.as_object().expect("map"),
            })
            .expect("an event");
        assert_eq!(
            event.event_key,
            "t:no-input:model_retry_scheduled:r:2:no-time"
        );
        assert_eq!(event.provider_id.as_deref(), Some("p"));
        assert_eq!(event.delay_ms, Some(1.5));
        assert_eq!(
            zc_json::stringify::to_string(&Value::Object(event.request_headers.clone())),
            r#"{"1":"x","b":"1"}"#
        );
        assert_eq!(event.request_header_count, 2);
        let other = json!({"type": "something_else"});
        assert!(
            zcode_task_network_debug_status_from_payload(ZCodeTaskNetworkDebugStatusParams {
                task_id: "task",
                trace_id: &trace_id,
                input_id: None,
                query_id: None,
                event_id: None,
                payload: other.as_object().expect("map"),
            })
            .is_none()
        );
    }
}
