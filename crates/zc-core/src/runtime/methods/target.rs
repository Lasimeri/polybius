//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/target.ts` (431 lines): the session
//! goal (target) seen from the runtime: the `target_changed` event, the goal continuation (a
//! queued command that runs one more turn while the goal is active), and the accounting of a
//! goal's runs (start, heartbeat, finish, usage), pausing on cancellation and resume.
//!
//! Compiles (ninth run, written whole): `record_target_changed`,
//! `target_continuation_candidate`, `has_running_background_task_for_goal_continuation`,
//! `account_target_turn_completion`, `start_target_turn_accounting`,
//! `heartbeat_target_turn_accounting`, `finish_target_turn_accounting`,
//! `pause_active_target_for_cancellation`, `activate_paused_target_after_resume` and the private
//! `target_continuation_candidate_for_command`; seventeenth run: `continue_active_target_if_idle`
//! (in `mod waiting`, no gate) and `execute_target_continuation_command` (the command queue's
//! drain, R-T11-2) with no gate.
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this` is `runtime: &AgentRuntime`, one lock per
//! synchronous stretch, released before every port call and every call of another runtime
//! function. `Date.now()` is the runtime's `now`. A session store's optional methods are asked
//! with `implements(..)` (`this.sessionStore.finishTargetRun ? .. : ..`). `error instanceof
//! Error ? error.message : String(error)` is the error's message. A `previousTarget` read as
//! `null` is a JSON `null` in the event (`Maybe::Null`), as the original writes it.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::events::session_events::{
    SessionEventType, TargetChangedAction, TargetChangedPayload, TargetChangedSource,
};
use zc_contracts::interfaces::session_store_port::{
    AccountTargetUsageInput, FinishTargetRunInput, SessionStoreOptionalMethod, TargetRunRef,
};
use zc_contracts::model::index::ModelUsageSummary;
use zc_contracts::tools::target::{GoalStatus, SessionGoal};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::maybe::Maybe;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::methods::config::on_runtime::get_plan_enabled;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::resume::read_session_target_for_context;
use crate::runtime::methods::runtime_command_queue::has_active_or_queued_turn_work;
use crate::runtime::types::RuntimeError;
use crate::runtime_task::registry::has_running_background_runtime_task;

