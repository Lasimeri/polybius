//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/model-status.ts` (142 lines): the
//! model status sink of a model request (network status events into the session and the log).
//!
//! Mapping: the caller's `events: SessionEvent[]` array, which the sink pushes into long after
//! `createModelStatusSink` returned, is a shared `Arc<Mutex<Vec<SessionEvent>>>` (a `&mut Vec`
//! cannot outlive the call; R-T10-3 asks lane t5 to change the trait signature to match). The
//! sink holds the runtime weakly: a sink that outlives its runtime publishes nothing. The
//! contracts' `ModelStatusSink::publish` returns nothing, so a failed `appendEvent` (a rejected
//! promise the adapter would see) is dropped there; the event is still pushed only after a
//! successful or skipped append, as in the original. `{ ...statusEvent, streamRecovery }` sets
//! the `streamRecovery` of the event's base. The log context reads the event's fields from its
//! JSON form; an `undefined` field is left out, as the logger's JSON does.

use std::sync::{Arc, Mutex, Weak};

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::model::index::{ModelNetworkStatusEvent, ModelStatusSink};
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::internal_turn_methods::CreateModelStatusSinkOptions;
use crate::runtime::methods::events::{append_event, create_event};

/// The sink `createModelStatusSink` returns.
struct RuntimeModelStatusSink {
    runtime: Weak<AgentRuntime>,
    trace_context: TraceContext,
    events: Arc<Mutex<Vec<SessionEvent>>>,
    options: CreateModelStatusSinkOptions,
}

impl ModelStatusSink for RuntimeModelStatusSink {
    fn publish(&self, status_event: &ModelNetworkStatusEvent) {
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        let event_payload = match &self.options.stream_recovery {
            Some(stream_recovery) => with_stream_recovery(status_event, stream_recovery.clone()),
            None => status_event.clone(),
        };
        if let Some(on_status) = &self.options.on_status {
            on_status(&event_payload);
        }
        log_model_network_status(&runtime, &event_payload, &self.trace_context);
        let event = create_event(
            &runtime,
            SessionEventType::ModelNetworkStatus,
            serde_json::to_value(&event_payload).unwrap_or(Value::Null),
            &self.trace_context,
        );
        if self.options.persist != Some(false)
            && append_event(&runtime, event.clone(), &self.trace_context).is_err()
        {
            return;
        }
        self.events
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(event);
    }
}

/// `{ ...statusEvent, streamRecovery }`.
fn with_stream_recovery(
    status_event: &ModelNetworkStatusEvent,
    stream_recovery: zc_contracts::model::index::ModelStreamRecoveryStatus,
) -> ModelNetworkStatusEvent {
    let mut event = status_event.clone();
    let base = match &mut event {
        ModelNetworkStatusEvent::ModelRequestQueued(event)
        | ModelNetworkStatusEvent::ModelRequestStarted(event) => &mut event.base,
        ModelNetworkStatusEvent::ModelRequestAdmitted(event) => &mut event.base,
        ModelNetworkStatusEvent::ModelRequestObservation(event) => &mut event.base,
        ModelNetworkStatusEvent::ModelRequestCompleted(event) => &mut event.base,
        ModelNetworkStatusEvent::ModelRequestFailed(event) => &mut event.base,
        ModelNetworkStatusEvent::ModelRetryScheduled(event) => &mut event.base,
        ModelNetworkStatusEvent::ModelStreamStalled(event) => &mut event.base,
        ModelNetworkStatusEvent::ModelFirstProviderEvent(event)
        | ModelNetworkStatusEvent::ModelFirstContent(event)
        | ModelNetworkStatusEvent::ModelFirstText(event) => &mut event.base,
    };
    base.stream_recovery = Some(stream_recovery);
    event
}

/// `createModelStatusSink(traceContext, events, options = {})`.
pub fn create_model_status_sink(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
    events: &Arc<Mutex<Vec<SessionEvent>>>,
    options: Option<CreateModelStatusSinkOptions>,
) -> Arc<dyn ModelStatusSink> {
    Arc::new(RuntimeModelStatusSink {
        runtime: runtime.weak(),
        trace_context: trace_context.clone(),
        events: events.clone(),
        options: options.unwrap_or_default(),
    })
}

/// Copies `source[key]` to `target[name]` when it is present (not `undefined`).
fn copy_field(target: &mut Map<String, Value>, name: &str, source: &Value, key: &str) {
    if let Some(value) = source.get(key).filter(|value| !value.is_null()) {
        target.insert(name.to_string(), value.clone());
    }
}

