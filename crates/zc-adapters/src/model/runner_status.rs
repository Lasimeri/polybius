//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-status.ts` (432 lines): the status
//! context of a model request and the delivery of its network status events.
//!
//! Differences from the TypeScript:
//! - `crypto.randomUUID()` is `zc_contracts::events::session_events::random_uuid`;
//!   `new Date().toISOString()` is the ISO form of the wall clock (`status_timestamp`).
//! - A `ModelStatusSink` of the contracts cannot fail (`publish` returns nothing), so the
//!   `Promise.allSettled` delivery and its "sink failed" warnings have no failing branch: each
//!   sink is called in turn.
//! - `publishFailure` receives the thrown error as `&dyn Error` (the adapter error record is
//!   carried by `AiError`).
//! - The `model_request_queued` / `model_request_admitted` publishers are functions of the
//!   attempt instead of closures returned in an object.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_aisdk::error::AiError;
use zc_contracts::Logger;
use zc_contracts::events::session_events::random_uuid;
use zc_contracts::interfaces::shared::create_trace_id;
use zc_contracts::logging::logger::LogContext;
use zc_contracts::model::index::{
    ModelFailureReason, ModelNetworkStatusBase, ModelNetworkStatusEvent,
    ModelRequestAdmittedStatusEvent, ModelRequestBaseStatusEvent,
    ModelRequestObservationStatusEvent, ModelRequestSessionType, ModelStatusSink,
    ModelStreamRecoveryStatus, ModelTransportKind,
};
use zc_contracts::telemetry::index::{
    ModelApiActorKind, ModelApiOperation, ModelReasoningCallHint, ModelReasoningCapabilityStatus,
    ModelReasoningControlType, ModelReasoningObservation, ModelReasoningState,
    ResolvedModelApiCallObservation, resolve_model_api_call_observation,
};

use super::request_security::ModelRequestObservationSource;
use super::retry_budget::UNBOUNDED_RETRY_MAX_ATTEMPTS;
pub use super::runner_attribution::{
    create_model_request_attribution_headers, normalize_model_session_id_for_attribution,
    resolve_model_request_session_type,
};
use super::runner_record::string_metadata;
use super::runner_runtime::{AiSdkModelTextRequest, ResolvedAiSdkModel};

/// `ModelStatusContext`.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelStatusContext {
    /// `traceId`.
    pub trace_id: String,
    /// `queryId`.
    pub query_id: Option<String>,
    /// `sessionId`.
    pub session_id: Option<String>,
    /// `turnId`.
    pub turn_id: Option<String>,
    /// `parentSessionId`.
    pub parent_session_id: Option<String>,
    /// `toolCallId`.
    pub tool_call_id: Option<String>,
    /// `spanId`.
    pub span_id: Option<String>,
    /// `parentSpanId`.
    pub parent_span_id: Option<String>,
    /// `querySource`.
    pub query_source: Option<String>,
    /// `requestId`.
    pub request_id: String,
    /// `providerId`.
    pub provider_id: String,
    /// `modelId`.
    pub model_id: String,
    /// `modelRequestSessionType`.
    pub model_request_session_type: ModelRequestSessionType,
    /// `baseURL`.
    pub base_url: Option<String>,
    /// `providerKind`.
    pub provider_kind: Option<String>,
    /// `transport`.
    pub transport: ModelTransportKind,
    /// `maxAttempts` (0 is unbounded).
    pub max_attempts: i64,
    /// `streamRecovery`.
    pub stream_recovery: Option<ModelStreamRecoveryStatus>,
    /// `modelCall`.
    pub model_call: ResolvedModelApiCallObservation,
}

/// The input of [`create_status_context`].
pub struct CreateStatusContextInput<'a> {
    /// `maxAttempts`.
    pub max_attempts: i64,
    /// `request`.
    pub request: &'a AiSdkModelTextRequest,
    /// `resolved`.
    pub resolved: &'a ResolvedAiSdkModel,
    /// `transport`.
    pub transport: ModelTransportKind,
}

