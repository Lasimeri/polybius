//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/compact-persistence.ts` (381 lines):
//! the compaction timeline row (assistant timeline part plus the `compaction` part), its failure
//! and resume recovery, and the persisted compact summary with its reminders.
//!
//! Mapping: `this` is `runtime: &AgentRuntime` (ruling on R-T5-15); every runtime method is the
//! callee file's free function. The original's object literals for the message, the parts and
//! the timeline draft are built as JSON and read into the contracts' types, so an absent
//! (`undefined`) field stays absent exactly as the original writes it. The original's
//! `Object.assign(part, ..)` in `recoverInterruptedCompactTimelines` mutates the caller's
//! messages: the Rust function takes them `&mut` (trait signature corrected to match).

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use zc_contracts::compact::index::{
    CompactBoundaryPayload, CompactTimelineDisplay, CompactTimelinePayload, CompactTimelineStatus,
    CompactTrigger,
};
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::interfaces::session_store_port::{
    CompactionPart, MessageInfo, MessagePart, MessageWithParts, OptionalStartEndTime,
    TimelinePartDraft,
};
use zc_contracts::interfaces::shared::{MessageId, PartId, create_part_id};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{Clock, SystemClock};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::helpers::compact::{
    CompactFailureError, compact_failure_reason_from_error, default_compact_phase_for_trigger,
    default_compact_reason_for_trigger,
};
use crate::runtime::helpers::turn_errors::is_turn_cancellation_error;
use crate::runtime::internal_turn_methods::{
    CompactTimelineUpdate, FinishCompactTimelineFailureOptions,
    PersistAssistantTimelinePartOptions, PersistCompactSummaryOptions,
};
use crate::runtime::methods::config::on_runtime::get_tools;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::message_persistence::{persist_message, persist_part};
use crate::runtime::methods::runtime_reminder_persistence::{
    PersistRuntimeReminderMessageOptions, persist_runtime_reminder_message,
    remove_runtime_persistence_messages_best_effort, resolve_persisted_reminder_model,
};
use crate::runtime::methods::timeline_persistence::persist_assistant_timeline_part_for_session;
use crate::runtime::types::{CompactTimelineContext, RuntimeError};

fn now_ms() -> i64 {
    SystemClock::new().wall_ms()
}

/// Reads one of the original's object literals into its contracts type.
fn from_literal<T: DeserializeOwned>(value: Value, what: &str) -> Result<T, RuntimeError> {
    serde_json::from_value(value)
        .map_err(|error| RuntimeError::named("TypeError", format!("{what}: {error}")))
}

/// `compactFailureReasonFromError(error)` over a runtime error: a core error is the core arm,
/// any other error its message.
pub fn compact_failure_error(error: &RuntimeError) -> CompactFailureError {
    if let RuntimeError::Thrown(thrown) = error
        && let Some(core) = thrown.core.as_ref()
    {
        return CompactFailureError::Core(core.clone());
    }
    CompactFailureError::Other(error.message())
}

/// `buildCompactTimelinePayload(timeline, update)`.
pub fn build_compact_timeline_payload(
    runtime: &AgentRuntime,
    timeline: &CompactTimelineContext,
    update: CompactTimelineUpdate,
) -> CompactTimelinePayload {
    let _ = runtime;
    CompactTimelinePayload {
        operation_id: timeline.operation_id.clone(),
        message_id: timeline.message_id.clone(),
        part_id: Some(timeline.part_id.clone()),
        status: update.status,
        trigger: timeline.trigger,
        phase: Some(timeline.phase),
        compact_reason: Some(timeline.compact_reason),
        display: CompactTimelineDisplay::Separator,
        replace: update.replace,
        reason: update.reason,
        boundary_id: update.boundary_id,
        summary_message_id: update.summary_message_id,
        tail_start_message_id: update.tail_start_message_id,
        source_command_id: timeline.source_command_id.clone(),
        pre_compact_token_count: timeline.pre_compact_token_count.map(|count| count as i64),
        post_compact_token_count: update.post_compact_token_count,
        true_post_compact_token_count: update.true_post_compact_token_count,
        attempt: update.attempt.map(i64::from),
        max_attempts: update.max_attempts.map(i64::from),
        started_at: Some(timeline.started_at),
        ended_at: update.ended_at,
    }
}

