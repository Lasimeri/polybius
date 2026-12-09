//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-guide-drain.ts` (66 lines):
//! consume at most one guide at a legal model-step boundary and prepare the next provider
//! request. A SendMessage may arrive while the child's model request is in flight; when that
//! step closes text-only, waiting for a future tool batch would leave the coordinator input in a
//! queue nobody wakes.
//!
//! Differences from the TypeScript:
//! - `state.activeTurn` is a snapshot owned by the loop state; `drain_pending_input` checks it
//!   against the runtime's live turn under the lock (steering.rs).
//! - `new Set([...a, ...b])` keeps the first occurrence order: a `Vec` with a seen check.

pub use guide_drain::drain_inline_guide_for_next_request;

mod guide_drain {
    use zc_contracts::model::model::Model;
    use zc_shared::model_selection::{ModelSelection, ModelSelectionOptions};

    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::execution_state::{
        ExecutionStateChangeCause, ExecutionStateChangeInput, ExecutionStateChangeSource,
        apply_runtime_execution_state,
    };
    use crate::runtime::internal_methods::DrainPendingInputOptions;
    use crate::runtime::methods::context_refresh::{
        RebuildContextPrefixOptions, rebuild_context_prefix,
    };
    use crate::runtime::methods::steering::{drain_pending_input, has_inline_guide_pending_input};
    use crate::runtime::methods::turn_loop_state::{RegularTurnLoopState, TurnModelSelectionScope};
    use crate::runtime::methods::turn_model::{
        apply_submission_execution_state, same_model_selection,
    };
    use crate::runtime::methods::turn_output_token_continuation::on_runtime::append_turn_request_entries;
    use crate::runtime::types::RuntimeError;

    /// The structural `ModelSelection` view of a `Model` that `sameModelSelection(state.model,
    /// guideModel)` reads in the original (provider id, model id, options.reasoningLevel).
    fn model_as_selection(model: &dyn Model) -> ModelSelection {
        ModelSelection {
            provider_id: model.provider_id().to_string(),
            model_id: model.model_id().to_string(),
            options: model
                .options()
                .reasoning_level
                .clone()
                .map(|reasoning_level| ModelSelectionOptions {
                    reasoning_level: Some(reasoning_level),
                }),
        }
    }

    /// `drainInlineGuideForNextRequest(runtime, state)`.
    pub fn drain_inline_guide_for_next_request(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
    ) -> Result<bool, RuntimeError> {
        let Some(active_turn) = state.active_turn.clone() else {
            return Ok(false);
        };
        if !has_inline_guide_pending_input(runtime, &active_turn) {
            return Ok(false);
        }

        let drained = drain_pending_input(
            runtime,
            DrainPendingInputOptions {
                active_turn: &active_turn,
                events: &mut state.events,
                trace_context: state.turn_trace_context.clone(),
            },
        )?;
        let Some(drained) = drained else {
            return Ok(false);
        };
        if drained.pending_input_ids.is_empty() {
            return Ok(false);
        }

        append_turn_request_entries(&mut state.turn_request_state, &drained.runtime_entries);
        let execution_scope =
            state.model_selection_scope == Some(TurnModelSelectionScope::Execution);
        // A fixed execution model forbids switching the model only; it must not drop the
        // guide's permission / plan intent.
        if execution_scope && let Some(intent) = drained.intent.as_ref() {
            apply_runtime_execution_state(
                runtime,
                ExecutionStateChangeInput {
                    mode: intent.mode.and_then(|mode| {
                        serde_json::to_value(mode)
                            .ok()
                            .and_then(|value| value.as_str().map(str::to_string))
                    }),
                    plan_enabled: intent.plan_enabled,
                },
                ExecutionStateChangeCause {
                    source: ExecutionStateChangeSource::Command,
                    tool_call_id: None,
                    trace_context: Some(state.turn_trace_context.clone()),
                },
            )?;
        }
        let guide_model = if execution_scope {
            None
        } else {
            apply_submission_execution_state(
                runtime,
                drained.intent.as_ref(),
                &state.turn_trace_context,
                None,
                None,
            )?
        };
        if let Some(guide_model) = guide_model {
            // A configuration re-resolution is not a model switch; compare the loop's execution
            // selection, not the session's, which may have been updated from outside.
            let current = model_as_selection(state.model.as_ref());
            let selection_changed =
                !same_model_selection(Some(&current), &model_as_selection(guide_model.as_ref()));
            state.model = guide_model.clone();
            if selection_changed {
                state.turn_request_state.entries = rebuild_context_prefix(
                    runtime,
                    RebuildContextPrefixOptions {
                        model: Some(guide_model),
                        turn_request_entries: Some(state.turn_request_state.entries.clone()),
                    },
                )?;
            }
        }
        if let Some(latest) = drained.latest_message_id.clone() {
            state.current_user_message_id = latest;
        }
        if let Some(next_query_id) = drained.query_ids.as_ref().and_then(|ids| ids.first()) {
            // The guide continues the active turn in the user role; later requests are
            // attributed to that input's query.
            state.turn_trace_context.query_id = Some(next_query_id.clone());
        }
        if let Some(extra) = drained
            .tool_disallowlist
            .as_ref()
            .filter(|list| !list.is_empty())
        {
            // An automation guide does not restart the turn; its restriction merges into the
            // current loop state.
            let mut merged: Vec<String> = Vec::new();
            for name in state.tool_disallowlist.iter().flatten().chain(extra.iter()) {
                if !merged.contains(name) {
                    merged.push(name.clone());
                }
            }
            state.tool_disallowlist = Some(merged);
        }
        state.drained_steer_for_next_request = Some(drained);
        state.repeated_tool_call_signature = None;
        state.repeated_tool_call_streak_count = 0;
        Ok(true)
    }
}
