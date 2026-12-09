//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/goal-summary-title.ts` (296
//! lines): the detached generation of a goal's summary title and its fallback.
//!
//! Mapping: `this` is `runtime: &AgentRuntime`; the store is read out of the internal state
//! under one lock and called with the lock released; `this.sessionStore?.x()` with no store is
//! `undefined` (no call). `title.length` counts UTF-16 code units. The detached work (`void
//! this.trackResidencyBlockingWork(..).catch(..)`) runs through
//! `residency::track_residency_blocking_work_detached` with a weak handle of the runtime.
//! Not ported (PORTING.md section 7, telemetry): `this.agentTelemetry.captureCausation()`.

use serde_json::json;
use zc_contracts::events::session_events::{
    TargetChangedAction, TargetChangedPayload, TargetChangedSource,
};
use zc_contracts::interfaces::session_store_port::SessionTaskType;
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::maybe::Maybe;
use zc_json::number::is_js_whitespace;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::methods::target::{RecordTargetChangedInput, record_target_changed};
use crate::runtime::methods::title_generation_sidecar::normalize_title_input;
use crate::runtime::types::RuntimeError;

const FALLBACK_GOAL_SUMMARY_TITLE_MAX_CHARS: usize = 100;

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn log(
    runtime: &AgentRuntime,
    info: bool,
    message: &str,
    trace_context: &TraceContext,
    fields: serde_json::Value,
) {
    let Some(logger) = runtime.lock().logger.clone() else {
        return;
    };
    let context = trace_log_context(trace_context, fields);
    if info {
        logger.info(message, Some(&context));
    } else {
        logger.debug(message, Some(&context));
    }
}

/// `logGoalSummaryFallbackFailure(runtime, error, targetID, traceContext)`.
pub fn log_goal_summary_fallback_failure(
    runtime: &AgentRuntime,
    error: &RuntimeError,
    target_id: &str,
    trace_context: &TraceContext,
) {
    let Some(logger) = runtime.lock().logger.clone() else {
        return;
    };
    logger.warn(
        "Goal summary title fallback persistence failed",
        Some(&trace_log_context(
            trace_context,
            json!({
                "errorMessage": error.message(),
                "event": "goal_summary_title_generation.fallback_failed",
                "module": "core.runtime",
                "status": "failed",
                "targetId": target_id,
            }),
        )),
    );
}