/// `persistCompactTimeline(payload, traceContext)`.
pub fn persist_compact_timeline(
    runtime: &AgentRuntime,
    payload: &CompactTimelinePayload,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let (has_store, session_id) = {
        let internal = runtime.lock();
        (
            internal.session_store.is_some(),
            internal.session_id.clone(),
        )
    };
    if !has_store {
        return Ok(());
    }

    let created = payload.started_at.unwrap_or_else(now_ms);
    let timeline: TimelinePartDraft = from_literal(
        json!({
            "timelineType": "context_compaction",
            "display": payload.display,
            "status": payload.status,
            "operationId": payload.operation_id,
            "sourceCommandId": payload.source_command_id,
            "trigger": payload.trigger,
            "phase": payload.phase,
            "compactReason": payload.compact_reason,
            "boundaryId": payload.boundary_id,
            "summaryMessageId": payload.summary_message_id,
            "preCompactTokenCount": payload.pre_compact_token_count,
            "postCompactTokenCount": payload.post_compact_token_count,
            "truePostCompactTokenCount": payload.true_post_compact_token_count,
            "attempt": payload.attempt,
            "maxAttempts": payload.max_attempts,
            "reason": payload.reason,
            "time": { "start": payload.started_at, "end": payload.ended_at },
        }),
        "compact timeline draft",
    )?;
    persist_assistant_timeline_part_for_session(
        runtime,
        PersistAssistantTimelinePartOptions {
            session_id: session_id.clone(),
            message_id: Some(payload.message_id.clone()),
            part_id: Some(compact_timeline_part_id(payload)),
            parent_id: None,
            created: Some(created),
            completed: payload.ended_at,
            finish: serde_json::to_value(payload.status)
                .ok()
                .and_then(|status| status.as_str().map(str::to_string)),
            timeline,
            trace_context: trace_context.clone(),
        },
    )?;
    let part: MessagePart = from_literal(
        json!({
            "id": payload.part_id.clone().unwrap_or_else(|| create_part_id(None)),
            "sessionID": session_id,
            "messageID": payload.message_id,
            "type": "compaction",
            "auto": payload.trigger == CompactTrigger::Auto,
            "trigger": payload.trigger,
            "phase": payload.phase,
            "compactReason": payload.compact_reason,
            "operationId": payload.operation_id,
            "timelineStatus": payload.status,
            "timelineDisplay": payload.display,
            "replace": payload.replace,
            "reason": payload.reason,
            "attempt": payload.attempt,
            "maxAttempts": payload.max_attempts,
            "boundaryId": payload.boundary_id,
            "summaryMessageId": payload.summary_message_id,
            "tail_start_id": payload.tail_start_message_id,
            "preCompactTokenCount": payload.pre_compact_token_count,
            "postCompactTokenCount": payload.post_compact_token_count,
            "truePostCompactTokenCount": payload.true_post_compact_token_count,
            "time": { "start": payload.started_at, "end": payload.ended_at },
        }),
        "compaction part",
    )?;
    persist_part(runtime, &part, trace_context, None)
}

/// `compactTimelinePartId(payload)`.
fn compact_timeline_part_id(payload: &CompactTimelinePayload) -> PartId {
    let base = payload
        .part_id
        .clone()
        .map(|part_id| part_id.to_string())
        .unwrap_or_else(|| payload.operation_id.clone());
    create_part_id(Some(&format!("{base}_timeline")))
}

/// `finishCompactTimelineFailure(options)`. A failure to persist the failure state is logged,
/// never thrown.
pub fn finish_compact_timeline_failure(
    runtime: &AgentRuntime,
    options: FinishCompactTimelineFailureOptions<'_>,
) -> Result<(), RuntimeError> {
    let status = if is_turn_cancellation_error(options.error, options.abort_signal) {
        CompactTimelineStatus::Interrupted
    } else {
        CompactTimelineStatus::Failed
    };
    let payload = build_compact_timeline_payload(
        runtime,
        options.timeline,
        CompactTimelineUpdate {
            attempt: options.attempt,
            ended_at: Some(now_ms()),
            max_attempts: options.max_attempts,
            reason: Some(compact_failure_reason_from_error(&compact_failure_error(
                options.error,
            ))),
            replace: Some(true),
            status,
            boundary_id: None,
            post_compact_token_count: None,
            summary_message_id: None,
            tail_start_message_id: None,
            true_post_compact_token_count: None,
        },
    );

    let persisted = (|| -> Result<SessionEvent, RuntimeError> {
        persist_compact_timeline(runtime, &payload, &options.trace_context)?;
        let event = create_event(
            runtime,
            SessionEventType::CompactFailed,
            serde_json::to_value(&payload).unwrap_or(Value::Null),
            &options.trace_context,
        );
        append_event(runtime, event.clone(), &options.trace_context)?;
        Ok(event)
    })();
    match persisted {
        Ok(event) => options.events.push(event),
        Err(timeline_error) => {
            let logger = runtime.lock().logger.clone();
            if let Some(logger) = logger {
                logger.warn(
                    "Compact timeline failure state could not be persisted",
                    Some(&trace_log_context(
                        &options.trace_context,
                        json!({
                            "errorMessage": timeline_error.message(),
                            "event": "compact.timeline.persist_failed",
                            "module": "core.runtime",
                            "status": "failed",
                        }),
                    )),
                );
            }
        }
    }
    Ok(())
}