/// `recordTargetChanged`'s input: the payload and its trace.
#[derive(Debug, Clone)]
pub struct RecordTargetChangedInput {
    /// The event payload.
    pub payload: TargetChangedPayload,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `recordTargetChanged(input)`.
pub fn record_target_changed(
    runtime: &AgentRuntime,
    input: RecordTargetChangedInput,
) -> Result<(), RuntimeError> {
    let RecordTargetChangedInput {
        payload,
        trace_context,
    } = input;
    let payload =
        serde_json::to_value(payload).map_err(|error| RuntimeError::new(error.to_string()))?;
    let event = create_event(
        runtime,
        SessionEventType::TargetChanged,
        payload,
        &trace_context,
    );
    append_event(runtime, event, &trace_context)
}

/// `targetContinuationCandidate(traceContext)`.
pub fn target_continuation_candidate(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<Option<SessionGoal>, RuntimeError> {
    if has_active_or_queued_turn_work(runtime) {
        return Ok(None);
    }
    target_continuation_candidate_for_command(runtime, trace_context)
}

/// `targetContinuationCandidateForCommand(traceContext)`.
fn target_continuation_candidate_for_command(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<Option<SessionGoal>, RuntimeError> {
    if runtime.lock().session_store.is_none() {
        return Ok(None);
    }
    if get_plan_enabled(runtime) {
        return Ok(None);
    }
    {
        let internal = runtime.lock();
        if internal.active_turn.is_some() || internal.active_turn_start_reservation.is_some() {
            return Ok(None);
        }
        if !internal.session_persisted {
            return Ok(None);
        }
    }
    let target = read_session_target_for_context(runtime, trace_context)?;
    Ok(target.filter(|target| target.status == GoalStatus::Active))
}

/// `hasRunningBackgroundTaskForGoalContinuation()`.
pub fn has_running_background_task_for_goal_continuation(runtime: &AgentRuntime) -> bool {
    let registry = runtime.lock().runtime_task_registry.clone();
    has_running_background_runtime_task(registry.as_ref())
}

/// `accountTargetTurnCompletion`'s input.
#[derive(Debug, Clone)]
pub struct AccountTargetTurnCompletionInput {
    /// `inputID`.
    pub input_id: String,
    /// `startedAtMs`.
    pub started_at_ms: i64,
    /// `startedTarget`.
    pub started_target: Option<SessionGoal>,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// `usage?`.
    pub usage: Option<ModelUsageSummary>,
}

/// The fields every accounting log line shares.
fn accounting_log(
    runtime: &AgentRuntime,
    level: &str,
    message: &str,
    trace_context: &TraceContext,
    fields: Value,
) {
    let logger = runtime.lock().logger.clone();
    if let Some(logger) = logger {
        let context = trace_log_context(trace_context, fields);
        match level {
            "debug" => logger.debug(message, Some(&context)),
            "info" => logger.info(message, Some(&context)),
            _ => logger.warn(message, Some(&context)),
        }
    }
}

/// `accountTargetTurnCompletion(input)`: a failure is logged and swallowed.
pub fn account_target_turn_completion(
    runtime: &AgentRuntime,
    input: AccountTargetTurnCompletionInput,
) {
    let Some(target) = input.started_target.as_ref() else {
        return;
    };
    let (session_store, session_id, now) = {
        let internal = runtime.lock();
        (
            internal.session_store.clone(),
            internal.session_id.clone(),
            internal.now.clone(),
        )
    };
    let Some(session_store) = session_store else {
        return;
    };
    if target.status != GoalStatus::Active {
        return;
    }

    let tokens_used_delta = input.usage.as_ref().map_or(0, |usage| usage.total_tokens);
    let ended_at_ms = now();

    let accounted = (|| -> Result<(), RuntimeError> {
        let previous_target = read_session_target_for_context(runtime, &input.trace_context)?;
        let finishes = session_store.implements(SessionStoreOptionalMethod::FinishTargetRun);
        let accounted_target = if finishes {
            session_store.finish_target_run(&FinishTargetRunInput {
                run: TargetRunRef {
                    session_id: session_id.clone(),
                    target_id: target.target_id.clone(),
                    input_id: input.input_id.clone(),
                },
                ended_at_ms,
                status: None,
                tokens_used_delta: Some(tokens_used_delta),
            })?
        } else {
            session_store.account_target_usage(&AccountTargetUsageInput {
                session_id: session_id.clone(),
                target_id: target.target_id.clone(),
                tokens_used_delta: Some(tokens_used_delta),
                time_used_seconds_delta: Some(
                    ((ended_at_ms - input.started_at_ms) as f64 / 1000.0)
                        .ceil()
                        .max(0.0) as i64,
                ),
            })?
        };
        if let Some(accounted_target) =
            accounted_target.filter(|accounted| accounted.target_id == target.target_id)
        {
            record_target_changed(
                runtime,
                RecordTargetChangedInput {
                    payload: TargetChangedPayload {
                        action: if finishes {
                            TargetChangedAction::RunFinished
                        } else {
                            TargetChangedAction::UsageAccounted
                        },
                        source: TargetChangedSource::Runtime,
                        target: Some(accounted_target),
                        previous_target: maybe_target(previous_target),
                    },
                    trace_context: input.trace_context.clone(),
                },
            )?;
        }
        Ok(())
    })();
    if let Err(error) = accounted {
        accounting_log(
            runtime,
            "warn",
            "Failed to account goal turn completion",
            &input.trace_context,
            json!({
                "errorMessage": error.message(),
                "event": "target.account.failed",
                "module": "core.runtime",
                "status": "failed",
                "targetId": target.target_id,
            }),
        );
    }
}

/// A read goal as the event's `previousTarget` (`null` when there is none).
pub(crate) fn maybe_target(target: Option<SessionGoal>) -> Maybe<SessionGoal> {
    match target {
        Some(target) => Maybe::Value(target),
        None => Maybe::Null,
    }
}

/// `startTargetTurnAccounting`'s input.
#[derive(Debug, Clone)]
pub struct StartTargetTurnAccountingInput {
    /// `inputID`.
    pub input_id: String,
    /// `startedAtMs`.
    pub started_at_ms: i64,
    /// `startedTarget`.
    pub started_target: Option<SessionGoal>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `startTargetTurnAccounting(input)`: the started goal, or the given one when nothing changed
/// or the store failed (logged).
pub fn start_target_turn_accounting(
    runtime: &AgentRuntime,
    input: StartTargetTurnAccountingInput,
) -> Option<SessionGoal> {
    let target = input.started_target.clone()?;
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let Some(session_store) =
        session_store.filter(|store| store.implements(SessionStoreOptionalMethod::StartTargetRun))
    else {
        return Some(target);
    };
    if target.status != GoalStatus::Active {
        return Some(target);
    }

    let started = (|| -> Result<Option<SessionGoal>, RuntimeError> {
        let started_target = session_store.start_target_run(
            &TargetRunRef {
                session_id: session_id.clone(),
                target_id: target.target_id.clone(),
                input_id: input.input_id.clone(),
            },
            input.started_at_ms,
        )?;
        if let Some(started_target) =
            started_target.filter(|started| started.target_id == target.target_id)
        {
            record_target_changed(
                runtime,
                RecordTargetChangedInput {
                    payload: TargetChangedPayload {
                        action: TargetChangedAction::RunStarted,
                        source: TargetChangedSource::Runtime,
                        target: Some(started_target.clone()),
                        previous_target: Maybe::Value(target.clone()),
                    },
                    trace_context: input.trace_context.clone(),
                },
            )?;
            return Ok(Some(started_target));
        }
        Ok(Some(target.clone()))
    })();
    match started {
        Ok(goal) => goal,
        Err(error) => {
            accounting_log(
                runtime,
                "warn",
                "Failed to start goal active run accounting",
                &input.trace_context,
                json!({
                    "errorMessage": error.message(),
                    "event": "target.run_start.failed",
                    "module": "core.runtime",
                    "status": "failed",
                    "targetId": target.target_id,
                }),
            );
            Some(target)
        }
    }
}

/// `heartbeatTargetTurnAccounting`'s input.
#[derive(Debug, Clone)]
pub struct HeartbeatTargetTurnAccountingInput {
    /// `inputID`.
    pub input_id: String,
    /// `seenAtMs`.
    pub seen_at_ms: i64,
    /// `startedTarget`.
    pub started_target: Option<SessionGoal>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `heartbeatTargetTurnAccounting(input)`: a failure is logged at debug and swallowed.
pub fn heartbeat_target_turn_accounting(
    runtime: &AgentRuntime,
    input: HeartbeatTargetTurnAccountingInput,
) {
    let Some(target) = input.started_target.as_ref() else {
        return;
    };
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let Some(session_store) = session_store
        .filter(|store| store.implements(SessionStoreOptionalMethod::HeartbeatTargetRun))
    else {
        return;
    };
    if target.status != GoalStatus::Active {
        return;
    }
    if let Err(error) = session_store.heartbeat_target_run(
        &TargetRunRef {
            session_id,
            target_id: target.target_id.clone(),
            input_id: input.input_id.clone(),
        },
        input.seen_at_ms,
    ) {
        accounting_log(
            runtime,
            "debug",
            "Failed to heartbeat goal active run accounting",
            &input.trace_context,
            json!({
                "errorMessage": RuntimeError::from(error).message(),
                "event": "target.run_heartbeat.failed",
                "module": "core.runtime",
                "status": "failed",
                "targetId": target.target_id,
            }),
        );
    }
}

/// `finishTargetTurnAccounting`'s input.
#[derive(Debug, Clone)]
pub struct FinishTargetTurnAccountingInput {
    /// `inputID`.
    pub input_id: String,
    /// `endedAtMs`.
    pub ended_at_ms: i64,
    /// `startedTarget`.
    pub started_target: Option<SessionGoal>,
    /// `status?: "paused"`.
    pub status: Option<GoalStatus>,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `finishTargetTurnAccounting(input)`: the finished goal, or the given one when nothing
/// changed or the store failed (logged).
pub fn finish_target_turn_accounting(
    runtime: &AgentRuntime,
    input: FinishTargetTurnAccountingInput,
) -> Option<SessionGoal> {
    let target = input.started_target.clone()?;
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let Some(session_store) =
        session_store.filter(|store| store.implements(SessionStoreOptionalMethod::FinishTargetRun))
    else {
        return Some(target);
    };
    if target.status != GoalStatus::Active {
        return Some(target);
    }

    let finished = (|| -> Result<Option<SessionGoal>, RuntimeError> {
        let previous_target = read_session_target_for_context(runtime, &input.trace_context)?;
        let finished_target = session_store.finish_target_run(&FinishTargetRunInput {
            run: TargetRunRef {
                session_id: session_id.clone(),
                target_id: target.target_id.clone(),
                input_id: input.input_id.clone(),
            },
            ended_at_ms: input.ended_at_ms,
            status: input.status,
            tokens_used_delta: None,
        })?;
        if let Some(finished_target) =
            finished_target.filter(|finished| finished.target_id == target.target_id)
        {
            record_target_changed(
                runtime,
                RecordTargetChangedInput {
                    payload: TargetChangedPayload {
                        action: TargetChangedAction::RunFinished,
                        source: TargetChangedSource::Runtime,
                        target: Some(finished_target.clone()),
                        previous_target: maybe_target(previous_target),
                    },
                    trace_context: input.trace_context.clone(),
                },
            )?;
            return Ok(Some(finished_target));
        }
        Ok(Some(target.clone()))
    })();
    match finished {
        Ok(goal) => goal,
        Err(error) => {
            accounting_log(
                runtime,
                "warn",
                "Failed to finish goal active run accounting",
                &input.trace_context,
                json!({
                    "errorMessage": error.message(),
                    "event": "target.run_finish.failed",
                    "module": "core.runtime",
                    "status": "failed",
                    "targetId": target.target_id,
                }),
            );
            Some(target)
        }
    }
}

/// `pauseActiveTargetForCancellation(traceContext)`: a store failure becomes the core error
/// `invalid_state_transition` (recoverable), its cause the store's error.
pub fn pause_active_target_for_cancellation(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let Some(session_store) = session_store else {
        return Ok(());
    };

    let Some(target) = read_session_target_for_context(runtime, trace_context)?
        .filter(|target| target.status == GoalStatus::Active)
    else {
        return Ok(());
    };

    let paused = (|| -> Result<(), RuntimeError> {
        let paused_target = session_store.update_target_status(&session_id, GoalStatus::Paused)?;
        if let Some(paused_target) = paused_target {
            record_target_changed(
                runtime,
                RecordTargetChangedInput {
                    payload: TargetChangedPayload {
                        action: TargetChangedAction::StatusUpdated,
                        source: TargetChangedSource::Runtime,
                        target: Some(paused_target),
                        previous_target: Maybe::Value(target.clone()),
                    },
                    trace_context: trace_context.clone(),
                },
            )?;
        }
        Ok(())
    })();
    paused.map_err(|error| {
        let mut context = Map::new();
        context.insert("sessionId".to_string(), json!(session_id));
        context.insert("targetId".to_string(), json!(target.target_id));
        RuntimeError::from(create_core_error(
            CoreErrorType::InvalidStateTransition,
            "Failed to pause active goal after turn cancellation",
            Some(CreateCoreErrorOptions {
                cause: Some(Arc::new(error)),
                context: Some(context),
                recoverable: Some(true),
                retryable: None,
            }),
        ))
    })
}

/// `activatePausedTargetAfterResume(traceContext)`. When the user stops a running goal, the
/// cancellation marks the target paused. A cold resume must not turn it back to active by
/// itself, or the verifier / continuation would go on after the user explicitly stopped, and
/// the desktop queue's "send now" would be held by a leftover active goal state; only an
/// explicit `/goal resume` reactivates it.
pub fn activate_paused_target_after_resume(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<Option<SessionGoal>, RuntimeError> {
    if runtime.lock().session_store.is_none() || get_plan_enabled(runtime) {
        return Ok(None);
    }
    read_session_target_for_context(runtime, trace_context)
}

pub use waiting::continue_active_target_if_idle;

mod waiting {
    use super::*;
    use crate::runtime::command_queue::{
        RuntimeCommand, RuntimeCommandBase, RuntimeCommandPriority,
        TargetContinuationRuntimeCommand, TargetContinuationRuntimeCommandOptions,
        create_runtime_command_id,
    };
    use crate::runtime::methods::runtime_command_submit::{
        EnqueueCancellableRuntimeCommandInput, enqueue_cancellable_runtime_command,
    };
    use crate::runtime::types::TurnResult;
    use zc_contracts::interfaces::session_port::TurnInputIntentMetadata;
    use zc_rt::CancelToken;

    /// `continueActiveTargetIfIdle(options?)`'s options.
    #[derive(Clone, Default)]
    pub struct ContinueActiveTargetIfIdleOptions {
        /// `traceContext?`.
        pub trace_context: Option<TraceContext>,
        /// `abortSignal?`.
        pub abort_signal: Option<CancelToken>,
        /// `inputId?`.
        pub input_id: Option<String>,
        /// `intent?`.
        pub intent: Option<TurnInputIntentMetadata>,
        /// `verifyBeforeContinue?`.
        pub verify_before_continue: Option<bool>,
    }

    /// `continueActiveTargetIfIdle(options?)`: queues a `target-continuation` command (priority
    /// `next`) and waits for its turn result.
    pub fn continue_active_target_if_idle(
        runtime: &AgentRuntime,
        options: Option<ContinueActiveTargetIfIdleOptions>,
    ) -> Result<Option<TurnResult>, RuntimeError> {
        let options = options.unwrap_or_default();
        let (trace_context, now) = {
            let internal = runtime.lock();
            (
                options
                    .trace_context
                    .clone()
                    .unwrap_or_else(|| internal.root_trace_context.clone()),
                internal.now.clone(),
            )
        };
        let abort_signal = options.abort_signal.clone();
        let deferred = enqueue_cancellable_runtime_command(
            runtime,
            EnqueueCancellableRuntimeCommandInput {
                abort_signal: abort_signal.clone(),
                create_command: Box::new(move |resolver| {
                    RuntimeCommand::TargetContinuation(Box::new(TargetContinuationRuntimeCommand {
                        base: RuntimeCommandBase {
                            off_peak_execution_id: None,
                            created_at: now(),
                            id: create_runtime_command_id(),
                            priority: RuntimeCommandPriority::Next,
                            trace_context: trace_context.clone(),
                        },
                        options: TargetContinuationRuntimeCommandOptions {
                            abort_signal: options.abort_signal.clone(),
                            input_id: options.input_id.clone(),
                            intent: options.intent.clone(),
                            trace_context: trace_context.clone(),
                            verify_before_continue: options.verify_before_continue,
                        },
                        reject: resolver.clone(),
                        resolve: resolver,
                    }))
                }),
                on_command_cancelled: None,
                on_command_accepted: None,
            },
        );
        deferred.wait(&CancelToken::new())?
    }
}

use crate::runtime::command_queue::TargetContinuationRuntimeCommandOptions;
use crate::runtime::methods::target_completion_verification::{
    VerifyActiveTargetCompletionForContinuationInput,
    verify_active_target_completion_for_continuation,
};
use crate::runtime::types::TurnResult;
use crate::system_reminder::source::{SystemReminderSource, wrap_system_reminder_for_source};
use zc_contracts::tools::target::format_goal_continuation_prompt;
use zc_contracts::tracing::tracer::{CreateChildTraceContextOptions, create_child_trace_context};

/// `executeTargetContinuationCommand(options)` (R-T11-2's signature).
pub fn execute_target_continuation_command(
    runtime: &AgentRuntime,
    options: TargetContinuationRuntimeCommandOptions,
) -> Result<Option<TurnResult>, RuntimeError> {
    let trace_context = options.trace_context.clone();
    let Some(target) = target_continuation_candidate_for_command(runtime, &trace_context)? else {
        return Ok(None);
    };

    if options.verify_before_continue == Some(true)
        && has_running_background_task_for_goal_continuation(runtime)
    {
        accounting_log(
            runtime,
            "info",
            "Goal continuation deferred while background tasks are running",
            &trace_context,
            json!({
                "event": "target.continuation.deferred_background_running",
                "module": "core.runtime",
                "status": "waiting",
                "targetId": target.target_id,
            }),
        );
        return Ok(None);
    }

    let verification_result = if options.verify_before_continue == Some(true) {
        verify_active_target_completion_for_continuation(
            runtime,
            VerifyActiveTargetCompletionForContinuationInput {
                abort_signal: options.abort_signal.clone(),
                target: target.clone(),
                trace_context: trace_context.clone(),
            },
        )?
    } else {
        None
    };
    if let Some(result) = &verification_result
        && result.verification.passed
    {
        accounting_log(
            runtime,
            "info",
            "Goal continuation skipped after completion verifier passed",
            &trace_context,
            json!({
                "event": "target.continuation.skipped_complete",
                "module": "core.runtime",
                "status": "completed",
                "targetId": result.target.target_id,
            }),
        );
        return Ok(None);
    }
    // A failed result without nextAction comes from the verifier's own failure or invalid
    // output, not from next work the model confirmed; continuing automatically would turn
    // an internal error into endless goal iterations.
    if let Some(result) = &verification_result
        && result
            .verification
            .next_action
            .as_deref()
            .is_none_or(|action| {
                action
                    .trim_matches(zc_json::number::is_js_whitespace)
                    .is_empty()
            })
    {
        accounting_log(
            runtime,
            "warn",
            "Goal continuation skipped after verifier failed without next action",
            &trace_context,
            json!({
                "event": "target.continuation.skipped_no_next_action",
                "module": "core.runtime",
                "reason": result.verification.reason,
                "targetId": result.target.target_id,
            }),
        );
        return Ok(None);
    }
    let latest_target = read_session_target_for_context(runtime, &trace_context)?;
    // The verification request may return after the user clicked Stop; the queue keeps
    // stopRequested, but the verifier holds the active target from before the
    // verification. The goal state is read again here so a stale object never continues.
    let Some(continuation_target) = latest_target.clone().filter(|latest| {
        latest.status == GoalStatus::Active && latest.target_id == target.target_id
    }) else {
        accounting_log(
            runtime,
            "info",
            "Goal continuation skipped after target changed during verification",
            &trace_context,
            json!({
                "currentStatus": latest_target
                    .as_ref()
                    .map_or(json!("missing"), |latest| json!(latest.status)),
                "currentTargetId": latest_target.as_ref().map(|latest| latest.target_id.clone()),
                "event": "target.continuation.skipped_inactive_after_verification",
                "module": "core.runtime",
                "targetId": target.target_id,
            }),
        );
        return Ok(None);
    };
    // `formatGoalContinuationPrompt(target, verification?)` reads only `nextAction` and
    // `reason` of the verification (structural typing).
    let verification_hint = verification_result.as_ref().map(|result| {
        zc_contracts::tools::target::GoalVerificationHint {
            next_action: result.verification.next_action.clone(),
            reason: Some(result.verification.reason.clone()),
        }
    });
    let prompt = wrap_system_reminder_for_source(
        SystemReminderSource::TargetContinuation,
        &format_goal_continuation_prompt(&continuation_target, verification_hint.as_ref()),
    )
    .map_err(RuntimeError::new)?;
    let session_id = runtime.lock().session_id.clone();
    let mut attributes = Map::new();
    attributes.insert("targetId".to_string(), json!(continuation_target.target_id));
    attributes.insert("targetContinuation".to_string(), json!(true));
    let continuation_trace = create_child_trace_context(
        &trace_context,
        CreateChildTraceContextOptions {
            session_id: Some(session_id),
            attributes: Some(attributes),
            ..CreateChildTraceContextOptions::default()
        },
    );

    accounting_log(
        runtime,
        "info",
        "Goal continuation started",
        &continuation_trace,
        json!({
            "event": "target.continuation.started",
            "module": "core.runtime",
            "status": "started",
            "targetId": continuation_target.target_id,
        }),
    );

    crate::runtime::methods::turn::execute_turn_command(
        runtime,
        &prompt,
        None,
        Some(crate::runtime::types::ExecuteTurnOptions {
            base: crate::runtime::types::ExecuteTurnOptionsBase {
                abort_signal: options.abort_signal.clone(),
                // A goal continuation started during session/send still belongs to the same
                // user submission. Dropping inputId would make the final turn.completed fall
                // back to the runtime trace, and the desktop's activeInputId would not match
                // and stay in streaming/loading.
                input_id: options.input_id.clone(),
                intent: options.intent.clone(),
                input_source: Some(
                    zc_contracts::interfaces::session_store_port::SyntheticUserMessageSource::GoalContinuation,
                ),
                input_visibility: Some(
                    zc_contracts::interfaces::session_store_port::MessageVisibility::ModelOnly,
                ),
                target_id: Some(continuation_target.target_id.clone()),
                trace_context: Some(continuation_trace),
                ..crate::runtime::types::ExecuteTurnOptionsBase::default()
            },
            ..crate::runtime::types::ExecuteTurnOptions::default()
        }),
        None,
    )
    .map(Some)
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// row `target.has_running_background_task`).
#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn no_background_task_runs_on_a_new_runtime() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        assert!(!has_running_background_task_for_goal_continuation(&runtime));
    }
}
