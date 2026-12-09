//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-stop.ts` (237 lines): the end
//! of a model step without tool calls (persist the assistant, drain an inline guide, run the
//! Stop hooks, close the turn), and the separate error carrier of an output token limit.
//!
//! Differences from the TypeScript:
//! - `state.model` is never absent in the Rust loop state (`Arc<dyn Model>`), so the two
//!   "requires the loop Model" throws cannot happen and are not written.
//! - `"continue" | "break"` is [`ModelStepStopOutcome`].
//! - The runtime's anchors are read and restored under one lock per stretch; the session
//!   store's `removeMessage` runs with the lock released.

pub use unverified::*;

mod unverified {
    use std::sync::Arc;

    use zc_contracts::interfaces::session_store_port::{
        MessagePart, StepFinishPart, StepFinishPartType,
    };
    use zc_contracts::interfaces::shared::{MessageId, TurnId, create_message_id, create_part_id};
    use zc_contracts::model::model::Model;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_json::value::{Map, Value};
    use zc_rt::{Clock, SystemClock};

    use crate::agent::message_history::{
        MessageModelIdentity, RuntimeMessageEntry, create_runtime_assistant_entry,
    };
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::helpers::tool_result::{empty_token_usage_info, to_token_usage_info};
    use crate::runtime::internal_turn_methods::{
        AssistantMessageUpdate, AssistantMessageUpdateError,
    };
    use crate::runtime::methods::message_persistence::{persist_assistant_message, persist_part};
    use crate::runtime::methods::turn_loop_state::RegularTurnLoopState;
    use crate::runtime::methods::turn_output_token_continuation::on_runtime::{
        commit_assistant_to_turn_request, commit_turn_request_entries,
    };
    use crate::runtime::types::{RuntimeError, RuntimeModelTextResult};

    use crate::agent::turn_machine::{TurnMachine, TurnMachineImpl};
    use crate::agent::turn_state::TurnResultType;
    use crate::runtime::internal_methods::{
        FallbackPendingGuidesToQueueOptions, GuideFallbackReasonCode,
    };
    use crate::runtime::methods::hooks::{
        inject_hook_additional_context_into_message_history, run_stop_hooks,
        should_continue_after_stop_hooks,
    };
    use crate::runtime::methods::steering::fallback_pending_guides_to_queue;
    use crate::runtime::methods::turn_guide_drain::drain_inline_guide_for_next_request;
    use crate::runtime::methods::turn_loop_state::record_model_history_round;
    use crate::runtime::methods::turn_output_token_continuation::on_runtime::append_turn_request_entries;
    use zc_contracts::hooks::index::HookEventName;

    /// `AssistantPersistenceAnchor`.
    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct AssistantPersistenceAnchor {
        /// `latestAssistantMessageId`.
        pub latest_assistant_message_id: Option<MessageId>,
        /// `latestAssistantTurnId`.
        pub latest_assistant_turn_id: Option<TurnId>,
        /// `latestConversationMessageId`.
        pub latest_conversation_message_id: Option<MessageId>,
    }

