//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/target-completion-verification.ts`
//! (405 lines): before a goal continuation, one model request asks whether every requirement of
//! the active goal is met; a pass completes the goal, a failure carries the next action.
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this` is `runtime: &AgentRuntime`, one lock per
//! synchronous stretch, released before every port call and every call of another runtime
//! function. The caller's `events` array is the local `Arc<Mutex<..>>` the status sink shares;
//! `recordModelUsageFact` gets a snapshot. `runWithModelInvocationContext(ctx, () =>
//! model.generateText(..))` is `generate_text(request, ctx)`. `await new Promise(setTimeout)` is
//! a plain sleep (the original's timer is not abortable either). The agent telemetry wrapper
//! (`runTargetCompletionVerificationWithTelemetry`) is not ported (PORTING.md section 7, no
//! telemetry): `execute()` runs directly.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{
    SessionEvent, SessionEventType, TargetChangedAction, TargetChangedPayload, TargetChangedSource,
};
use zc_contracts::model::invocation_context::ModelInvocationContext;
use zc_contracts::model::model::{Model, ModelOptions, ModelRequest, ModelResult};
use zc_contracts::telemetry::index::{ModelApiCallObservation, ModelApiOperation};
use zc_contracts::tools::target::{
    GOAL_COMPLETION_VERIFICATION_QUERY_SOURCE, GoalCompletionVerificationOutput, GoalStatus,
    SessionGoal, fail_open_goal_completion_verification, failed_goal_completion_verification,
    format_goal_completion_verification_prompt, parse_goal_completion_verification_text,
};
use zc_contracts::tracing::tracer::{
    CreateChildTraceContextOptions, TraceContext, create_child_trace_context,
    trace_context_to_log_context,
};
use zc_rt::{CancelToken, Clock, SystemClock};

use crate::agent::message_history::RuntimeMessageEntry;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::helpers::media_budget::project_messages_for_model_media_policy;
use crate::runtime::helpers::runtime_provider_request_messages::{
    PrepareRuntimeProviderRequestInput, PreparedRuntimeProviderRequestBody,
    RuntimeProviderRequestHost, prepare_runtime_provider_request,
};
use crate::runtime::helpers::turn_errors::throw_if_turn_aborted;
use crate::runtime::internal_turn_methods::CreateModelStatusSinkOptions;
use crate::runtime::methods::config::on_runtime::get_session_model_selection;
use crate::runtime::methods::context::extract_tool_calls_from_result;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::message_persistence::rebuild_projection;
use crate::runtime::methods::model_runtime_headers::{
    CreateRefreshRuntimeHeadersInput, create_refresh_runtime_headers_before_model_attempt,
};
use crate::runtime::methods::model_status::create_model_status_sink;
use crate::runtime::methods::resume::read_session_target_for_context;
use crate::runtime::methods::runtime_model::{CreateRuntimeModelInput, create_runtime_model};
use crate::runtime::methods::streaming_recovery::is_start_plan_busy_stream_recovery_failure;
use crate::runtime::methods::target::{
    RecordTargetChangedInput, maybe_target, pause_active_target_for_cancellation,
    record_target_changed,
};
use crate::runtime::methods::usage_observability::{
    ModelUsageFactStatus, RecordModelUsageFactInput, record_model_usage_fact,
};
use crate::runtime::types::{RuntimeError, RuntimeModelTextResult};

/// `TargetCompletionVerificationResult`.
#[derive(Debug, Clone)]
pub struct TargetCompletionVerificationResult {
    /// `target`.
    pub target: SessionGoal,
    /// `verification`.
    pub verification: GoalCompletionVerificationOutput,
}

