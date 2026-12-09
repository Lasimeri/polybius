//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/microcompact.ts` (116 lines): the
//! local microcompaction of the turn's request entries between model steps.
//!
//! Differences from the TypeScript: the `context` object is the trait's
//! [`MicrocompactContext`] with a mutable borrow of the turn's request state; `events.push` is a
//! push into the caller's `Vec`; the message history is replaced inside one critical section
//! (no await between the read and the write, as in the original).
//!
//! Tests: `resolveLocalMicrocompactConfig` is module-private in the original (no probe can call
//! it); `microcompact_if_needed` runs over the runtime, so its test waits on
//! `AgentRuntime::new`.

use serde_json::json;
use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

use crate::agent::message_history::MessageHistoryInput;
use crate::compact::microcompact::{
    LocalMicrocompactPolicyConfig, build_default_microcompact_threshold,
};
use crate::compact::policy::{AutoCompactPolicyConfig, get_auto_compact_threshold};
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::helpers::compact::on_runtime::{
    MaybeLocalMicrocompactRuntimeEntriesInput, maybe_local_microcompact_runtime_entries,
};
use crate::runtime::helpers::turn_errors::throw_if_turn_aborted;
use crate::runtime::internal_turn_methods::MicrocompactContext;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::methods::model_token_limits::{
    ResolveNormalRequestMaxOutputTokensInput, resolve_normal_request_max_output_tokens,
};
use crate::runtime::methods::turn_output_token_continuation::on_runtime::{
    filter_output_token_continuation_entries, preserve_canonical_context_prefix,
};
use crate::runtime::types::{MidConversationSystemMode, RuntimeError};

/// `microcompactIfNeeded(turnTraceContext, events, abortSignal, context)`.
pub fn microcompact_if_needed(
    runtime: &AgentRuntime,
    turn_trace_context: &TraceContext,
    events: &mut Vec<SessionEvent>,
    abort_signal: Option<&CancelToken>,
    context: MicrocompactContext<'_>,
) -> Result<(), RuntimeError> {
    let (compact, budget_strategy, mid_conversation_force, last_completed, logger) = {
        let internal = runtime.lock();
        (
            internal.config.compact.clone(),
            internal.config.model_context_budget_strategy,
            internal
                .config
                .mid_conversation_system
                .as_ref()
                .and_then(|system| system.mode)
                == Some(MidConversationSystemMode::Force),
            internal.last_assistant_completed_at_ms,
            internal.logger.clone(),
        )
    };
    if compact.as_ref().and_then(|compact| compact.enabled) == Some(false) {
        return Ok(());
    }
    throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;

    // `{ contextWindow: model.contextWindow, ...this.config.compact, maxOutputTokens,
    // modelContextBudgetStrategy }`: the spread overrides the context window only when the
    // configuration names one.
    let compact = compact.unwrap_or_default();
    let auto_config = AutoCompactPolicyConfig {
        context_window: compact
            .context_window
            .or(Some(context.model.properties().context_window as i64)),
        max_output_tokens: Some(resolve_normal_request_max_output_tokens(
            ResolveNormalRequestMaxOutputTokensInput {
                model_max_output_tokens: Some(
                    context.model.option_specs().max_output_tokens.max as f64,
                ),
            },
        )),
        model_context_budget_strategy: budget_strategy,
        ..compact
    };
    let microcompact_config = resolve_local_microcompact_config(&auto_config);
    let use_mid_conversation_system =
        mid_conversation_force || context.model.properties().supports_mid_conversation_system;
    let result =
        maybe_local_microcompact_runtime_entries(MaybeLocalMicrocompactRuntimeEntriesInput {
            config: Some(&microcompact_config),
            entries: &context.turn_request_state.entries,
            last_assistant_completed_at_ms: last_completed,
            now_ms: None,
            use_mid_conversation_system: Some(use_mid_conversation_system),
        })?;

    let Some(result_payload) = result.payload else {
        if let Some(logger) = &logger {
            logger.debug(
                "Microcompact skipped",
                Some(&trace_log_context(
                    turn_trace_context,
                    json!({
                        "event": "compact.micro.skipped",
                        "estimatedTokenCount": result.decision.estimated_token_count,
                        "modelStepIndex": context.model_step_index,
                        "module": "core.runtime",
                        "phase": context.phase,
                        "reason": result.decision.reason,
                        "thresholdTokens": result.decision.threshold_tokens,
                        "trigger": result.decision.trigger,
                    }),
                )),
            );
        }
        return Ok(());
    };

    let recordable_entries = filter_output_token_continuation_entries(&result.entries);
    {
        let mut internal = runtime.lock();
        let replaced: Vec<MessageHistoryInput> = preserve_canonical_context_prefix(
            internal.message_history.borrow_read_only_runtime_entries(),
            &recordable_entries,
        )
        .into_iter()
        .map(|entry| MessageHistoryInput::Entry(Box::new(entry)))
        .collect();
        internal.message_history.replace_messages(&replaced);
    }
    context.turn_request_state.entries = result.entries;

    let mut payload = serde_json::to_value(&result_payload)
        .map_err(|error| RuntimeError::new(error.to_string()))?;
    if let Some(object) = payload.as_object_mut() {
        object.insert("traceId".into(), json!(turn_trace_context.trace_id));
        object.insert("turnId".into(), json!(turn_trace_context.turn_id));
    }
    let event = create_event(
        runtime,
        SessionEventType::MicrocompactBoundary,
        payload,
        turn_trace_context,
    );
    append_event(runtime, event.clone(), turn_trace_context)?;
    events.push(event);

    if let Some(logger) = &logger {
        logger.info(
            "Microcompact applied",
            Some(&trace_log_context(
                turn_trace_context,
                json!({
                    "clearedMessageCount": result_payload.cleared_message_count,
                    "event": "compact.micro.applied",
                    "modelStepIndex": context.model_step_index,
                    "module": "core.runtime",
                    "phase": context.phase,
                    "postMicrocompactTokenCount": result_payload.post_microcompact_token_count,
                    "preMicrocompactTokenCount": result_payload.pre_microcompact_token_count,
                    "tokensSaved": result_payload.tokens_saved,
                    "trigger": result_payload.trigger,
                }),
            )),
        );
    }
    Ok(())
}

/// `resolveLocalMicrocompactConfig(config)`.
fn resolve_local_microcompact_config(
    config: &AutoCompactPolicyConfig,
) -> LocalMicrocompactPolicyConfig {
    let full_compact_threshold = get_auto_compact_threshold(config);
    let microcompact = config.microcompact.clone().unwrap_or_default();
    LocalMicrocompactPolicyConfig {
        enabled: Some(microcompact.enabled == Some(true)),
        threshold_tokens: Some(
            microcompact
                .threshold_tokens
                .unwrap_or_else(|| build_default_microcompact_threshold(full_compact_threshold)),
        ),
        ..microcompact
    }
}