/// The input of `persistGeneratedGoalSummaryTitle`.
#[derive(Debug, Clone)]
pub struct PersistGeneratedGoalSummaryTitleInput {
    /// `targetID`.
    pub target_id: String,
    /// `title`.
    pub title: String,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `persistGeneratedGoalSummaryTitle(input)`.
pub fn persist_generated_goal_summary_title(
    runtime: &AgentRuntime,
    input: PersistGeneratedGoalSummaryTitleInput,
) -> Result<(), RuntimeError> {
    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let previous_target = match &session_store {
        Some(store) => store.read_target(&session_id)?,
        None => None,
    };
    let Some(previous_target) =
        previous_target.filter(|target| target.target_id == input.target_id)
    else {
        log(
            runtime,
            false,
            "Goal summary title generation skipped",
            &input.trace_context,
            json!({
                "event": "goal_summary_title_generation.skipped",
                "module": "core.runtime",
                "reason": "stale_target_before_write",
                "targetId": input.target_id,
            }),
        );
        return Ok(());
    };
    if previous_target.summary_title.as_deref() == Some(input.title.as_str()) {
        log(
            runtime,
            false,
            "Goal summary title generation skipped",
            &input.trace_context,
            json!({
                "event": "goal_summary_title_generation.skipped",
                "module": "core.runtime",
                "reason": "unchanged_title",
                "targetId": input.target_id,
                "titleLength": utf16_len(&input.title),
            }),
        );
        return Ok(());
    }

    let updated_target = match &session_store {
        Some(store) => {
            store.update_target_summary_title(&session_id, &input.target_id, &input.title)?
        }
        None => None,
    };
    let Some(updated_target) = updated_target.filter(|updated| {
        updated.target_id == input.target_id
            && updated.summary_title.as_deref() == Some(input.title.as_str())
    }) else {
        log(
            runtime,
            false,
            "Goal summary title generation skipped",
            &input.trace_context,
            json!({
                "event": "goal_summary_title_generation.skipped",
                "module": "core.runtime",
                "reason": "target_changed_during_write",
                "targetId": input.target_id,
            }),
        );
        return Ok(());
    };

    log(
        runtime,
        true,
        "Goal summary title generation completed",
        &input.trace_context,
        json!({
            "event": "goal_summary_title_generation.completed",
            "module": "core.runtime",
            "status": "completed",
            "targetId": input.target_id,
            "titleLength": utf16_len(&input.title),
        }),
    );

    record_target_changed(
        runtime,
        RecordTargetChangedInput {
            payload: TargetChangedPayload {
                action: TargetChangedAction::SummaryUpdated,
                source: TargetChangedSource::Runtime,
                target: Some(updated_target),
                previous_target: Maybe::Value(previous_target),
            },
            trace_context: input.trace_context,
        },
    )
}

/// The input of `persistFallbackGoalSummaryTitle`.
#[derive(Debug, Clone)]
pub struct PersistFallbackGoalSummaryTitleInput {
    /// `objective`.
    pub objective: String,
    /// `reason`.
    pub reason: String,
    /// `targetID`.
    pub target_id: String,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

fn log_fallback_skipped(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
    reason: &str,
    target_id: &str,
) {
    log(
        runtime,
        false,
        "Goal summary title fallback skipped",
        trace_context,
        json!({
            "event": "goal_summary_title_generation.fallback_skipped",
            "module": "core.runtime",
            "reason": reason,
            "targetId": target_id,
        }),
    );
}

/// `persistFallbackGoalSummaryTitle(input)`.
pub fn persist_fallback_goal_summary_title(
    runtime: &AgentRuntime,
    input: PersistFallbackGoalSummaryTitleInput,
) -> Result<(), RuntimeError> {
    let Some(title) = fallback_goal_summary_title(&input.objective) else {
        return Ok(());
    };

    let (session_store, session_id) = {
        let internal = runtime.lock();
        (internal.session_store.clone(), internal.session_id.clone())
    };
    let previous_target = match &session_store {
        Some(store) => store.read_target(&session_id)?,
        None => None,
    };
    let Some(previous_target) =
        previous_target.filter(|target| target.target_id == input.target_id)
    else {
        log_fallback_skipped(
            runtime,
            &input.trace_context,
            "stale_target_before_write",
            &input.target_id,
        );
        return Ok(());
    };
    if previous_target
        .summary_title
        .as_deref()
        .is_some_and(|summary| !summary.trim_matches(is_js_whitespace).is_empty())
    {
        log_fallback_skipped(
            runtime,
            &input.trace_context,
            "existing_title",
            &input.target_id,
        );
        return Ok(());
    }

    let updated_target = match &session_store {
        Some(store) => store.update_target_summary_title(&session_id, &input.target_id, &title)?,
        None => None,
    };
    let Some(updated_target) = updated_target.filter(|updated| {
        updated.target_id == input.target_id
            && updated.summary_title.as_deref() == Some(title.as_str())
    }) else {
        log_fallback_skipped(
            runtime,
            &input.trace_context,
            "target_changed_during_write",
            &input.target_id,
        );
        return Ok(());
    };

    log(
        runtime,
        true,
        "Goal summary title fallback persisted",
        &input.trace_context,
        json!({
            "event": "goal_summary_title_generation.fallback_persisted",
            "module": "core.runtime",
            "reason": input.reason,
            "status": "completed",
            "targetId": input.target_id,
            "titleLength": utf16_len(&title),
        }),
    );

    record_target_changed(
        runtime,
        RecordTargetChangedInput {
            payload: TargetChangedPayload {
                action: TargetChangedAction::SummaryUpdated,
                source: TargetChangedSource::Runtime,
                target: Some(updated_target),
                previous_target: Maybe::Value(previous_target),
            },
            trace_context: input.trace_context,
        },
    )
}

/// `shouldAttemptGoalSummaryTitleGeneration(runtime, input, targetID)`.
pub fn should_attempt_goal_summary_title_generation(
    runtime: &AgentRuntime,
    input: &str,
    target_id: &str,
) -> bool {
    {
        let internal = runtime.lock();
        let Some(title_generation) = internal.config.title_generation.as_ref() else {
            return false;
        };
        if title_generation.enabled == Some(false) {
            return false;
        }
        if internal.session_store.is_none() {
            return false;
        }
        if internal.config.parent_session_id.is_some() {
            return false;
        }
        if internal
            .config
            .task_type
            .as_ref()
            .is_some_and(|task_type| *task_type != SessionTaskType::Interactive)
        {
            return false;
        }
    }
    if target_id.trim_matches(is_js_whitespace).is_empty() {
        return false;
    }
    !normalize_title_input(input).is_empty()
}

/// `fallbackGoalSummaryTitle(objective)`.
pub fn fallback_goal_summary_title(objective: &str) -> Option<String> {
    let normalized = normalize_title_input(objective);
    if normalized.is_empty() {
        return None;
    }
    if utf16_len(&normalized) <= FALLBACK_GOAL_SUMMARY_TITLE_MAX_CHARS {
        return Some(normalized);
    }
    let mut used = 0;
    let mut end = normalized.len();
    for (index, ch) in normalized.char_indices() {
        if used + ch.len_utf16() > FALLBACK_GOAL_SUMMARY_TITLE_MAX_CHARS - 3 {
            end = index;
            break;
        }
        used += ch.len_utf16();
    }
    Some(format!(
        "{}...",
        normalized[..end].trim_matches(is_js_whitespace)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values from `lanes/t5/title_sidecar_probe.ts` (rows `goalFallback`: the
    // original's `fallbackGoalSummaryTitle` cut out of its source and run, 2026-12-08).
    #[test]
    fn the_fallback_title_is_the_normalized_objective_cut_at_one_hundred() {
        assert_eq!(fallback_goal_summary_title("   "), None);
        assert_eq!(
            fallback_goal_summary_title("  ship   it "),
            Some("ship it".to_string())
        );
        assert_eq!(
            fallback_goal_summary_title(&"y".repeat(150)),
            Some(format!("{}...", "y".repeat(97)))
        );
    }
}

// The starts over the runtime.
pub use on_runtime::*;

mod on_runtime {
    use serde_json::json;
    use zc_contracts::tracing::tracer::TraceContext;

    use super::{
        PersistFallbackGoalSummaryTitleInput, PersistGeneratedGoalSummaryTitleInput, log,
        log_goal_summary_fallback_failure, persist_fallback_goal_summary_title,
        persist_generated_goal_summary_title, should_attempt_goal_summary_title_generation,
    };
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::trace_log_context;
    use crate::runtime::internal_methods::GoalSummaryTitleOptions;
    use crate::runtime::methods::residency::track_residency_blocking_work_detached;
    use crate::runtime::methods::title_generation_sidecar::{
        GOAL_SUMMARY_TITLE_QUERY_SOURCE, GenerateTitleCandidateOptions, generate_title_candidate,
    };
    use crate::runtime::types::RuntimeError;

    /// `maybeStartGoalSummaryTitleGeneration(input, targetID, options?)`.
    pub fn maybe_start_goal_summary_title_generation(
        runtime: &AgentRuntime,
        input: &str,
        target_id: &str,
        options: Option<GoalSummaryTitleOptions>,
    ) -> bool {
        let trace_context = options
            .and_then(|options| options.trace_context)
            .unwrap_or_else(|| runtime.lock().root_trace_context.clone());
        let weak = runtime.weak();
        let input = input.to_string();
        let target_id = target_id.to_string();
        if !should_attempt_goal_summary_title_generation(runtime, &input, &target_id) {
            log(
                runtime,
                false,
                "Goal summary title generation skipped",
                &trace_context,
                json!({
                    "event": "goal_summary_title_generation.skipped",
                    "module": "core.runtime",
                    "reason": "not_eligible",
                    "targetId": target_id,
                }),
            );
            let _settled = track_residency_blocking_work_detached(
                runtime,
                "goal-summary-title-fallback",
                move || {
                    let Some(runtime) = weak.upgrade() else {
                        return;
                    };
                    if let Err(error) = persist_fallback_goal_summary_title(
                        &runtime,
                        PersistFallbackGoalSummaryTitleInput {
                            objective: input,
                            reason: "generation_not_eligible".to_string(),
                            target_id: target_id.clone(),
                            trace_context: trace_context.clone(),
                        },
                    ) {
                        log_goal_summary_fallback_failure(
                            &runtime,
                            &error,
                            &target_id,
                            &trace_context,
                        );
                    }
                },
            );
            return false;
        }

        let _settled = track_residency_blocking_work_detached(
            runtime,
            "goal-summary-title-generation",
            move || {
                let Some(runtime) = weak.upgrade() else {
                    return;
                };
                let outcome = match generate_and_persist_goal_summary_title(
                    &runtime,
                    &input,
                    &target_id,
                    &trace_context,
                ) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        if let Some(logger) = runtime.lock().logger.clone() {
                            logger.warn(
                                "Goal summary title generation failed",
                                Some(&trace_log_context(
                                    &trace_context,
                                    json!({
                                        "errorMessage": error.message(),
                                        "event": "goal_summary_title_generation.failed",
                                        "module": "core.runtime",
                                        "status": "failed",
                                        "targetId": target_id,
                                    }),
                                )),
                            );
                        }
                        persist_fallback_goal_summary_title(
                            &runtime,
                            PersistFallbackGoalSummaryTitleInput {
                                objective: input.clone(),
                                reason: "model_error".to_string(),
                                target_id: target_id.clone(),
                                trace_context: trace_context.clone(),
                            },
                        )
                    }
                };
                if let Err(error) = outcome {
                    log_goal_summary_fallback_failure(&runtime, &error, &target_id, &trace_context);
                }
            },
        );
        true
    }

    /// `generateAndPersistGoalSummaryTitle(input, targetID, traceContext, causation?)`.
    fn generate_and_persist_goal_summary_title(
        runtime: &AgentRuntime,
        input: &str,
        target_id: &str,
        trace_context: &TraceContext,
    ) -> Result<(), RuntimeError> {
        let (session_store, session_id) = {
            let internal = runtime.lock();
            (internal.session_store.clone(), internal.session_id.clone())
        };
        let current_target = match &session_store {
            Some(store) => store.read_target(&session_id)?,
            None => None,
        };
        if current_target
            .as_ref()
            .is_none_or(|target| target.target_id != target_id)
        {
            log(
                runtime,
                false,
                "Goal summary title generation skipped",
                trace_context,
                json!({
                    "event": "goal_summary_title_generation.skipped",
                    "module": "core.runtime",
                    "reason": "stale_target_before_request",
                    "targetId": target_id,
                }),
            );
            return Ok(());
        }

        log(
            runtime,
            true,
            "Goal summary title generation started",
            trace_context,
            json!({
                "event": "goal_summary_title_generation.started",
                "module": "core.runtime",
                "status": "started",
                "targetId": target_id,
            }),
        );

        let generated = generate_title_candidate(
            runtime,
            input,
            GenerateTitleCandidateOptions {
                message_id: None,
                query_source: GOAL_SUMMARY_TITLE_QUERY_SOURCE.to_string(),
                trace_context: trace_context.clone(),
                model_context: None,
            },
        )?;
        let Some(generated) = generated else {
            // The first iteration's title reads only target.summaryTitle; an empty answer of
            // the title model still writes the target's semantic fallback, or the screen falls
            // back to "iteration 1" and the summaryTitle looks lost.
            return persist_fallback_goal_summary_title(
                runtime,
                PersistFallbackGoalSummaryTitleInput {
                    objective: input.to_string(),
                    reason: "empty_model_title".to_string(),
                    target_id: target_id.to_string(),
                    trace_context: trace_context.clone(),
                },
            );
        };

        persist_generated_goal_summary_title(
            runtime,
            PersistGeneratedGoalSummaryTitleInput {
                target_id: target_id.to_string(),
                title: generated.title,
                trace_context: generated.trace_context,
            },
        )
    }
}
