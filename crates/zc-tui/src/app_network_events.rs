//! Port of `apps/zcode-cli/packages/tui/src/app-network-events.ts`: network request events as
//! rows of the sidebar's request list (newest first, at most 8) and model request statuses.
//!
//! `new Date().toISOString()` is [`SessionEventHandlers::now_ms`] as an ISO string, so that a
//! test can fix the clock.

use serde_json::{Map, Value};
use zc_i18n::types::{TuiCopy, TuiModelRetryScheduledInput};

use crate::app_event_data::model_network_request_target_from_payload;
use crate::app_events::{SessionEventHandlers, SetStateAction};
use crate::app_model::{NetworkRequest, NetworkRequestStatus};
use crate::state::{format_duration, number_field, string_field};

const MAX_NETWORK_REQUESTS: usize = 8;
const MODEL_HTTP_METHOD: &str = "POST";
const MODEL_NETWORK_SOURCE: &str = "model";
const UNKNOWN_NETWORK_SOURCE: &str = "unknown";

/// A `network_request_status` event as a request row.
pub fn apply_network_request_event(
    payload: &Map<String, Value>,
    handlers: &mut dyn SessionEventHandlers,
) {
    let (Some(request_id), Some(method), Some(url)) = (
        string_field(payload, "requestId"),
        string_field(payload, "method"),
        string_field(payload, "url"),
    ) else {
        return;
    };
    let status = match payload.get("status").and_then(Value::as_str) {
        Some("pending") => NetworkRequestStatus::Pending,
        Some("complete") => NetworkRequestStatus::Complete,
        Some("error") => NetworkRequestStatus::Error,
        _ => return,
    };

    let now = zc_json::date::to_iso(handlers.now_ms());
    let request = NetworkRequest {
        attempt: number_field(payload, "attempt"),
        completed_at: string_field(payload, "completedAt").map(str::to_string),
        duration_ms: number_field(payload, "durationMs"),
        error: string_field(payload, "error").map(str::to_string),
        id: request_id.to_string(),
        method: method.to_string(),
        model: None,
        provider: None,
        request_id: request_id.to_string(),
        source: string_field(payload, "source")
            .unwrap_or(UNKNOWN_NETWORK_SOURCE)
            .to_string(),
        started_at: string_field(payload, "startedAt")
            .map(str::to_string)
            .unwrap_or_else(|| now.clone()),
        status,
        status_code: number_field(payload, "statusCode"),
        updated_at: now,
        url: url.to_string(),
    };

    handlers.set_network_requests(SetStateAction::Update(Box::new(move |current| {
        prepend_network_request(current, request)
    })));
}

/// A `model_network_status` event as a request row, and the status of a retry, failure or
/// stall.
pub fn apply_model_network_event(
    payload: &Map<String, Value>,
    handlers: &mut dyn SessionEventHandlers,
    copy: &TuiCopy,
) {
    let (Some(type_), Some(request_id)) = (
        string_field(payload, "type"),
        string_field(payload, "requestId"),
    ) else {
        return;
    };

    let target = model_network_request_target_from_payload(payload);
    let now = zc_json::date::to_iso(handlers.now_ms());
    let status = match type_ {
        "model_request_failed" | "model_stream_stalled" => NetworkRequestStatus::Error,
        "model_request_completed" => NetworkRequestStatus::Complete,
        _ => NetworkRequestStatus::Pending,
    };
    let request = NetworkRequest {
        attempt: number_field(payload, "attempt"),
        completed_at: (status != NetworkRequestStatus::Pending).then(|| now.clone()),
        duration_ms: number_field(payload, "durationMs"),
        error: string_field(payload, "message")
            .or_else(|| string_field(payload, "reason"))
            .map(str::to_string),
        id: request_id.to_string(),
        method: MODEL_HTTP_METHOD.to_string(),
        model: target.model,
        provider: target.provider,
        request_id: request_id.to_string(),
        source: MODEL_NETWORK_SOURCE.to_string(),
        started_at: now.clone(),
        status,
        status_code: number_field(payload, "statusCode"),
        updated_at: now,
        url: target.url,
    };
    handlers.set_network_requests(SetStateAction::Update(Box::new(move |current| {
        prepend_network_request(current, request)
    })));

    match type_ {
        "model_retry_scheduled" => {
            let attempt = number_field(payload, "attempt").unwrap_or(1.0);
            let max_attempts = number_field(payload, "maxAttempts").unwrap_or(attempt);
            let delay = format_duration(number_field(payload, "delayMs"));
            let reason = string_field(payload, "reason").unwrap_or("retry");
            handlers.set_status((copy.model.retry_scheduled)(&TuiModelRetryScheduledInput {
                attempt: attempt as i64,
                delay: &delay,
                max_attempts: max_attempts as i64,
                reason,
            }));
        }
        "model_request_failed" => {
            let message = string_field(payload, "message").unwrap_or("request failed");
            handlers.set_status((copy.model.request_failed)(message));
        }
        "model_stream_stalled" => {
            handlers.set_status(copy.model.stream_stalled.to_string());
        }
        _ => {}
    }
}

fn prepend_network_request(
    current: Vec<NetworkRequest>,
    request: NetworkRequest,
) -> Vec<NetworkRequest> {
    let mut next = Vec::with_capacity(current.len() + 1);
    let id = request.id.clone();
    next.push(request);
    next.extend(current.into_iter().filter(|item| item.id != id));
    next.truncate(MAX_NETWORK_REQUESTS);
    next
}
