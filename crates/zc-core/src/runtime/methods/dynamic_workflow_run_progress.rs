//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-run-progress.ts` (203 lines).
//!
//! JS strings: `slice(0, n)` counts UTF-16 code units (`zc_json::utf16::slice`). The
//! notification meta types `sinceMs` and `cap` `u64`; `Math.floor` of a checked non-negative
//! finite number is converted with `as`.

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{DynamicWorkflowRunProgressPayload, SessionEventType};
use zc_contracts::tracing::tracer::TraceContext;
use zc_shared::zcode_protocol_v4::workflow_row_meta::{
    BackgroundResultOriginMeta, BackgroundResultSource, WorkflowNotificationEscalationKind,
    WorkflowNotificationEscalationMeta, WorkflowNotificationMeta, WorkflowNotificationStallKind,
    WorkflowNotificationStallMeta,
};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::internal_methods::DynamicWorkflowRunProgressInput;
use crate::runtime::methods::background_notifications::{
    BackgroundTaskNotificationInput, enqueue_background_task_notification,
};
use crate::runtime::methods::dynamic_workflow_blocked_reminder::note_workflow_reminder_run_event;
use crate::runtime::methods::dynamic_workflow_run_hole_notification::notify_hole_reached;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::types::RuntimeError;
use crate::runtime_task::workflow_notification_copy::{
    WorkflowEscalationNotificationInput, WorkflowStallNotificationInput,
    format_workflow_escalation_notification, format_workflow_stall_notification,
};

/// `recordDynamicWorkflowRunProgress(input)`: appends one workflow run progress event to the
/// **parent session** (the run has no session of its own).
///
/// An out-of-turn append: the parent session may be in a turn or idle; both must land. The
/// `rootTraceContext` is used on purpose instead of the current turn's trace: the turn id stays
/// empty and the event claims no turn (a cold-resume merge would otherwise put it at the end of
/// a finished turn).
pub fn record_dynamic_workflow_run_progress(
    runtime: &AgentRuntime,
    input: DynamicWorkflowRunProgressInput,
) -> Result<(), RuntimeError> {
    let DynamicWorkflowRunProgressInput {
        base: payload,
        trace_context: provided,
    } = input;
    let trace_context = match provided {
        Some(trace_context) => trace_context,
        None => runtime.lock().root_trace_context.clone(),
    };
    let payload_value =
        serde_json::to_value(&payload).map_err(|error| RuntimeError::new(error.to_string()))?;
    let event = create_event(
        runtime,
        SessionEventType::DynamicWorkflowRunProgress,
        payload_value,
        &trace_context,
    );
    append_event(runtime, event, &trace_context)?;
    note_workflow_reminder_run_event(runtime, &payload);
    notify_escalation_raised(runtime, &payload, &trace_context);
    notify_run_stalled(runtime, &payload, &trace_context);
    notify_hole_reached(runtime, &payload, &trace_context);
    Ok(())
}

/// The event kind of a run-level stall (the engine's `RunEvent.type`).
const RUN_STALLED_EVENT_TYPE: &str = "run-stalled";

fn warn(runtime: &AgentRuntime, message: &str, fields: Value) {
    let logger = runtime.lock().logger.clone();
    if let Some(logger) = logger {
        logger.warn(
            message,
            Some(&serde_json::from_value(fields).unwrap_or_default()),
        );
    }
}

fn run_label(runtime: &AgentRuntime, run_id: &str) -> String {
    let registry = runtime.lock().runtime_task_registry.clone();
    registry
        .get(run_id)
        .map(|task| task.description)
        .unwrap_or_else(|| run_id.to_string())
}