    /// `"continue" | "break"`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ModelStepStopOutcome {
        /// `"continue"`.
        Continue,
        /// `"break"`.
        Break,
    }

    /// `captureAssistantPersistenceAnchor(runtime)`.
    pub fn capture_assistant_persistence_anchor(
        runtime: &AgentRuntime,
    ) -> AssistantPersistenceAnchor {
        let internal = runtime.lock();
        AssistantPersistenceAnchor {
            latest_assistant_message_id: internal.latest_assistant_message_id.clone(),
            latest_assistant_turn_id: internal.latest_assistant_turn_id.clone(),
            latest_conversation_message_id: internal.latest_conversation_message_id.clone(),
        }
    }

    /// The options of `persistCompletedAssistantStep`.
    pub struct PersistCompletedAssistantStepOptions<'a> {
        /// `assistantPersistenceAnchor`.
        pub assistant_persistence_anchor: &'a AssistantPersistenceAnchor,
        /// `assistantCreatedAt`.
        pub assistant_created_at: i64,
        /// `assistantMessageId`.
        pub assistant_message_id: &'a MessageId,
        /// `includeEmptyAssistant`.
        pub include_empty_assistant: bool,
        /// `modelTraceContext`.
        pub model_trace_context: &'a TraceContext,
        /// `result`.
        pub result: &'a RuntimeModelTextResult,
    }

    fn model_identity(model: &Arc<dyn Model>) -> MessageModelIdentity {
        MessageModelIdentity {
            provider_id: model.provider_id().clone(),
            model_id: model.model_id().clone(),
        }
    }

    fn step_finish_part(
        runtime: &AgentRuntime,
        message_id: &MessageId,
        reason: String,
        tokens: zc_contracts::interfaces::session_store_port::TokenUsageInfo,
    ) -> MessagePart {
        let session_id = runtime.lock().session_id.clone();
        MessagePart::StepFinish(StepFinishPart {
            id: create_part_id(None),
            session_id,
            message_id: message_id.clone(),
            type_: StepFinishPartType::Value,
            reason,
            snapshot: None,
            cost: 0.0,
            tokens,
            extra: Map::new(),
        })
    }

    /// `persistCompletedAssistantStep(runtime, state, options)`.
    pub fn persist_completed_assistant_step(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        options: PersistCompletedAssistantStepOptions<'_>,
    ) -> Result<bool, RuntimeError> {
        let model = state.model.clone();
        let mut committed = commit_assistant_to_turn_request(runtime, state, options.result, None);
        if !committed && options.include_empty_assistant {
            let identity = model_identity(&model);
            let tokens = to_token_usage_info(Some(&options.result.usage));
            commit_turn_request_entries(
                runtime,
                &mut state.turn_request_state,
                &[RuntimeMessageEntry::Message(
                    create_runtime_assistant_entry("", None, None, Some(&identity), Some(&tokens)),
                )],
            );
            committed = true;
        }
        if !committed {
            let (session_store, session_id) = {
                let internal = runtime.lock();
                (internal.session_store.clone(), internal.session_id.clone())
            };
            if let Some(session_store) = session_store {
                session_store
                    .remove_message(&session_id, options.assistant_message_id)
                    .map_err(RuntimeError::from)?;
            }
            let mut internal = runtime.lock();
            if internal.latest_conversation_message_id.as_ref()
                == Some(options.assistant_message_id)
            {
                internal.latest_conversation_message_id = options
                    .assistant_persistence_anchor
                    .latest_conversation_message_id
                    .clone();
            }
            if internal.latest_assistant_message_id.as_ref() == Some(options.assistant_message_id) {
                internal.latest_assistant_message_id = options
                    .assistant_persistence_anchor
                    .latest_assistant_message_id
                    .clone();
                internal.latest_assistant_turn_id = options
                    .assistant_persistence_anchor
                    .latest_assistant_turn_id
                    .clone();
            }
            return Ok(false);
        }
        let persisted_tokens = to_token_usage_info(Some(&options.result.usage));
        persist_part(
            runtime,
            &step_finish_part(
                runtime,
                options.assistant_message_id,
                options.result.finish_reason.clone(),
                persisted_tokens,
            ),
            options.model_trace_context,
            None,
        )?;
        persist_assistant_message(
            runtime,
            options.assistant_message_id,
            &state.current_user_message_id,
            options.assistant_created_at,
            Some(AssistantMessageUpdate {
                completed: Some(SystemClock::new().wall_ms()),
                error: None,
                finish: Some(options.result.finish_reason.clone()),
                tokens: Some(persisted_tokens),
            }),
            options.model_trace_context,
            Some(&model),
        )?;
        Ok(committed)
    }

    /// The options of `persistOutputTokenLimitErrorCarrier`.
    pub struct PersistOutputTokenLimitErrorCarrierOptions<'a> {
        /// `error.data`.
        pub error_data: Map<String, Value>,
        /// `error.name`.
        pub error_name: String,
        /// `finishReason`.
        pub finish_reason: String,
        /// `model`.
        pub model: &'a Arc<dyn Model>,
        /// `modelTraceContext`.
        pub model_trace_context: &'a TraceContext,
    }

    /// `persistOutputTokenLimitErrorCarrier(runtime, state, options)`.
    pub fn persist_output_token_limit_error_carrier(
        runtime: &AgentRuntime,
        state: &RegularTurnLoopState,
        options: PersistOutputTokenLimitErrorCarrierOptions<'_>,
    ) -> Result<(), RuntimeError> {
        let message_id = create_message_id(None);
        let created_at = SystemClock::new().wall_ms();
        let tokens = empty_token_usage_info();

        // When the partial and the terminal error share one durable assistant, Compact cannot
        // replay the provider partial and exclude the transcript-only error at once; two
        // separate messages keep the existing filter boundary.
        persist_assistant_message(
            runtime,
            &message_id,
            &state.current_user_message_id,
            created_at,
            None,
            options.model_trace_context,
            Some(options.model),
        )?;
        persist_part(
            runtime,
            &step_finish_part(runtime, &message_id, options.finish_reason.clone(), tokens),
            options.model_trace_context,
            None,
        )?;
        persist_assistant_message(
            runtime,
            &message_id,
            &state.current_user_message_id,
            created_at,
            Some(AssistantMessageUpdate {
                completed: Some(SystemClock::new().wall_ms()),
                error: Some(AssistantMessageUpdateError {
                    name: options.error_name,
                    data: Some(options.error_data),
                }),
                finish: Some(options.finish_reason),
                tokens: Some(tokens),
            }),
            options.model_trace_context,
            Some(options.model),
        )
    }

    /// The options of `finishModelStepWithoutToolCalls`.
    pub struct FinishModelStepWithoutToolCallsOptions<'a> {
        /// `assistantPersistenceAnchor`.
        pub assistant_persistence_anchor: &'a AssistantPersistenceAnchor,
        /// `assistantCreatedAt`.
        pub assistant_created_at: i64,
        /// `assistantMessageId`.
        pub assistant_message_id: &'a MessageId,
        /// `modelTraceContext`.
        pub model_trace_context: &'a TraceContext,
        /// `result`.
        pub result: &'a RuntimeModelTextResult,
    }

    fn fallback_guides_and_close(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
    ) -> Result<(), RuntimeError> {
        if let Some(active_turn) = state.active_turn.clone() {
            fallback_pending_guides_to_queue(
                runtime,
                FallbackPendingGuidesToQueueOptions {
                    active_turn: &active_turn,
                    events: Some(&mut state.events),
                    reason_code: GuideFallbackReasonCode::NoToolBoundary,
                    trace_context: state.turn_trace_context.clone(),
                },
            )?;
        }
        Ok(())
    }

    fn complete_turn_machine(state: &mut RegularTurnLoopState) -> Result<(), RuntimeError> {
        let next = state
            .turn_machine
            .complete(&state.model_response, Some(TurnResultType::Success))
            .map_err(|error| RuntimeError::from(*error))?;
        state.turn_machine = TurnMachineImpl::new(next);
        Ok(())
    }

    fn aggregate_turn_machine(state: &mut RegularTurnLoopState) -> Result<(), RuntimeError> {
        let next = state
            .turn_machine
            .aggregate_results()
            .map_err(|error| RuntimeError::from(*error))?;
        state.turn_machine = TurnMachineImpl::new(next);
        Ok(())
    }

    /// `finishModelStepWithoutToolCalls(state, options)`.
    pub fn finish_model_step_without_tool_calls(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        options: FinishModelStepWithoutToolCallsOptions<'_>,
    ) -> Result<ModelStepStopOutcome, RuntimeError> {
        let assistant_committed = persist_completed_assistant_step(
            runtime,
            state,
            PersistCompletedAssistantStepOptions {
                assistant_persistence_anchor: options.assistant_persistence_anchor,
                assistant_created_at: options.assistant_created_at,
                assistant_message_id: options.assistant_message_id,
                include_empty_assistant: true,
                model_trace_context: options.model_trace_context,
                result: options.result,
            },
        )?;
        if assistant_committed {
            record_model_history_round(state);
        }
        if state.automation_create_limit_reached == Some(true) {
            // After the limit only this one plain-text round is allowed. Guides and the Stop
            // hook are skipped so they do not trigger another model request and stretch a turn
            // whose tools are closed into a new recovery loop.
            if state.active_turn.is_some() {
                fallback_guides_and_close(runtime, state)?;
                if let Some(active_turn) = state.active_turn.as_mut() {
                    active_turn.steerable = false;
                }
            }
            state.stable_product_start_message_id = Some(state.current_user_message_id.clone());
            state.stable_boundary_assistant_message_id = Some(options.assistant_message_id.clone());
            complete_turn_machine(state)?;
            return Ok(ModelStepStopOutcome::Break);
        }
        if drain_inline_guide_for_next_request(runtime, state)? {
            // A normal text-only end is a boundary that may continue: the assistant is
            // persisted, the guide enters the history in the user role, the same active turn
            // continues with the next provider request.
            aggregate_turn_machine(state)?;
            return Ok(ModelStepStopOutcome::Continue);
        }
        let stop_hook_result = run_stop_hooks(
            runtime,
            &state.model_response,
            state.tool_call_count,
            &state.turn_trace_context,
            Some(&state.turn_abort_signal),
            Some(state.stop_hook_continuation_count > 0),
        )?;
        if should_continue_after_stop_hooks(&stop_hook_result, state.stop_hook_continuation_count) {
            state.stop_hook_continuation_count += 1;
            let hook_entry = inject_hook_additional_context_into_message_history(
                runtime,
                HookEventName::Stop,
                &stop_hook_result.additional_contexts,
            );
            append_turn_request_entries(&mut state.turn_request_state, hook_entry.as_slice());
            aggregate_turn_machine(state)?;
            return Ok(ModelStepStopOutcome::Continue);
        }
        // When the FIFO barrier / a reservation forbids a safe inline this round, the
        // authoritative queue stays the fallback; a consumable text-only guide was drained above.
        fallback_guides_and_close(runtime, state)?;
        if let Some(active_turn) = state.active_turn.as_mut() {
            active_turn.steerable = false;
        }
        // An assistant completed only closes the model step; the Stop hook may still continue
        // the same product turn. Only the final break hands the boundary to turn.rs.
        state.stable_product_start_message_id = Some(state.current_user_message_id.clone());
        state.stable_boundary_assistant_message_id = Some(options.assistant_message_id.clone());
        complete_turn_machine(state)?;
        Ok(ModelStepStopOutcome::Break)
    }
}