/// `verifyActiveTargetCompletionForContinuation`'s input.
#[derive(Debug, Clone)]
pub struct VerifyActiveTargetCompletionForContinuationInput {
    /// `abortSignal?`.
    pub abort_signal: Option<CancelToken>,
    /// `target`.
    pub target: SessionGoal,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `TARGET_VERIFIER_START_PLAN_BUSY_RETRY_DELAYS_MS`.
const TARGET_VERIFIER_START_PLAN_BUSY_RETRY_DELAYS_MS: [u64; 2] = [1_000, 2_000];
/// `START_PLAN_TARGET_VERIFIER_RETRY_PROVIDER_IDS`.
const START_PLAN_TARGET_VERIFIER_RETRY_PROVIDER_IDS: [&str; 2] =
    ["account:bigmodel-start-plan", "account:zai-start-plan"];

fn now_ms() -> i64 {
    SystemClock::new().wall_ms()
}

fn is_aborted(signal: Option<&CancelToken>) -> bool {
    signal.is_some_and(CancelToken::is_cancelled)
}

/// `verifyActiveTargetCompletionForContinuation(input)`.
pub fn verify_active_target_completion_for_continuation(
    runtime: &AgentRuntime,
    input: VerifyActiveTargetCompletionForContinuationInput,
) -> Result<Option<TargetCompletionVerificationResult>, RuntimeError> {
    {
        let internal = runtime.lock();
        if internal
            .config
            .target_completion_verification
            .as_ref()
            .and_then(|config| config.enabled)
            == Some(false)
        {
            return Ok(None);
        }
        if internal.session_store.is_none() {
            return Ok(None);
        }
    }
    if input.target.status != GoalStatus::Active {
        return Ok(None);
    }

    let verification = verify_target_completion(runtime, &input)?;
    if !verification.passed {
        return Ok(Some(TargetCompletionVerificationResult {
            target: input.target,
            verification,
        }));
    }

    let previous_target = read_session_target_for_context(runtime, &input.trace_context)?;
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let completed_target = match session_store {
        Some(store) => store.update_target_status(&session_id, GoalStatus::Complete)?,
        None => None,
    }
    .unwrap_or_else(|| input.target.clone());
    record_target_changed(
        runtime,
        RecordTargetChangedInput {
            payload: TargetChangedPayload {
                action: TargetChangedAction::StatusUpdated,
                source: TargetChangedSource::Runtime,
                target: Some(completed_target.clone()),
                previous_target: maybe_target(previous_target),
            },
            trace_context: input.trace_context.clone(),
        },
    )?;
    Ok(Some(TargetCompletionVerificationResult {
        target: completed_target,
        verification,
    }))
}

/// One `target_completion_verification` event payload: the anchor, the foreground execution,
/// the iteration and the fields of this status.
fn verification_payload(
    anchor: &Map<String, Value>,
    foreground_execution_id: Option<&str>,
    goal_iteration: i64,
    fields: Value,
) -> Value {
    let mut payload = anchor.clone();
    if let Some(id) = foreground_execution_id.filter(|id| !id.is_empty()) {
        payload.insert("foregroundExecutionId".into(), json!(id));
    }
    payload.insert("goalIteration".into(), json!(goal_iteration));
    if let Value::Object(fields) = fields {
        payload.extend(fields);
    }
    Value::Object(payload)
}

/// `verifyTargetCompletion(input)`.
fn verify_target_completion(
    runtime: &AgentRuntime,
    input: &VerifyActiveTargetCompletionForContinuationInput,
) -> Result<GoalCompletionVerificationOutput, RuntimeError> {
    // The session default model may change during the verification; the request, the retries
    // and the usage share the snapshot taken when the verification starts, never a Session
    // Selection read again after the provider returns.
    let requested_model_selection = get_session_model_selection(runtime);
    let model = create_runtime_model(
        runtime,
        CreateRuntimeModelInput {
            selection: requested_model_selection,
            request_dependencies: None,
            scope: None,
            retry_budget: None,
        },
    )?;
    let mut attributes = Map::new();
    attributes.insert(
        "model".into(),
        json!(format!("{}/{}", model.provider_id(), model.model_id())),
    );
    attributes.insert(
        "querySource".into(),
        json!(GOAL_COMPLETION_VERIFICATION_QUERY_SOURCE),
    );
    attributes.insert("targetId".into(), json!(input.target.target_id));
    let model_trace_context = create_child_trace_context(
        &input.trace_context,
        CreateChildTraceContextOptions {
            attributes: Some(attributes),
            ..CreateChildTraceContextOptions::default()
        },
    );
    let verification_id = model_trace_context
        .span_id
        .clone()
        .unwrap_or_else(|| model_trace_context.trace_id.clone());
    let foreground_execution_id = runtime
        .lock()
        .active_foreground_execution
        .as_ref()
        .map(|execution| execution.foreground_execution_id.clone());
    let foreground_execution_id = foreground_execution_id.as_deref();
    let goal_iteration =
        get_next_target_completion_verification_iteration(runtime, &input.target.target_id)?;
    let anchor = target_completion_verification_anchor(runtime, &input.trace_context);
    append_event(
        runtime,
        create_event(
            runtime,
            SessionEventType::TargetCompletionVerification,
            verification_payload(
                &anchor,
                foreground_execution_id,
                goal_iteration,
                json!({
                    "status": "started",
                    "targetId": input.target.target_id,
                    "verificationId": verification_id,
                }),
            ),
            &model_trace_context,
        ),
        &model_trace_context,
    )?;
    let host = {
        let internal = runtime.lock();
        RuntimeProviderRequestHost {
            mid_conversation_system: internal.config.mid_conversation_system.clone(),
            tool_search: internal.config.tool_search.clone(),
        }
    };
    let entries = without_trailing_pending_assistant_tool_call_entries(
        runtime
            .lock()
            .message_history
            .borrow_read_only_runtime_entries(),
    )
    .to_vec();
    let prepared = prepare_runtime_provider_request(
        &host,
        PrepareRuntimeProviderRequestInput {
            model: model.as_ref(),
            tools: &[],
            registry: None,
            entries: &entries,
            prompt: Some(format_goal_completion_verification_prompt(&input.target)),
            apply_cache_control: Some(true),
            skip_cache_write: None,
        },
    )?;
    // The verifier consumes the whole history but used to bypass the normal request's media
    // policy; adding only the capability stage still let an aggregate overflow fail open. The
    // capability and budget projections run before the request.
    let messages = project_messages_for_model_media_policy(
        prepared.request.messages.clone(),
        &model.properties().input_format,
        None,
    )
    .map_err(|error| RuntimeError::from(*error))?
    .messages;
    let events: Arc<Mutex<Vec<SessionEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let model_request_event = create_event(
        runtime,
        SessionEventType::ModelRequest,
        json!({
            "messages": messages,
            "providerId": model.provider_id().to_string(),
            "modelId": model.model_id().to_string(),
            "querySource": GOAL_COMPLETION_VERIFICATION_QUERY_SOURCE,
            "toolCount": 0,
        }),
        &model_trace_context,
    );
    append_event(runtime, model_request_event.clone(), &model_trace_context)?;
    let network_event_start_index = {
        let mut events = events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        events.push(model_request_event);
        events.len()
    };
    let model_started_at = now_ms();
    let snapshot = |events: &Arc<Mutex<Vec<SessionEvent>>>| {
        events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    };
    let abort_signal = input.abort_signal.as_ref();

    let attempt = (|| -> Result<GoalCompletionVerificationOutput, RuntimeError> {
        let request = PreparedRuntimeProviderRequestBody {
            messages: messages.clone(),
            ..prepared.request.clone()
        };
        let result = generate_target_completion_verification_text(
            runtime,
            abort_signal,
            &events,
            &request,
            &model,
            &model_trace_context,
        )?;
        throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;
        let tool_calls = extract_tool_calls_from_result(
            runtime,
            &serde_json::to_value(&result).unwrap_or(Value::Null),
        );
        let model_complete_event = create_event(
            runtime,
            SessionEventType::ModelComplete,
            json!({
                "content": result.text,
                "querySource": GOAL_COMPLETION_VERIFICATION_QUERY_SOURCE,
                "stopReason": result.finish_reason,
                "toolCallCount": tool_calls.len(),
                "usage": result.usage,
            }),
            &model_trace_context,
        );
        append_event(runtime, model_complete_event.clone(), &model_trace_context)?;
        events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(model_complete_event);
        let recorded = snapshot(&events);
        record_model_usage_fact(
            runtime,
            RecordModelUsageFactInput {
                assistant_message_id: None,
                attempt_index: None,
                error: None,
                events: &recorded,
                model: Arc::clone(&model),
                network_event_start_index,
                parent_user_message_id: None,
                query_source: GOAL_COMPLETION_VERIFICATION_QUERY_SOURCE.to_string(),
                result: Some(RuntimeModelTextResult {
                    context_usage_breakdown: None,
                    finish_reason: result.finish_reason.clone(),
                    provider_metadata: result.provider_metadata.clone(),
                    reasoning: result.reasoning.clone(),
                    text: result.text.clone(),
                    tool_calls: result.tool_calls.clone(),
                    usage: result.usage,
                }),
                started_at: model_started_at,
                status: ModelUsageFactStatus::Completed,
                tool_call_count: Some(tool_calls.len() as i64),
                trace_context: model_trace_context.clone(),
            },
        )?;
        let verification = if tool_calls.is_empty() {
            parse_goal_completion_verification_text(&result.text)
        } else {
            fail_open_goal_completion_verification(
                "The completion verifier attempted to call tools instead of returning a verification result.",
            )
        };
        append_event(
            runtime,
            create_event(
                runtime,
                SessionEventType::TargetCompletionVerification,
                verification_payload(
                    &anchor,
                    foreground_execution_id,
                    goal_iteration,
                    json!({
                        "status": "completed",
                        "targetId": input.target.target_id,
                        "verification": verification,
                        "verificationId": verification_id,
                    }),
                ),
                &model_trace_context,
            ),
            &model_trace_context,
        )?;
        Ok(verification)
    })();
    let error = match attempt {
        Ok(verification) => return Ok(verification),
        Err(error) => error,
    };

    let recorded = snapshot(&events);
    record_model_usage_fact(
        runtime,
        RecordModelUsageFactInput {
            assistant_message_id: None,
            attempt_index: None,
            error: Some(error.clone()),
            events: &recorded,
            model: Arc::clone(&model),
            network_event_start_index,
            parent_user_message_id: None,
            query_source: GOAL_COMPLETION_VERIFICATION_QUERY_SOURCE.to_string(),
            result: None,
            started_at: model_started_at,
            status: if is_aborted(abort_signal) {
                ModelUsageFactStatus::Cancelled
            } else {
                ModelUsageFactStatus::Error
            },
            tool_call_count: None,
            trace_context: model_trace_context.clone(),
        },
    )?;
    if is_aborted(abort_signal) {
        let preserve_queue_auto_drain_on_cancel = runtime
            .lock()
            .active_foreground_execution
            .as_ref()
            .is_some_and(|execution| execution.preserve_queue_auto_drain_on_cancel);
        let mut fields = json!({
            "status": "cancelled",
            "targetId": input.target.target_id,
            "verification": failed_goal_completion_verification(
                "Completion verifier request was cancelled.",
            ),
            "verificationId": verification_id,
        });
        if preserve_queue_auto_drain_on_cancel && let Value::Object(fields) = &mut fields {
            fields.insert("preserveQueueAutoDrainOnCancel".into(), json!(true));
        }
        append_event(
            runtime,
            create_event(
                runtime,
                SessionEventType::TargetCompletionVerification,
                verification_payload(&anchor, foreground_execution_id, goal_iteration, fields),
                &model_trace_context,
            ),
            &model_trace_context,
        )?;
        // A user Stop or the queue's "send now" interrupting the goal verifier has no ordinary
        // executeTurn cancellation path that pauses the target. Left active, a later
        // resumeSession + sendPrompt would be taken for a goal continuation and an ordinary
        // user message would keep producing checkpoints.
        pause_active_target_for_cancellation(runtime, &model_trace_context)?;
        return Err(error);
    }
    let logger = runtime.lock().logger.clone();
    if let Some(logger) = logger {
        logger.warn(
            "Goal completion verification failed open",
            Some(&trace_log_context(
                &model_trace_context,
                json!({
                    "errorMessage": error.message(),
                    "event": "target.completion_verification.failed_open",
                    "module": "core.runtime",
                    "status": "failed",
                    "targetId": input.target.target_id,
                }),
            )),
        );
    }
    let verification = fail_open_goal_completion_verification(&format!(
        "Completion verifier request failed: {}",
        error.message()
    ));
    append_event(
        runtime,
        create_event(
            runtime,
            SessionEventType::TargetCompletionVerification,
            verification_payload(
                &anchor,
                foreground_execution_id,
                goal_iteration,
                json!({
                    "status": "failed_closed",
                    "targetId": input.target.target_id,
                    "verification": verification,
                    "verificationId": verification_id,
                }),
            ),
            &model_trace_context,
        ),
        &model_trace_context,
    )?;
    Ok(verification)
}

/// `targetCompletionVerificationAnchor(traceContext)`.
fn target_completion_verification_anchor(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Map<String, Value> {
    let (anchor_assistant_message_id, latest_assistant_turn_id) = {
        let internal = runtime.lock();
        (
            internal.latest_assistant_message_id.clone(),
            internal.latest_assistant_turn_id.clone(),
        )
    };
    let anchor_turn_id = latest_assistant_turn_id.or_else(|| trace_context.turn_id.clone());
    let mut anchor = Map::new();
    if let Some(id) = anchor_assistant_message_id.filter(|id| !id.as_str().is_empty()) {
        anchor.insert("anchorAssistantMessageId".into(), json!(id));
    }
    if let Some(id) = anchor_turn_id.filter(|id| !id.as_str().is_empty()) {
        anchor.insert("anchorTurnId".into(), json!(id));
    }
    anchor
}

/// `generateTargetCompletionVerificationText(input)`.
fn generate_target_completion_verification_text(
    runtime: &AgentRuntime,
    abort_signal: Option<&CancelToken>,
    events: &Arc<Mutex<Vec<SessionEvent>>>,
    request: &PreparedRuntimeProviderRequestBody,
    model: &Arc<dyn Model>,
    trace_context: &TraceContext,
) -> Result<ModelResult, RuntimeError> {
    let max_attempts = TARGET_VERIFIER_START_PLAN_BUSY_RETRY_DELAYS_MS.len() + 1;
    for attempt in 1..=max_attempts {
        let invocation_context = ModelInvocationContext {
            metadata: serde_json::to_value(trace_context_to_log_context(trace_context))
                .ok()
                .and_then(|value| match value {
                    Value::Object(map) => Some(map),
                    _ => None,
                }),
            model_call: Some(ModelApiCallObservation {
                operation: Some(ModelApiOperation::GoalVerification),
                ..ModelApiCallObservation::default()
            }),
            status_sink: Some(create_model_status_sink(
                runtime,
                trace_context,
                events,
                None::<CreateModelStatusSinkOptions>,
            )),
            trace_context: Some(trace_context.clone()),
            refresh_runtime_headers_before_attempt:
                create_refresh_runtime_headers_before_model_attempt(
                    runtime,
                    CreateRefreshRuntimeHeadersInput {
                        abort_signal: abort_signal.cloned(),
                        model: model.as_ref(),
                        trace_context: trace_context.clone(),
                    },
                ),
            ..ModelInvocationContext::default()
        };
        let model_request = ModelRequest {
            tool_search_enabled: Some(request.tool_search_enabled),
            messages: request.messages.clone(),
            tools: Some(request.tools.clone()),
            response_json_schema: None,
            // The verifier inherits the bound thinking configuration; the downgrade and cap of
            // the cheap auxiliary calls do not apply.
            options: Some(ModelOptions {
                max_output_tokens: Some(
                    i64::try_from(model.option_specs().max_output_tokens.max).unwrap_or(i64::MAX),
                ),
                ..ModelOptions::default()
            }),
            cancel: abort_signal.cloned(),
        };
        let error = match model
            .generate_text(&model_request, &invocation_context)
            .map_err(RuntimeError::from)
        {
            Ok(result) => return Ok(result),
            Err(error) => error,
        };
        let retry_delay_ms = TARGET_VERIFIER_START_PLAN_BUSY_RETRY_DELAYS_MS
            .get(attempt - 1)
            .copied();
        let Some(retry_delay_ms) = retry_delay_ms.filter(|_| {
            !is_aborted(abort_signal)
                && is_target_verifier_start_plan_busy_failure(&error, model.provider_id())
        }) else {
            return Err(error);
        };

        // The goal verification runs after the user has seen the assistant iteration; Start
        // Plan busy is a momentary admission concurrency. A short retry first, so recoverable
        // concurrency is not taken for completion by failing open.
        let logger = runtime.lock().logger.clone();
        if let Some(logger) = logger {
            logger.warn(
                "Goal completion verification retrying after Start Plan busy",
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "attempt": attempt,
                        "event": "target.completion_verification.retry_start_plan_busy",
                        "maxAttempts": max_attempts,
                        "module": "core.runtime",
                        "retryDelayMs": retry_delay_ms,
                        "status": "waiting",
                    }),
                )),
            );
        }
        std::thread::sleep(Duration::from_millis(retry_delay_ms));
        throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;
    }

    Err(RuntimeError::new(
        "Goal completion verification retry loop exhausted unexpectedly.",
    ))
}