fn metadata_string(metadata: &Map<String, Value>, key: &str) -> Option<String> {
    metadata.get(key).and_then(string_metadata)
}

/// `createStatusContext`.
pub fn create_status_context(input: CreateStatusContextInput<'_>) -> ModelStatusContext {
    let metadata = input.request.metadata.clone().unwrap_or_default();
    let trace = input.request.trace_context.as_ref();
    let query_source = metadata_string(&metadata, "querySource");
    let resolved_call = resolve_model_api_call_observation(
        query_source.as_deref(),
        input.request.model_call.as_ref(),
    );
    let operation = resolved_call
        .operation
        .unwrap_or(ModelApiOperation::AgentStep);
    let actor_kind = resolved_call
        .actor_kind
        .unwrap_or(ModelApiActorKind::MainAgent);
    let span_id = trace
        .and_then(|t| t.span_id.clone())
        .or_else(|| metadata_string(&metadata, "spanId"));
    let step_index = resolved_call.step_index.or_else(|| {
        metadata
            .get("stepIndex")
            .and_then(Value::as_f64)
            .or_else(|| metadata.get("iteration").and_then(Value::as_f64))
            .map(|n| n as i64)
    });
    ModelStatusContext {
        base_url: input.resolved.base_url.clone(),
        max_attempts: input.max_attempts,
        provider_id: input.resolved.provider_id.clone(),
        model_id: input.resolved.model_id.clone(),
        model_request_session_type: resolve_model_request_session_type(
            input.request.model_request_session_type,
            operation,
            actor_kind,
        ),
        request_id: metadata_string(&metadata, "requestId").unwrap_or_else(random_uuid),
        session_id: trace
            .and_then(|t| t.session_id.clone())
            .or_else(|| metadata_string(&metadata, "sessionId")),
        span_id: span_id.clone(),
        parent_span_id: trace
            .and_then(|t| t.parent_span_id.clone())
            .or_else(|| metadata_string(&metadata, "parentSpanId"))
            .or_else(|| metadata_string(&metadata, "parentId")),
        query_source,
        query_id: trace
            .and_then(|t| t.query_id.clone())
            .or_else(|| metadata_string(&metadata, "queryId")),
        trace_id: trace
            .map(|t| t.trace_id.clone())
            .or_else(|| metadata_string(&metadata, "traceId"))
            .unwrap_or_else(create_trace_id),
        provider_kind: Some(input.resolved.provider_kind.as_str().to_string()),
        stream_recovery: input.request.stream_recovery.clone(),
        transport: input.transport,
        turn_id: trace
            .and_then(|t| t.turn_id.clone())
            .or_else(|| metadata_string(&metadata, "turnId")),
        parent_session_id: metadata_string(&metadata, "parentSessionId"),
        tool_call_id: metadata_string(&metadata, "toolCallId"),
        model_call: ResolvedModelApiCallObservation {
            operation,
            actor_kind,
            operation_id: resolved_call.operation_id.clone().or(span_id),
            logical_call_id: resolved_call.logical_call_id.clone().unwrap_or_default(),
            call_cause: resolved_call.call_cause,
            previous_logical_call_id: resolved_call.previous_logical_call_id.clone(),
            runtime_surface: resolved_call.runtime_surface,
            agent_name: resolved_call
                .agent_name
                .clone()
                .or_else(|| metadata_string(&metadata, "agentName")),
            step_index,
            reasoning: initial_reasoning_observation(resolved_call.reasoning.as_ref(), None),
            attributes: resolved_call.attributes.clone(),
        },
    }
}

/// `createAttemptStatusContext`: an adapter retry is a new physical provider request; reusing
/// the first request id would mix up upstream logs and retry-after diagnostics.
pub fn create_attempt_status_context(
    status_context: &ModelStatusContext,
    attempt: i64,
) -> ModelStatusContext {
    if attempt <= 1 {
        return status_context.clone();
    }
    ModelStatusContext {
        request_id: random_uuid(),
        ..status_context.clone()
    }
}

