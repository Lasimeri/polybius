//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-run-hole-notification.ts` (148 lines).
//!
//! `hole-reached` becomes one model-visible in-run notification (docs/dynamic-workflow/
//! transcript-and-notifications.md, the `hole` payload). Split from
//! dynamic_workflow_run_progress.rs, the same three rules as the escalation and stall emitters
//! there: **exactly one notification per `hole-reached`**; **`hole-filled` sends none**; **never
//! throws** (an observation surface; the truth of the run is in the journal).
//!
//! The event payload carries only the site, the name and the prompt; the notification also
//! states the type, the draft path and line, and the phases around the hole: compile products
//! that live on the snapshot's `holes[]` and `scriptPath`. So the port snapshot is read once
//! (bounded: once per hole); when the port is absent or the read fails, the fields the payload
//! itself carries are used and the notification goes out with fewer sentences.
//!
//! JS numbers: `ordinal` and `line` of the payload are finite numbers in the original; the
//! notification meta types them `u64`, so a finite number is converted with `as` (a negative or
//! fractional engine value, which the engine never writes, would saturate or truncate here).

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::DynamicWorkflowRunProgressPayload;
use zc_contracts::interfaces::dynamic_workflow_run_hole_port::DynamicWorkflowRunHole;
use zc_contracts::tracing::tracer::TraceContext;
use zc_shared::zcode_protocol_v4::workflow_row_meta::{
    BackgroundResultOriginMeta, BackgroundResultSource, WorkflowNotificationHoleKind,
    WorkflowNotificationHoleMeta, WorkflowNotificationMeta,
};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::methods::background_notifications::{
    BackgroundTaskNotificationInput, enqueue_background_task_notification,
};
use crate::runtime_task::workflow_notification_copy::{
    WorkflowHoleNotificationInput, format_workflow_hole_notification,
};

/// The event kind of a reached hole (the engine's `RunEvent.type`).
pub const HOLE_REACHED_EVENT_TYPE: &str = "hole-reached";

/// The bound of the prompt in the manifest payload and the notification (spec: 4000 characters,
/// a cut ends with an ellipsis, the same bound as the escalation notification).
const WORKFLOW_HOLE_PROMPT_MAX_CHARS: usize = 4_000;
const PROMPT_ELLIPSIS: &str = "\u{2026}";

/// `notifyHoleReached(payload, traceContext)`.
pub fn notify_hole_reached(
    runtime: &AgentRuntime,
    payload: &DynamicWorkflowRunProgressPayload,
    trace_context: &TraceContext,
) {
    if payload.event_type != HOLE_REACHED_EVENT_TYPE {
        return;
    }
    let instance = payload.payload.get("instance").and_then(Value::as_object);
    let site_id = string_field(instance, "siteId");
    let ordinal = number_field(instance, "ordinal");
    let name = string_field(Some(&payload.payload), "name");
    let (Some(site_id), Some(ordinal), Some(name)) = (site_id, ordinal, name) else {
        let logger = runtime.lock().logger.clone();
        if let Some(logger) = logger {
            logger.warn(
                "Dynamic workflow hole notification skipped: malformed payload",
                Some(
                    &serde_json::from_value(json!({
                        "event": "dynamic_workflow.hole.notification_skipped",
                        "module": "core.runtime",
                        "runId": payload.run_id,
                        "sequence": payload.sequence,
                    }))
                    .unwrap_or_default(),
                ),
            );
        }
        return;
    };

    let snapshot = read_hole_snapshot(runtime, &payload.run_id, &site_id, ordinal);
    // The display-name fallback chain is the one of the other two notifications: the registry
    // entry's description, then the runId.
    let registry = runtime.lock().runtime_task_registry.clone();
    let run_label = registry
        .get(&payload.run_id)
        .map(|task| task.description)
        .unwrap_or_else(|| payload.run_id.clone());
    let fields = Some(&payload.payload);
    let prompt = bound_prompt(string_field(fields, "prompt"));
    // Type, line and phases come from the snapshot's hole entry; a payload value (a future
    // engine version) wins.
    let hole = snapshot.hole.as_ref();
    let type_ = string_field(fields, "type")
        .or_else(|| hole.map(|hole| hole.type_.clone()))
        .unwrap_or_else(|| "unknown".to_string());
    let line = number_field(fields, "line")
        .or_else(|| hole.and_then(|hole| hole.line.map(|line| line as f64)));
    let before =
        string_field(fields, "before").or_else(|| hole.and_then(|hole| hole.before.clone()));
    let after = string_field(fields, "after").or_else(|| hole.and_then(|hole| hole.after.clone()));
    let draft_path = string_field(fields, "draftPath").or(snapshot.script_path);
    let reached_at = number_field(fields, "reachedAt")
        .or_else(|| hole.and_then(|hole| hole.since.map(|since| since as f64)));

    let text = format_workflow_hole_notification(&WorkflowHoleNotificationInput {
        run_label: run_label.clone(),
        run_id: payload.run_id.clone(),
        hole_id: site_id.clone(),
        name: name.clone(),
        type_: type_.clone(),
        prompt: prompt.clone(),
        draft_path: draft_path.clone(),
        line: line.map(|line| line as i64),
        before: before.clone(),
        after: after.clone(),
    });
    enqueue_background_task_notification(
        runtime,
        BackgroundTaskNotificationInput {
            origin_meta: Some(BackgroundResultOriginMeta {
                background_source: BackgroundResultSource::Workflow,
                title: run_label,
                // workId is the runId: the same display anchor as the run's other notifications.
                work_id: payload.run_id.clone(),
                // The manifest payload (the hole branch): the GUI's hole row turns through three
                // live states by the run projection's `holes`.
                workflow_notification: Some(WorkflowNotificationMeta::Hole(
                    WorkflowNotificationHoleMeta {
                        kind: WorkflowNotificationHoleKind::Value,
                        site_id,
                        ordinal: ordinal as u64,
                        name,
                        type_,
                        prompt,
                        draft_path,
                        line: line.map(|line| line as u64),
                        before,
                        after,
                        reached_at,
                    },
                )),
                workflow_blocked: None,
            }),
            // The taskId lets the notification inherit the run's branchGeneration (fencing of
            // late notifications); after a drop, the snapshot query is the fallback.
            task_id: Some(payload.run_id.clone()),
            text,
            tool_name: None,
            trace_context: trace_context.clone(),
        },
    );
}