/// `run-stalled` becomes one model-visible in-run notification: exactly one per event, no
/// chasing, never throws (a malformed payload is skipped with a log line).
fn notify_run_stalled(
    runtime: &AgentRuntime,
    payload: &DynamicWorkflowRunProgressPayload,
    trace_context: &TraceContext,
) {
    if payload.event_type != RUN_STALLED_EVENT_TYPE {
        return;
    }
    let since_ms = payload
        .payload
        .get("sinceMs")
        .and_then(Value::as_f64)
        .filter(|since| since.is_finite() && *since >= 0.0);
    let Some(since_ms) = since_ms else {
        warn(
            runtime,
            "Dynamic workflow stall notification skipped: malformed payload",
            json!({
                "event": "dynamic_workflow.stall.notification_skipped",
                "module": "core.runtime",
                "runId": payload.run_id,
                "sequence": payload.sequence,
            }),
        );
        return;
    };
    let run_label = run_label(runtime, &payload.run_id);
    let reason = string_field(&payload.payload, "reason");
    let cap = payload
        .payload
        .get("cap")
        .and_then(Value::as_f64)
        .filter(|cap| cap.is_finite() && *cap >= 0.0)
        .map(f64::floor);
    let text = format_workflow_stall_notification(&WorkflowStallNotificationInput {
        run_label: run_label.clone(),
        run_id: payload.run_id.clone(),
        since_ms,
        reason: reason.clone(),
        cap: cap.map(|cap| cap as i64),
    });
    enqueue_background_task_notification(
        runtime,
        BackgroundTaskNotificationInput {
            origin_meta: Some(BackgroundResultOriginMeta {
                background_source: BackgroundResultSource::Workflow,
                title: run_label,
                work_id: payload.run_id.clone(),
                workflow_notification: Some(WorkflowNotificationMeta::Stall(
                    WorkflowNotificationStallMeta {
                        kind: WorkflowNotificationStallKind::Value,
                        since_ms: since_ms.floor() as u64,
                        reason: reason.map(|reason| zc_json::utf16::slice(&reason, 0, 64)),
                        cap: cap.map(|cap| cap as u64),
                    },
                )),
                workflow_blocked: None,
            }),
            task_id: Some(payload.run_id.clone()),
            text,
            tool_name: None,
            trace_context: trace_context.clone(),
        },
    );
}

/// The event kind of an escalation question (the engine's `RunEvent.type`, arriving as the
/// progress payload's `eventType`).
const ESCALATION_RAISED_EVENT_TYPE: &str = "escalation-raised";

/// `escalation-raised` becomes one model-visible in-run notification: exactly one per raise
/// (never re-sent here); `escalation-resolved` sends none; never throws.
fn notify_escalation_raised(
    runtime: &AgentRuntime,
    payload: &DynamicWorkflowRunProgressPayload,
    trace_context: &TraceContext,
) {
    if payload.event_type != ESCALATION_RAISED_EVENT_TYPE {
        return;
    }
    let qid = string_field(&payload.payload, "qid");
    let question = string_field(&payload.payload, "question");
    let (Some(qid), Some(question)) = (qid, question) else {
        warn(
            runtime,
            "Dynamic workflow escalation notification skipped: malformed payload",
            json!({
                "event": "dynamic_workflow.escalation.notification_skipped",
                "module": "core.runtime",
                "runId": payload.run_id,
                "sequence": payload.sequence,
            }),
        );
        return;
    };
    let run_label = run_label(runtime, &payload.run_id);
    let context = string_field(&payload.payload, "context");
    let actor = string_field(&payload.payload, "actorName")
        .unwrap_or_else(|| actor_ref_label(&payload.payload));
    let asked_at = payload
        .payload
        .get("askedAt")
        .and_then(Value::as_f64)
        .filter(|asked_at| asked_at.is_finite());
    let text = format_workflow_escalation_notification(&WorkflowEscalationNotificationInput {
        run_label: run_label.clone(),
        run_id: payload.run_id.clone(),
        qid: qid.clone(),
        actor: actor.clone(),
        question: question.clone(),
        context: context.clone(),
    });
    enqueue_background_task_notification(
        runtime,
        BackgroundTaskNotificationInput {
            origin_meta: Some(BackgroundResultOriginMeta {
                background_source: BackgroundResultSource::Workflow,
                title: run_label,
                work_id: payload.run_id.clone(),
                workflow_notification: Some(WorkflowNotificationMeta::Escalation(
                    WorkflowNotificationEscalationMeta {
                        kind: WorkflowNotificationEscalationKind::Value,
                        qid,
                        actor,
                        question: zc_json::utf16::slice(
                            &question,
                            0,
                            WORKFLOW_ESCALATION_TEXT_MAX_CHARS,
                        ),
                        context: context.map(|context| {
                            zc_json::utf16::slice(&context, 0, WORKFLOW_ESCALATION_TEXT_MAX_CHARS)
                        }),
                        asked_at,
                    },
                )),
                workflow_blocked: None,
            }),
            task_id: Some(payload.run_id.clone()),
            text,
            tool_name: None,
            trace_context: trace_context.clone(),
        },
    );
}