/// `logModelNetworkStatus(statusEvent, traceContext)`.
pub fn log_model_network_status(
    runtime: &AgentRuntime,
    status_event: &ModelNetworkStatusEvent,
    trace_context: &TraceContext,
) {
    let Some(logger) = runtime.lock().logger.clone() else {
        return;
    };
    let event = serde_json::to_value(status_event).unwrap_or(Value::Null);
    let recovery = event.get("streamRecovery").cloned().unwrap_or(Value::Null);
    let mut fields = Map::new();
    copy_field(&mut fields, "attempt", &event, "attempt");
    copy_field(&mut fields, "baseURL", &event, "baseURL");
    copy_field(&mut fields, "maxAttempts", &event, "maxAttempts");
    copy_field(&mut fields, "modelId", &event, "modelId");
    copy_field(&mut fields, "providerId", &event, "providerId");
    copy_field(&mut fields, "providerKind", &event, "providerKind");
    copy_field(&mut fields, "requestId", &event, "requestId");
    copy_field(&mut fields, "streamRecoveryAnchorId", &recovery, "anchorId");
    copy_field(
        &mut fields,
        "streamRecoveryFromRequestId",
        &recovery,
        "recoveredFromRequestId",
    );
    copy_field(
        &mut fields,
        "streamRecoveryMaxRetries",
        &recovery,
        "maxRetries",
    );
    copy_field(
        &mut fields,
        "streamRecoveryRetryNumber",
        &recovery,
        "retryNumber",
    );
    copy_field(&mut fields, "transport", &event, "transport");
    let context = |mut fields: Map<String, Value>, extra: &[(&str, &str)], status: &str| {
        for (name, key) in extra {
            copy_field(&mut fields, name, &event, key);
        }
        fields.insert("module".to_string(), json!("core.runtime"));
        fields.insert("status".to_string(), json!(status));
        trace_log_context(trace_context, Value::Object(fields))
    };
    let with_event = |fields: &Map<String, Value>, name: &str| {
        let mut fields = fields.clone();
        fields.insert("event".to_string(), json!(name));
        fields
    };
    match status_event {
        ModelNetworkStatusEvent::ModelRequestQueued(_) => logger.debug(
            "Model network request queued for admission",
            Some(&context(
                with_event(&fields, "model.network.queued"),
                &[],
                "waiting",
            )),
        ),
        ModelNetworkStatusEvent::ModelRequestAdmitted(_) => logger.debug(
            "Model network request admitted",
            Some(&context(
                with_event(&fields, "model.network.admitted"),
                &[("queuedMs", "queuedMs")],
                "started",
            )),
        ),
        ModelNetworkStatusEvent::ModelRequestStarted(_) => logger.debug(
            "Model network request started",
            Some(&context(
                with_event(&fields, "model.network.started"),
                &[],
                "started",
            )),
        ),
        ModelNetworkStatusEvent::ModelRequestCompleted(_) => logger.info(
            "Model network request completed",
            Some(&context(
                with_event(&fields, "model.network.completed"),
                &[
                    ("durationMs", "durationMs"),
                    ("finishReason", "finishReason"),
                ],
                "completed",
            )),
        ),
        ModelNetworkStatusEvent::ModelRequestFailed(_) => {
            let cancelled = event.get("reason").and_then(Value::as_str) == Some("cancelled");
            logger.warn(
                "Model network request failed",
                Some(&context(
                    with_event(&fields, "model.network.failed"),
                    &[
                        ("durationMs", "durationMs"),
                        ("reason", "reason"),
                        ("retryable", "retryable"),
                        ("statusCode", "statusCode"),
                        ("statusMessage", "message"),
                    ],
                    if cancelled { "cancelled" } else { "failed" },
                )),
            );
        }
        ModelNetworkStatusEvent::ModelRetryScheduled(_) => logger.warn(
            "Model network retry scheduled",
            Some(&context(
                with_event(&fields, "model.network.retry_scheduled"),
                &[
                    ("delayMs", "delayMs"),
                    ("nextAttempt", "nextAttempt"),
                    ("reason", "reason"),
                    ("statusCode", "statusCode"),
                    ("statusMessage", "message"),
                ],
                "waiting",
            )),
        ),
        ModelNetworkStatusEvent::ModelStreamStalled(_) => logger.warn(
            "Model network stream stalled",
            Some(&context(
                with_event(&fields, "model.network.stream_stalled"),
                &[
                    ("idleMs", "idleMs"),
                    ("statusMessage", "message"),
                    ("timeoutMs", "timeoutMs"),
                ],
                "waiting",
            )),
        ),
        ModelNetworkStatusEvent::ModelRequestObservation(_)
        | ModelNetworkStatusEvent::ModelFirstProviderEvent(_)
        | ModelNetworkStatusEvent::ModelFirstContent(_)
        | ModelNetworkStatusEvent::ModelFirstText(_) => {}
    }
}