fn initial_reasoning_observation(
    hint: Option<&ModelReasoningCallHint>,
    model_variant: Option<String>,
) -> ModelReasoningObservation {
    let explicit = hint.and_then(|h| h.explicit.as_ref());
    ModelReasoningObservation {
        capability: ModelReasoningCapabilityStatus::Unknown,
        requested_control: explicit
            .and_then(|e| e.control_type)
            .unwrap_or(ModelReasoningControlType::ProviderDefault),
        requested_state: explicit
            .map(|e| e.state)
            .unwrap_or(ModelReasoningState::ProviderDefault),
        requested_level: hint
            .and_then(|h| h.requested_level.clone())
            .or(model_variant),
        requested_budget_tokens: None,
        effective_control: explicit
            .and_then(|e| e.control_type)
            .unwrap_or(ModelReasoningControlType::Unknown),
        effective_state: explicit
            .map(|e| e.state)
            .unwrap_or(ModelReasoningState::Unknown),
        effective_level: Some(
            explicit
                .and_then(|e| e.effective_level.clone())
                .unwrap_or_else(|| {
                    if explicit.is_some_and(|e| e.state == ModelReasoningState::Disabled) {
                        "disabled".into()
                    } else {
                        "unknown".into()
                    }
                }),
        ),
        effective_budget_tokens: explicit.and_then(|e| e.effective_budget_tokens),
    }
}

/// `new Date().toISOString()`.
pub fn status_timestamp() -> String {
    let wall_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    zc_json::date::to_iso(wall_ms)
}

/// `{ ...statusContext, attempt, timestamp }`: the base of a status event.
pub fn status_event_base(
    status_context: &ModelStatusContext,
    attempt: i64,
) -> ModelNetworkStatusBase {
    ModelNetworkStatusBase {
        timestamp: status_timestamp(),
        trace_id: status_context.trace_id.clone(),
        query_id: status_context.query_id.clone(),
        session_id: status_context.session_id.clone(),
        turn_id: status_context.turn_id.clone(),
        parent_session_id: status_context.parent_session_id.clone(),
        tool_call_id: status_context.tool_call_id.clone(),
        span_id: status_context.span_id.clone(),
        parent_span_id: status_context.parent_span_id.clone(),
        query_source: status_context.query_source.clone(),
        request_id: status_context.request_id.clone(),
        provider_id: status_context.provider_id.clone(),
        model_id: status_context.model_id.clone(),
        model_request_session_type: Some(status_context.model_request_session_type),
        base_url: status_context.base_url.clone(),
        provider_kind: status_context.provider_kind.clone(),
        transport: status_context.transport,
        attempt,
        max_attempts: status_context.max_attempts,
        stream_recovery: status_context.stream_recovery.clone(),
        request_headers: None,
        response_headers: None,
        request_header_count: None,
        response_header_count: None,
        model_call: Some(status_context.model_call.clone()),
    }
}

/// The options of [`publish_model_status`].
#[derive(Clone, Default)]
pub struct PublishModelStatusOptions<'a> {
    /// The attempt's admission ticket: the attempt's own status sink, from which the governor
    /// reads the outcome. Same delivery discipline as the request and telemetry sinks.
    pub admission_ticket: Option<Arc<dyn ModelStatusSink>>,
    /// `requestObservations`.
    pub request_observations: Option<Arc<dyn ModelRequestObservationSource>>,
    /// `failureError`.
    pub failure_error: Option<&'a AiError>,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `requestStatusSink`.
    pub request_status_sink: Option<Arc<dyn ModelStatusSink>>,
    /// `statusSink`.
    pub status_sink: Option<Arc<dyn ModelStatusSink>>,
}