/// `recoverInterruptedCompactTimelines(messages, traceContext)`: the number of timelines moved
/// out of `started` / `retrying`.
pub fn recover_interrupted_compact_timelines(
    runtime: &AgentRuntime,
    messages: &mut [MessageWithParts],
    trace_context: &TraceContext,
) -> Result<usize, RuntimeError> {
    if runtime.lock().session_store.is_none() {
        return Ok(0);
    }

    let mut boundary_by_operation_id: std::collections::HashMap<String, CompactBoundaryPayload> =
        std::collections::HashMap::new();
    for message in messages.iter() {
        for part in &message.parts {
            if let MessagePart::Compaction(part) = part
                && let (Some(operation_id), Some(boundary)) =
                    (part.operation_id.as_ref(), part.compact_boundary.as_ref())
                && !operation_id.is_empty()
            {
                boundary_by_operation_id.insert(operation_id.clone(), boundary.clone());
            }
        }
    }

    let mut recovered = 0;
    for message in messages.iter_mut() {
        let message_created = message.info.created();
        for part in message.parts.iter_mut() {
            let MessagePart::Compaction(part) = part else {
                continue;
            };
            if !is_recoverable_running_compact_timeline_status(part.timeline_status) {
                continue;
            }
            let Some(operation_id) = part.operation_id.clone().filter(|id| !id.is_empty()) else {
                continue;
            };

            let boundary = boundary_by_operation_id.get(&operation_id);
            let status = if boundary.is_some() {
                CompactTimelineStatus::Completed
            } else {
                CompactTimelineStatus::Interrupted
            };
            let trigger = part.trigger.unwrap_or(CompactTrigger::Manual);
            let timeline = CompactTimelineContext {
                operation_id,
                message_id: part.message_id.clone(),
                part_id: part.id.clone(),
                trigger,
                phase: part
                    .phase
                    .or_else(|| boundary.and_then(|boundary| boundary.phase))
                    .unwrap_or_else(|| default_compact_phase_for_trigger(trigger)),
                compact_reason: part
                    .compact_reason
                    .or_else(|| boundary.and_then(|boundary| boundary.compact_reason))
                    .unwrap_or_else(|| default_compact_reason_for_trigger(trigger)),
                source_command_id: None,
                started_at: part
                    .time
                    .as_ref()
                    .and_then(|time| time.start)
                    .unwrap_or(message_created),
                pre_compact_token_count: part.pre_compact_token_count.map(|count| count as u64),
            };
            let payload = build_compact_timeline_payload(
                runtime,
                &timeline,
                CompactTimelineUpdate {
                    attempt: part.attempt.map(|attempt| attempt as u32),
                    boundary_id: boundary.map(|boundary| boundary.boundary_id.clone()),
                    ended_at: Some(now_ms()),
                    max_attempts: part.max_attempts.map(|attempts| attempts as u32),
                    post_compact_token_count: boundary
                        .and_then(|boundary| boundary.post_compact_token_count),
                    reason: None,
                    replace: Some(true),
                    status,
                    summary_message_id: boundary
                        .and_then(|boundary| boundary.summary_message_ids.first().cloned()),
                    tail_start_message_id: boundary
                        .and_then(|boundary| boundary.last_summarized_message_id.clone()),
                    true_post_compact_token_count: boundary
                        .and_then(|boundary| boundary.true_post_compact_token_count),
                },
            );
            persist_compact_timeline(runtime, &payload, trace_context)?;
            assign_recovered_timeline(part, &payload);
            recovered += 1;
        }
    }

    Ok(recovered)
}

/// The original's `Object.assign(part, {...})` after a recovered timeline.
fn assign_recovered_timeline(part: &mut CompactionPart, payload: &CompactTimelinePayload) {
    part.timeline_status = Some(payload.status);
    part.phase = payload.phase;
    part.compact_reason = payload.compact_reason;
    part.replace = payload.replace;
    part.attempt = payload.attempt;
    part.max_attempts = payload.max_attempts;
    part.boundary_id = payload.boundary_id.clone();
    part.summary_message_id = payload.summary_message_id.clone();
    part.tail_start_id = payload.tail_start_message_id.clone();
    part.post_compact_token_count = payload.post_compact_token_count;
    part.true_post_compact_token_count = payload.true_post_compact_token_count;
    part.time = Some(OptionalStartEndTime {
        start: payload.started_at,
        end: payload.ended_at,
    });
}