/// What [`read_hole_snapshot`] found.
#[derive(Debug, Default)]
struct HoleSnapshot {
    hole: Option<DynamicWorkflowRunHole>,
    script_path: Option<String>,
}

/// Reads the snapshot once for this hole's entry and the draft path; an absent port, a failed
/// read or no entry are all just "none".
fn read_hole_snapshot(
    runtime: &AgentRuntime,
    run_id: &str,
    site_id: &str,
    ordinal: f64,
) -> HoleSnapshot {
    let (port, logger) = {
        let guard = runtime.lock();
        (
            guard.dynamic_workflow_run_port.clone(),
            guard.logger.clone(),
        )
    };
    let Some(port) = port else {
        return HoleSnapshot::default();
    };
    match port.get_task(run_id) {
        Ok(None) => HoleSnapshot::default(),
        Ok(Some(snapshot)) => {
            let holes = snapshot.holes.unwrap_or_default();
            let hole = holes
                .iter()
                .find(|entry| entry.site_id == site_id && entry.ordinal as f64 == ordinal)
                .or_else(|| holes.iter().find(|entry| entry.site_id == site_id))
                .cloned();
            HoleSnapshot {
                hole,
                script_path: snapshot.script_path,
            }
        }
        Err(error) => {
            if let Some(logger) = logger {
                logger.warn(
                    "Dynamic workflow hole notification: snapshot read failed",
                    Some(
                        &serde_json::from_value(json!({
                            "event": "dynamic_workflow.hole.snapshot_failed",
                            "module": "core.runtime",
                            "runId": run_id,
                            "error": error.to_string(),
                        }))
                        .unwrap_or_default(),
                    ),
                );
            }
            HoleSnapshot::default()
        }
    }
}

/// The prompt bound: beyond it the prompt is cut to the limit and ends with an ellipsis (one
/// more code unit goes when the last one is a high surrogate). Lengths are UTF-16 code units.
fn bound_prompt(prompt: Option<String>) -> Option<String> {
    let prompt = prompt?;
    let units: Vec<u16> = prompt.encode_utf16().collect();
    if units.len() <= WORKFLOW_HOLE_PROMPT_MAX_CHARS {
        return Some(prompt);
    }
    let mut end = WORKFLOW_HOLE_PROMPT_MAX_CHARS - PROMPT_ELLIPSIS.encode_utf16().count();
    if (0xd800..=0xdbff).contains(&units[end - 1]) {
        end -= 1;
    }
    Some(format!(
        "{}{PROMPT_ELLIPSIS}",
        String::from_utf16_lossy(&units[..end])
    ))
}

fn string_field(record: Option<&Map<String, Value>>, key: &str) -> Option<String> {
    match record?.get(key)? {
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        _ => None,
    }
}

fn number_field(record: Option<&Map<String, Value>>, key: &str) -> Option<f64> {
    record?.get(key)?.as_f64().filter(|value| value.is_finite())
}