/// `isTargetVerifierStartPlanBusyFailure(error, providerId)`.
fn is_target_verifier_start_plan_busy_failure(error: &RuntimeError, provider_id: &str) -> bool {
    START_PLAN_TARGET_VERIFIER_RETRY_PROVIDER_IDS.contains(&provider_id)
        && is_start_plan_busy_stream_recovery_failure(error)
}

/// `getNextTargetCompletionVerificationIteration(targetId)`.
fn get_next_target_completion_verification_iteration(
    runtime: &AgentRuntime,
    target_id: &str,
) -> Result<i64, RuntimeError> {
    let projection = rebuild_projection(runtime)?;
    let latest_iteration = projection
        .target_completion_verification_timeline
        .iter()
        .filter(|item| item.target_id == target_id)
        .enumerate()
        .fold(0_i64, |max_iteration, (index, item)| {
            max_iteration.max(item.goal_iteration.unwrap_or(index as i64 + 1))
        });
    // The goal iteration advances with the verifier lifecycle, not with ordinary turns or user
    // continuations; the runtime fixes one number across started/completed/failed_closed/
    // cancelled so the UI and the snapshot never guess on their own.
    Ok(latest_iteration + 1)
}

/// `withoutTrailingPendingAssistantToolCallEntries(entries)`.
fn without_trailing_pending_assistant_tool_call_entries(
    entries: &[RuntimeMessageEntry],
) -> &[RuntimeMessageEntry] {
    let Some(RuntimeMessageEntry::Message(last)) = entries.last() else {
        return entries;
    };
    if last.message.role != zc_contracts::model::index::ModelMessageRole::Assistant
        || last.message.tool_calls.as_ref().is_none_or(Vec::is_empty)
    {
        return entries;
    }
    &entries[..entries.len() - 1]
}