/// `isRecoverableRunningCompactTimelineStatus(status)`: an automatic retry persists the same
/// timeline as `retrying`; a process that exits between retries must converge it on resume
/// exactly as a `started` one.
fn is_recoverable_running_compact_timeline_status(status: Option<CompactTimelineStatus>) -> bool {
    matches!(
        status,
        Some(CompactTimelineStatus::Started) | Some(CompactTimelineStatus::Retrying)
    )
}

/// `persistCompactSummary(messageID, content, summary, compactBoundary, traceContext, options?)`.
/// The summary and the reminders after it are one history replacement: when any step fails, the
/// messages written so far are removed and the error is thrown.
pub fn persist_compact_summary(
    runtime: &AgentRuntime,
    message_id: &MessageId,
    content: &str,
    summary: &str,
    compact_boundary: &CompactBoundaryPayload,
    trace_context: &TraceContext,
    options: Option<PersistCompactSummaryOptions>,
) -> Result<(), RuntimeError> {
    let (has_store, session_id, agent_name, system_prompt) = {
        let internal = runtime.lock();
        (
            internal.session_store.is_some(),
            internal.session_id.clone(),
            internal.config.agent_name.clone(),
            internal.config.system_prompt.clone(),
        )
    };
    if !has_store {
        return Ok(());
    }
    let options = options.unwrap_or_default();

    let created = now_ms();
    let persisted_model = resolve_persisted_reminder_model(runtime, options.model.as_deref());
    let mut persisted_message_ids: Vec<MessageId> = vec![message_id.clone()];
    let written = (|| -> Result<(), RuntimeError> {
        let mut tools = Map::new();
        for tool in get_tools(runtime, None)? {
            tools.insert(tool.name.clone(), Value::Bool(true));
        }
        let info: MessageInfo = from_literal(
            json!({
                "id": message_id,
                "sessionID": session_id,
                "role": "user",
                "time": { "created": created },
                "summary": { "title": "Compact summary", "body": summary, "diffs": [] },
                "agent": agent_name.clone().unwrap_or_else(|| "zcode-agent".to_string()),
                "modelSelection": persisted_model,
                "semantics": {
                    "origin": "agent_runtime",
                    "kind": "compact_summary",
                    "uiVisibility": "hidden",
                    "providerVisibility": "visible",
                    "transcriptVisibility": "hidden",
                },
                "system": system_prompt,
                "tools": tools,
            }),
            "compact summary message",
        )?;
        persist_message(runtime, &info, trace_context, None)?;
        let text_part: MessagePart = from_literal(
            json!({
                "id": create_part_id(None),
                "sessionID": session_id,
                "messageID": message_id,
                "type": "text",
                "text": content,
                "synthetic": true,
                "time": { "start": created, "end": created },
            }),
            "compact summary text part",
        )?;
        persist_part(runtime, &text_part, trace_context, None)?;
        let compaction_part: MessagePart = from_literal(
            json!({
                "id": create_part_id(None),
                "sessionID": session_id,
                "messageID": message_id,
                "type": "compaction",
                "auto": compact_boundary.trigger == CompactTrigger::Auto,
                "trigger": compact_boundary.trigger,
                "phase": compact_boundary.phase,
                "compactReason": compact_boundary.compact_reason,
                "tail_start_id": compact_boundary.last_summarized_message_id,
                "compactBoundary": compact_boundary,
                "operationId": options.operation_id,
            }),
            "compact summary compaction part",
        )?;
        persist_part(runtime, &compaction_part, trace_context, None)?;
        for entry in options
            .post_compact_reminder_entries
            .as_deref()
            .unwrap_or(&[])
        {
            let reminder_message_id = persist_runtime_reminder_message(
                runtime,
                entry,
                trace_context,
                PersistRuntimeReminderMessageOptions {
                    created: Some(created),
                    model: options.model.clone(),
                    anchor: None,
                },
            )?;
            if let Some(reminder_message_id) = reminder_message_id {
                persisted_message_ids.push(reminder_message_id);
            }
        }
        Ok(())
    })();
    if let Err(error) = written {
        remove_runtime_persistence_messages_best_effort(
            runtime,
            &persisted_message_ids,
            trace_context,
        );
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_timelines_are_recoverable() {
        assert!(is_recoverable_running_compact_timeline_status(Some(
            CompactTimelineStatus::Started
        )));
        assert!(is_recoverable_running_compact_timeline_status(Some(
            CompactTimelineStatus::Retrying
        )));
        assert!(!is_recoverable_running_compact_timeline_status(Some(
            CompactTimelineStatus::Completed
        )));
        assert!(!is_recoverable_running_compact_timeline_status(None));
    }
}