/// The bound of question / context in the manifest payload (shared schema: at most 4000
/// characters).
const WORKFLOW_ESCALATION_TEXT_MAX_CHARS: i64 = 4_000;

/// `{siteId, ordinal}` becomes `site@ordinal` (the engine's `refToString` shape); unreadable
/// gives "unknown actor".
fn actor_ref_label(payload: &Map<String, Value>) -> String {
    match payload.get("actor") {
        Some(Value::String(actor)) => actor.clone(),
        Some(Value::Object(actor)) => {
            let site_id = string_field(actor, "siteId");
            match (site_id, actor.get("ordinal").and_then(Value::as_f64)) {
                (Some(site_id), Some(ordinal)) => {
                    format!("{site_id}@{}", zc_json::number::to_js_string(ordinal))
                }
                _ => "unknown actor".to_string(),
            }
        }
        _ => "unknown actor".to_string(),
    }
}

fn string_field(payload: &Map<String, Value>, key: &str) -> Option<String> {
    match payload.get(key)? {
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        _ => None,
    }
}

/// Values pinned by `lanes/t5/untested_files_probe.ts` (2026-12-21, rows `progress.*`).
#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::AgentRuntimeConfig;

    fn progress(
        sequence: i64,
        event_type: &str,
        payload: Value,
    ) -> DynamicWorkflowRunProgressInput {
        DynamicWorkflowRunProgressInput {
            base: DynamicWorkflowRunProgressPayload {
                run_id: "run-1".to_string(),
                tool_call_id: None,
                sequence,
                event_type: event_type.to_string(),
                payload: serde_json::from_value(payload).unwrap(),
                truncated: None,
                actor_session_id: None,
                launch_input_id: None,
            },
            trace_context: None,
        }
    }

    #[test]
    fn each_progress_lands_on_the_parent_session_under_the_root_trace_without_a_turn() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let (store, session_id, root_trace_id) = {
            let internal = runtime.lock();
            (
                internal.event_store.clone(),
                internal.session_id.clone(),
                internal.root_trace_context.trace_id.clone(),
            )
        };
        let before = store.get_events(&session_id).unwrap().len();
        record_dynamic_workflow_run_progress(
            &runtime,
            progress(3, "node-started", json!({ "nodeId": "n1" })),
        )
        .unwrap();
        // run-stalled without sinceMs: the event lands, the notification is skipped.
        record_dynamic_workflow_run_progress(
            &runtime,
            progress(4, "run-stalled", json!({ "reason": "x" })),
        )
        .unwrap();
        let events = store.get_events(&session_id).unwrap()[before..].to_vec();
        assert_eq!(events.len(), 2);
        assert!(
            events
                .iter()
                .all(|event| event.type_ == SessionEventType::DynamicWorkflowRunProgress)
        );
        assert_eq!(
            events
                .iter()
                .map(|event| event.payload.clone())
                .collect::<Vec<_>>(),
            vec![
                json!({"runId":"run-1","sequence":3,"eventType":"node-started","payload":{"nodeId":"n1"}}),
                json!({"runId":"run-1","sequence":4,"eventType":"run-stalled","payload":{"reason":"x"}}),
            ]
        );
        assert!(events.iter().all(|event| event.turn_id.is_none()));
        assert!(events.iter().all(|event| event.trace_id == root_trace_id));
    }
}