/// `admissionWaitPublishers(...).onQueued()`: the attempt waits for admission. There is no
/// ticket yet, so the event does not go to a ticket.
pub fn publish_admission_queued(
    status_context: &ModelStatusContext,
    attempt: i64,
    options: &PublishModelStatusOptions<'_>,
) {
    publish_model_status(
        &ModelNetworkStatusEvent::ModelRequestQueued(ModelRequestBaseStatusEvent {
            base: status_event_base(status_context, attempt),
        }),
        options,
    );
}

/// `admissionWaitPublishers(...).onAdmitted(queuedMs)`.
pub fn publish_admission_admitted(
    status_context: &ModelStatusContext,
    attempt: i64,
    queued_ms: i64,
    options: &PublishModelStatusOptions<'_>,
) {
    publish_model_status(
        &ModelNetworkStatusEvent::ModelRequestAdmitted(ModelRequestAdmittedStatusEvent {
            base: status_event_base(status_context, attempt),
            queued_ms,
        }),
        options,
    );
}

/// `publishModelStatus`.
pub fn publish_model_status(
    event: &ModelNetworkStatusEvent,
    options: &PublishModelStatusOptions<'_>,
) {
    log_status_event(event, options.logger.as_deref());
    publish_request_observations(event, options);

    if let Some(ticket) = &options.admission_ticket {
        ticket.publish(event);
    }
    if let Some(status_sink) = &options.status_sink {
        if let Some(request_sink) = &options.request_status_sink
            && !Arc::ptr_eq(request_sink, status_sink)
        {
            request_sink.publish(event);
        }
        match (event, options.failure_error) {
            (ModelNetworkStatusEvent::ModelRequestFailed(failed), Some(error)) => {
                status_sink.publish_failure(failed, error);
            }
            _ => status_sink.publish(event),
        }
    } else if let Some(request_sink) = &options.request_status_sink {
        request_sink.publish(event);
    }
}

/// Before an attempt's terminal event, the signer's observations of the request id are taken
/// and sent to the process telemetry sink only (before the terminal event: the recorder frees
/// the attempt's span writer when it sees it). The fetch layer has already logged them.
fn publish_request_observations(
    event: &ModelNetworkStatusEvent,
    options: &PublishModelStatusOptions<'_>,
) {
    if !matches!(
        event,
        ModelNetworkStatusEvent::ModelRequestCompleted(_)
            | ModelNetworkStatusEvent::ModelRequestFailed(_)
    ) {
        return;
    }
    let Some(store) = &options.request_observations else {
        return;
    };
    let observations = store.take(&event.base().request_id);
    let Some(status_sink) = options
        .status_sink
        .as_ref()
        .filter(|_| !observations.is_empty())
    else {
        return;
    };
    for observation in observations {
        status_sink.publish(&ModelNetworkStatusEvent::ModelRequestObservation(
            ModelRequestObservationStatusEvent::of(event, observation),
        ));
    }
}

/// `publishModelTelemetryMilestone`: provider stream milestones go to the process telemetry
/// sink only, never to a session event; the request status sink carries product status.
pub fn publish_model_telemetry_milestone(
    event: &ModelNetworkStatusEvent,
    logger: Option<&dyn Logger>,
    status_sink: Option<&Arc<dyn ModelStatusSink>>,
) {
    log_status_event(event, logger);
    if let Some(sink) = status_sink {
        sink.publish(event);
    }
}

/// `modelStatusContextToLogContext`.
pub fn model_status_context_to_log_context(
    status_context: &ModelStatusContext,
    attempt: i64,
) -> Map<String, Value> {
    log_context_fields(
        attempt,
        status_context.base_url.as_deref(),
        status_context.max_attempts,
        &status_context.model_id,
        status_context.parent_span_id.as_deref(),
        &status_context.provider_id,
        status_context.provider_kind.as_deref(),
        status_context.query_id.as_deref(),
        status_context.query_source.as_deref(),
        &status_context.request_id,
        status_context.session_id.as_deref(),
        status_context.span_id.as_deref(),
        &status_context.trace_id,
        status_context.transport,
        status_context.turn_id.as_deref(),
    )
}

#[allow(clippy::too_many_arguments)] // the fifteen fields of the TypeScript record
fn log_context_fields(
    attempt: i64,
    base_url: Option<&str>,
    max_attempts: i64,
    model_id: &str,
    parent_span_id: Option<&str>,
    provider_id: &str,
    provider_kind: Option<&str>,
    query_id: Option<&str>,
    query_source: Option<&str>,
    request_id: &str,
    session_id: Option<&str>,
    span_id: Option<&str>,
    trace_id: &str,
    transport: ModelTransportKind,
    turn_id: Option<&str>,
) -> Map<String, Value> {
    let mut context = Map::new();
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            context.insert(key.into(), value);
        }
    };
    put("attempt", Some(json!(attempt)));
    put("baseURL", base_url.map(|v| json!(v)));
    put("maxAttempts", Some(json!(max_attempts)));
    // maxAttempts 0 means unbounded: maxRetries is 0 as well, by intent, not by max(0, -1).
    let max_retries = if max_attempts as f64 == UNBOUNDED_RETRY_MAX_ATTEMPTS {
        0
    } else {
        (max_attempts - 1).max(0)
    };
    put("maxRetries", Some(json!(max_retries)));
    put("modelId", Some(json!(model_id)));
    put("parentSpanId", parent_span_id.map(|v| json!(v)));
    put("providerId", Some(json!(provider_id)));
    put("providerKind", provider_kind.map(|v| json!(v)));
    put("queryId", query_id.map(|v| json!(v)));
    put("querySource", query_source.map(|v| json!(v)));
    put("requestId", Some(json!(request_id)));
    put("sessionId", session_id.map(|v| json!(v)));
    put("spanId", span_id.map(|v| json!(v)));
    put("traceId", Some(json!(trace_id)));
    put("transport", serde_json::to_value(transport).ok());
    put("turnId", turn_id.map(|v| json!(v)));
    context
}

fn model_status_log_context(event: &ModelNetworkStatusEvent) -> Map<String, Value> {
    let base = event.base();
    log_context_fields(
        base.attempt,
        base.base_url.as_deref(),
        base.max_attempts,
        &base.model_id,
        base.parent_span_id.as_deref(),
        &base.provider_id,
        base.provider_kind.as_deref(),
        base.query_id.as_deref(),
        base.query_source.as_deref(),
        &base.request_id,
        base.session_id.as_deref(),
        base.span_id.as_deref(),
        &base.trace_id,
        base.transport,
        base.turn_id.as_deref(),
    )
}

/// A log context from a record of fields (the typed keys of `LogContext` are taken out, the
/// rest stay in `extra` in order).
pub fn to_log_context(fields: Map<String, Value>) -> LogContext {
    serde_json::from_value(Value::Object(fields)).unwrap_or_default()
}

fn log_with(fields: Map<String, Value>, extra: &[(&str, Option<Value>)]) -> LogContext {
    let mut fields = fields;
    for (key, value) in extra {
        if let Some(value) = value {
            fields.insert((*key).into(), value.clone());
        }
    }
    to_log_context(fields)
}

fn log_status_event(event: &ModelNetworkStatusEvent, logger: Option<&dyn Logger>) {
    let Some(logger) = logger else {
        return;
    };
    let base = model_status_log_context(event);
    match event {
        ModelNetworkStatusEvent::ModelRequestQueued(_) => logger.debug(
            "Model request queued for admission",
            Some(&log_with(
                base,
                &[
                    ("event", Some(json!("model.request.queued"))),
                    ("status", Some(json!("waiting"))),
                ],
            )),
        ),
        ModelNetworkStatusEvent::ModelRequestAdmitted(admitted) => logger.debug(
            "Model request admitted",
            Some(&log_with(
                base,
                &[
                    ("event", Some(json!("model.request.admitted"))),
                    ("queuedMs", Some(json!(admitted.queued_ms))),
                    ("status", Some(json!("started"))),
                ],
            )),
        ),
        ModelNetworkStatusEvent::ModelRequestStarted(_) => logger.debug(
            "Model request attempt started",
            Some(&log_with(
                base,
                &[
                    ("event", Some(json!("model.request.started"))),
                    ("status", Some(json!("started"))),
                ],
            )),
        ),
        ModelNetworkStatusEvent::ModelRequestCompleted(completed) => logger.info(
            "Model request completed",
            Some(&log_with(
                base,
                &[
                    ("durationMs", Some(json!(completed.duration_ms))),
                    ("event", Some(json!("model.request.completed"))),
                    (
                        "finishReason",
                        completed.finish_reason.as_ref().map(|r| json!(r)),
                    ),
                    ("status", Some(json!("completed"))),
                ],
            )),
        ),
        ModelNetworkStatusEvent::ModelRetryScheduled(retry) => logger.warn(
            "Model request retry scheduled",
            Some(&log_with(
                base,
                &[
                    ("delayMs", Some(json!(retry.delay_ms))),
                    ("event", Some(json!("model.retry.scheduled"))),
                    ("nextAttempt", Some(json!(retry.next_attempt))),
                    ("reason", serde_json::to_value(retry.reason).ok()),
                    ("status", Some(json!("waiting"))),
                    ("statusCode", retry.status_code.map(|c| json!(c))),
                    ("statusMessage", Some(json!(retry.message))),
                ],
            )),
        ),
        ModelNetworkStatusEvent::ModelRequestFailed(failed) => logger.warn(
            "Model request attempt failed",
            Some(&log_with(
                base,
                &[
                    ("durationMs", failed.duration_ms.map(|d| json!(d))),
                    ("event", Some(json!("model.request.failed"))),
                    ("reason", serde_json::to_value(failed.reason).ok()),
                    ("retryable", Some(json!(failed.retryable))),
                    (
                        "status",
                        Some(json!(if failed.reason == ModelFailureReason::Cancelled {
                            "cancelled"
                        } else {
                            "failed"
                        })),
                    ),
                    ("statusCode", failed.status_code.map(|c| json!(c))),
                    ("statusMessage", Some(json!(failed.message))),
                ],
            )),
        ),
        ModelNetworkStatusEvent::ModelStreamStalled(stalled) => logger.warn(
            "Model stream stalled",
            Some(&log_with(
                base,
                &[
                    ("event", Some(json!("model.stream.stalled"))),
                    ("idleMs", Some(json!(stalled.idle_ms))),
                    ("status", Some(json!("waiting"))),
                    ("statusMessage", Some(json!(stalled.message))),
                    ("timeoutMs", Some(json!(stalled.timeout_ms))),
                ],
            )),
        ),
        ModelNetworkStatusEvent::ModelFirstProviderEvent(milestone)
        | ModelNetworkStatusEvent::ModelFirstContent(milestone)
        | ModelNetworkStatusEvent::ModelFirstText(milestone) => {
            let kind = match event {
                ModelNetworkStatusEvent::ModelFirstProviderEvent(_) => "model_first_provider_event",
                ModelNetworkStatusEvent::ModelFirstContent(_) => "model_first_content",
                _ => "model_first_text",
            };
            logger.debug(
                "Model telemetry milestone observed",
                Some(&log_with(
                    base,
                    &[
                        ("elapsedMs", Some(json!(milestone.elapsed_ms))),
                        ("event", Some(json!(kind))),
                        ("status", Some(json!("completed"))),
                    ],
                )),
            );
        }
        // The fetch layer has already logged it; only telemetry delivery happens here.
        ModelNetworkStatusEvent::ModelRequestObservation(_) => {}
    }
}
