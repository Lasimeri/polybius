//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-loop.ts` (277 lines): the
//! regular turn loop. Each round drains the active-loop runtime commands, the settled memory
//! recall, runs micro and auto compaction, refreshes MCP, assembles the provider request
//! (agent listing, plan exit, runtime mode, todo, output style, tool search announcement,
//! memory update) and runs one model-backed step until the step says `break`.
//!
//! Differences from the TypeScript:
//! - `getAgentListingTools: () => getTurnTools(this, state)` / `getContinuationTools`: the
//!   context's closures are `Arc<dyn Fn() + Send + Sync>` and cannot borrow the loop state the
//!   call borrows mutably; they return the tool list computed at the same point of the round
//!   (nothing between that point and the call changes what `getTurnTools` reads).
//! - `recordableEntries === prepared.entries` (object identity after a filter that returns its
//!   input when nothing matched) is "no output token continuation entry was removed": equal
//!   lengths.
//! - Log calls go through the runtime's logger with the lock released.
//! - `refreshOffPeakTurnAfterTakeover` is not ported (ruling R-T5-21).
//!
//! Every call of the original's round is live (the gates of ruling R-T10-12 are all open):
//! - `compact::auto_compact_if_needed` runs every round after micro compaction;
//!   `RapidRefillBlocked` ends the turn with the rapid-refill error, `Compacted`
//!   records the compaction.
//! - `mcp::initialize_mcp` then `mcp::refresh_mcp_tools_if_changed` run in the MCP preparation
//!   stage, before the turn's tools are read.
//! - `project_memory_dream::consume_pending_project_memory_update` adds its one-shot attachment
//!   to the request entries (unless the output token recovery is active).

use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::compact::index::CompactPhase;
use zc_contracts::interfaces::session_store_port::{
    MessageAnchorOrigin, SyntheticUserMessageSource,
};
use zc_contracts::interfaces::shared::create_message_id;
use zc_contracts::logging::logger::LogContext;
use zc_contracts::model::index::ModelMessageRole;
use zc_contracts::tracing::local_turn_preparation::{
    LocalTurnPreparationEnd, LocalTurnPreparationTrace, PreparationStage,
    begin_local_turn_preparation,
};
use zc_contracts::tracing::tracer::TraceContext;

use crate::agent::message_history::{
    ModelInputMessage as HistoryModelInputMessage, RuntimeMessageEntry,
    system_reminder_attachment_entry, todo_reminder_runtime_metadata,
};
use crate::agent::turn_machine::{TurnMachine, TurnMachineImpl};
use crate::agent::turn_state::ModelMessage as TurnStateModelMessage;
use crate::memory::project_memory_retrieval_branch::ACTIVE_PROJECT_MEMORY_RETRIEVAL_BRANCH;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::helpers::agent_listing::append_runtime_agent_listing;
use crate::runtime::helpers::model_errors::{
    CompactRapidRefillErrorInput, create_compact_rapid_refill_error,
};
use crate::runtime::helpers::project_memory_recall::consume_settled_project_memory_recall;
use crate::runtime::helpers::runtime_provider_request_messages::{
    MessageProjectionInput, PrepareRuntimeProviderRequestInput, RuntimeProviderRequestHost,
    build_runtime_provider_request_messages, prepare_runtime_provider_request,
};
use crate::runtime::helpers::runtime_reminders::{ReminderHistoryEntry, ReminderHistoryRole};
use crate::runtime::helpers::runtime_reminders::{
    build_plan_mode_exit_reminder_body, build_runtime_mode_reminder_body,
    build_runtime_output_style_reminder_body, build_todo_reminder_body, should_build_todo_reminder,
};
use crate::runtime::helpers::turn_errors::throw_if_turn_aborted;
use crate::runtime::internal_turn_methods::{
    MicrocompactContext, PersistSyntheticUserNoticeForSessionOptions,
};
use crate::runtime::methods::config::on_runtime::{get_mode, get_plan_enabled, get_tool_registry};
use crate::runtime::methods::message_persistence::persist_synthetic_user_notice_for_session;
use crate::runtime::methods::microcompact::microcompact_if_needed;
use crate::runtime::methods::projection_anchor::build_projection_anchor;
use crate::runtime::methods::resume::read_session_todos_for_context;
use crate::runtime::methods::runtime_command_active_loop::drain_pending_runtime_commands_for_active_loop;
use crate::runtime::methods::runtime_reminder_persistence::{
    PersistRuntimeReminderMessageOptions, persist_runtime_reminder_message,
};
use crate::runtime::methods::turn_loop_state::{
    AutoCompactOutcome, MAX_CONSECUTIVE_RAPID_REFILLS, RAPID_REFILL_TOOL_TURN_THRESHOLD,
    RegularTurnLoopState, evaluate_rapid_refill, record_compact_history_round,
    record_compact_success,
};
use crate::runtime::methods::turn_model_step::{
    ModelStepResult, RunModelBackedTurnStepOptions, run_model_backed_turn_step,
};
use crate::runtime::methods::turn_output_token_continuation::on_runtime::{
    append_turn_request_entries, commit_turn_request_entries,
    filter_output_token_continuation_entries,
};
use crate::runtime::methods::turn_tool_visibility::get_turn_tools;
use crate::runtime::types::RuntimeError;
use crate::system_reminder::source::SystemReminderSource;
use crate::tool::search::exposure::{BuildToolExposureInput, build_tool_search_announcement};

fn aborted(state: &RegularTurnLoopState) -> Result<(), RuntimeError> {
    throw_if_turn_aborted(Some(&state.turn_abort_signal))
        .map_err(|error| RuntimeError::from(*error))
}

/// `beginLocalTurnPreparation(traceContext, stage)` over the turn's trace ids.
fn begin_preparation(trace: &TraceContext, stage: PreparationStage) -> LocalTurnPreparationEnd {
    begin_local_turn_preparation(
        &LocalTurnPreparationTrace {
            query_id: trace.query_id.clone(),
            session_id: trace.session_id.clone(),
            turn_id: trace.turn_id.clone(),
        },
        stage,
        Arc::new(zc_rt::SystemClock::new()),
    )
}

/// What the reminder rules read of a request entry (`runtime_reminders` takes the
/// [`ReminderHistoryEntry`] view: kind, role, metadata source, tool call names).
fn reminder_history(entries: &[RuntimeMessageEntry]) -> Vec<ReminderHistoryEntry> {
    fn source_name<T: serde::Serialize>(source: &T) -> Option<String> {
        serde_json::to_value(source)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
    }
    entries
        .iter()
        .map(|entry| match entry {
            RuntimeMessageEntry::Attachment(attachment) => ReminderHistoryEntry::Attachment {
                source: source_name(&attachment.metadata.source).unwrap_or_default(),
            },
            RuntimeMessageEntry::Message(message) => ReminderHistoryEntry::Message {
                role: match message.message.role {
                    ModelMessageRole::System => ReminderHistoryRole::System,
                    ModelMessageRole::User => ReminderHistoryRole::User,
                    ModelMessageRole::Assistant => ReminderHistoryRole::Assistant,
                    ModelMessageRole::Tool => ReminderHistoryRole::Tool,
                },
                source: message
                    .metadata
                    .as_ref()
                    .and_then(|metadata| source_name(&metadata.source)),
                tool_call_names: message
                    .message
                    .tool_calls
                    .iter()
                    .flatten()
                    .map(|call| call.name.clone())
                    .collect(),
            },
        })
        .collect()
}

/// The turn machine's `ModelMessage` of a provider message: the original passes the same
/// array; the two Rust types share the serde shape.
fn turn_state_messages(
    messages: &[zc_contracts::model::index::ModelInputMessage],
) -> Result<Vec<TurnStateModelMessage>, RuntimeError> {
    serde_json::to_value(messages)
        .and_then(serde_json::from_value)
        .map_err(|error| RuntimeError::new(error.to_string()))
}

fn provider_request_host(runtime: &AgentRuntime) -> RuntimeProviderRequestHost {
    let internal = runtime.lock();
    RuntimeProviderRequestHost {
        mid_conversation_system: internal.config.mid_conversation_system.clone(),
        tool_search: internal.config.tool_search.clone(),
    }
}

/// `runRegularTurnLoop(state)`.
pub fn run_regular_turn_loop(
    runtime: &AgentRuntime,
    state: &mut RegularTurnLoopState,
) -> Result<(), RuntimeError> {
    loop {
        aborted(state)?;
        // `refreshOffPeakTurnAfterTakeover(this, state)` is not ported (ruling R-T5-21).
        let output_token_recovery_active =
            state.turn_request_state.output_token_continuation_count > 0;
        // Only a complete tool result batch may set this one-shot diagnostic; the ordinary
        // queue is not consumed at the start of a model round trip, so a future turn is not
        // merged into the current product turn.
        let drained_steer_for_next_request = state.drained_steer_for_next_request.take();

        if state.model_step_count > 0 && !output_token_recovery_active {
            let drained = drain_pending_runtime_commands_for_active_loop(runtime)?;
            state.background_subagent_result_consumed |=
                drained.background_subagent_result_consumed;
            state.workflow_result_consumed |= drained.workflow_result_consumed;
            append_turn_request_entries(&mut state.turn_request_state, &drained.runtime_entries);
            if drained.drained > 0 {
                state.repeated_tool_call_signature = None;
                state.repeated_tool_call_streak_count = 0;
            }
        }

        if state.completed_real_tool_result_batch && !output_token_recovery_active {
            state.completed_real_tool_result_batch = false;
            let recall_entry = consume_settled_project_memory_recall(
                runtime,
                ACTIVE_PROJECT_MEMORY_RETRIEVAL_BRANCH,
            );
            append_turn_request_entries(&mut state.turn_request_state, recall_entry.as_slice());
        }

        let compact_phase = if state.model_step_count == 0 {
            CompactPhase::PreRequest
        } else {
            CompactPhase::MidTurn
        };
        let trace_context = state.turn_trace_context.clone();
        let abort_signal = state.turn_abort_signal.clone();
        microcompact_if_needed(
            runtime,
            &trace_context,
            &mut state.events,
            Some(&abort_signal),
            MicrocompactContext {
                model: state.model.clone(),
                model_step_index: state.model_step_count as usize,
                phase: compact_phase,
                turn_request_state: &mut state.turn_request_state,
            },
        )?;
        aborted(state)?;

        let rapid_refill = evaluate_rapid_refill(state.compact_tracking.as_ref());
        let auto_compact_outcome;
        {
            let listing_tools = get_turn_tools(runtime, state)?;
            let agent_listing_tools = listing_tools.clone();
            let mut context = crate::runtime::methods::turn_loop_state::AutoCompactLoopContext {
                get_agent_listing_tools: Some(Arc::new(move || {
                    agent_listing_tools
                        .iter()
                        .map(
                            |tool| crate::runtime::methods::turn_loop_state::AgentListingTool {
                                name: tool.name.clone(),
                            },
                        )
                        .collect()
                })),
                compact_reason: zc_contracts::compact::index::CompactReason::ContextLimit,
                model_step_index: state.model_step_count,
                phase: compact_phase,
                rapid_refill,
                model: state.model.clone(),
                turn_request_state: std::mem::take(&mut state.turn_request_state),
                get_continuation_tools: Some(Arc::new(move || listing_tools.clone())),
            };
            let outcome = crate::runtime::methods::compact::auto_compact_if_needed(
                runtime,
                &trace_context,
                &mut state.events,
                Some(&abort_signal),
                &mut context,
            );
            state.turn_request_state = context.turn_request_state;
            auto_compact_outcome = outcome?;
        }
        if auto_compact_outcome == AutoCompactOutcome::RapidRefillBlocked {
            return Err(RuntimeError::from(create_compact_rapid_refill_error(
                CompactRapidRefillErrorInput {
                    consecutive_rapid_refills: rapid_refill.consecutive_rapid_refills,
                    max_consecutive_rapid_refills: MAX_CONSECUTIVE_RAPID_REFILLS,
                    tool_turn_threshold: RAPID_REFILL_TOOL_TURN_THRESHOLD,
                    tool_turns_since_compact: rapid_refill.tool_turns_since_compact,
                },
            )));
        }
        if auto_compact_outcome == AutoCompactOutcome::Compacted {
            record_compact_success(state, &rapid_refill);
            record_compact_history_round(state);
        }
        aborted(state)?;

        let mut finish_mcp = begin_preparation(&state.turn_trace_context, PreparationStage::Mcp);
        crate::runtime::methods::mcp::initialize_mcp(runtime, &state.turn_trace_context)?;
        // tools/list_changed takes effect only before a round starts.
        crate::runtime::methods::mcp::refresh_mcp_tools_if_changed(
            runtime,
            &state.turn_trace_context,
        )?;
        finish_mcp.end(None);
        aborted(state)?;
        let mut finish_tools =
            begin_preparation(&state.turn_trace_context, PreparationStage::Tools);
        let tools = get_turn_tools(runtime, state)?;
        finish_tools.end(None);
        if !output_token_recovery_active {
            append_runtime_agent_listing(
                runtime,
                &mut state.turn_request_state,
                &tools,
                &state.turn_trace_context,
            )?;
        }
        let needs_plan_exit = {
            let mut internal = runtime.lock();
            let needs = !output_token_recovery_active && internal.needs_plan_mode_exit_reminder;
            if needs {
                internal.needs_plan_mode_exit_reminder = false;
            }
            needs
        };
        if needs_plan_exit {
            commit_turn_request_entries(
                runtime,
                &mut state.turn_request_state,
                &[RuntimeMessageEntry::Attachment(
                    system_reminder_attachment_entry(
                        SystemReminderSource::PlanModeExit,
                        build_plan_mode_exit_reminder_body(),
                    ),
                )],
            );
        }
        let runtime_mode_reminder_body = if output_token_recovery_active {
            None
        } else {
            build_runtime_mode_reminder_body(
                &reminder_history(&state.turn_request_state.entries),
                get_mode(runtime),
                Some(get_plan_enabled(runtime)),
                None,
            )
        };
        if let Some(body) = runtime_mode_reminder_body {
            commit_turn_request_entries(
                runtime,
                &mut state.turn_request_state,
                &[RuntimeMessageEntry::Attachment(
                    system_reminder_attachment_entry(SystemReminderSource::RuntimeMode, body),
                )],
            );
        }
        if !output_token_recovery_active
            && tools.iter().any(|tool| tool.name == "TodoWrite")
            && should_build_todo_reminder(&reminder_history(&state.turn_request_state.entries))
        {
            let current_todos = read_session_todos_for_context(runtime, &state.turn_trace_context)?;
            let reminder_body = build_todo_reminder_body(&current_todos);
            commit_turn_request_entries(
                runtime,
                &mut state.turn_request_state,
                &[RuntimeMessageEntry::Attachment(
                    system_reminder_attachment_entry(
                        SystemReminderSource::TodoReminder,
                        reminder_body.clone(),
                    ),
                )],
            );
            let session_id = runtime.lock().session_id.clone();
            let mut metadata = Map::new();
            metadata.insert(
                "runtimeMessage".into(),
                serde_json::to_value(todo_reminder_runtime_metadata())
                    .map_err(|error| RuntimeError::new(error.to_string()))?,
            );
            persist_synthetic_user_notice_for_session(
                runtime,
                PersistSyntheticUserNoticeForSessionOptions {
                    message_id: create_message_id(None),
                    session_id,
                    source: SyntheticUserMessageSource::TodoReminder,
                    text: reminder_body,
                    trace_context: state.turn_trace_context.clone(),
                    metadata: Some(metadata),
                    visibility: None,
                },
            )?;
        }
        let output_style_reminder_body = if state.model_step_count == 0 {
            build_runtime_output_style_reminder_body(state.turn_output_style.as_ref())
        } else {
            None
        };
        if let Some(body) = output_style_reminder_body {
            // output_style is a provider-visible runtime attachment of the current turn: it
            // enters the in-memory history for the later requests but is not persisted.
            commit_turn_request_entries(
                runtime,
                &mut state.turn_request_state,
                &[RuntimeMessageEntry::Attachment(
                    system_reminder_attachment_entry(SystemReminderSource::OutputStyle, body),
                )],
            );
        }
        if !output_token_recovery_active {
            let tool_search_mode = runtime
                .lock()
                .config
                .tool_search
                .as_ref()
                .and_then(|search| search.mode);
            let registry = get_tool_registry(runtime);
            let announcement = build_tool_search_announcement(
                BuildToolExposureInput {
                    model: state.model.as_ref(),
                    mode: tool_search_mode,
                    tools: &tools,
                    registry: Some(registry.as_ref()),
                    entries: &state.turn_request_state.entries,
                },
                None,
            )
            .map_err(|error| RuntimeError::new(error.to_string()))?;
            if let Some(announcement) = announcement {
                // The announcement body and its incremental facts are persisted together;
                // otherwise fork/resume would treat announced tools as first seen again.
                let message_id = persist_runtime_reminder_message(
                    runtime,
                    &announcement,
                    &state.turn_trace_context,
                    PersistRuntimeReminderMessageOptions {
                        created: None,
                        model: Some(state.model.clone()),
                        anchor: build_projection_anchor(
                            &state.turn_trace_context,
                            Some(MessageAnchorOrigin::Synthetic),
                            None,
                        ),
                    },
                )?;
                if let Some(message_id) = message_id {
                    runtime.lock().latest_conversation_message_id = Some(message_id);
                }
                commit_turn_request_entries(
                    runtime,
                    &mut state.turn_request_state,
                    &[announcement],
                );
            }
        }
        // (2026-09-12) The former plugin_ui_state reminder at turn start is removed; plugins
        // reach the model through ui/update-model-context only.
        let mut request_entries = state.turn_request_state.entries.clone();
        // Dream may finish during the first model request of the same turn; every attachment
        // collection checks, so the one-shot update rides the next request.
        if !output_token_recovery_active
            && let Some(update) =
                crate::runtime::helpers::project_memory_dream::consume_pending_project_memory_update(
                    runtime,
                )
        {
            request_entries.push(RuntimeMessageEntry::Attachment(update));
        }
        let registry = get_tool_registry(runtime);
        let host = provider_request_host(runtime);
        let prepared = prepare_runtime_provider_request(
            &host,
            PrepareRuntimeProviderRequestInput {
                model: state.model.as_ref(),
                tools: &tools,
                registry: Some(registry.as_ref()),
                entries: &request_entries,
                prompt: None,
                apply_cache_control: Some(true),
                skip_cache_write: None,
            },
        )?;
        let logger = runtime.lock().logger.clone();
        if let Some(logger) = logger.as_ref() {
            let context: LogContext = serde_json::from_value(json!({
                "event": "tool.search.exposure",
                "enabled": prepared.tool_search.enabled,
                "mode": prepared.tool_search.mode,
                "reason": prepared.reason.as_str(),
                "catalogSize": prepared.tool_search.catalog.len(),
                "schemaCount": prepared.request.tools.len(),
            }))
            .unwrap_or_default();
            logger.debug("ToolSearch request exposure", Some(&context));
        }
        // The provider-visible user ordering projection moves the final latest user; cache
        // control is set after the projection so a raw synthetic entry does not take the cache
        // anchor.
        let recordable_entries = filter_output_token_continuation_entries(&prepared.entries);
        let recordable_messages = if recordable_entries.len() == prepared.entries.len() {
            prepared.projection.messages.clone()
        } else {
            build_runtime_provider_request_messages(
                &host,
                MessageProjectionInput {
                    entries: &recordable_entries,
                    apply_cache_control: Some(true),
                    skip_cache_write: None,
                    model: state.model.as_ref(),
                    loaded_tool_call_ids: Some(&prepared.loaded_tool_call_ids),
                },
            )?
            .messages
        };
        let model_label = format!("{}/{}", state.model.provider_id(), state.model.model_id());
        let next = state
            .turn_machine
            .start_model_request(&model_label, turn_state_messages(&recordable_messages)?)
            .map_err(|error| RuntimeError::from(*error))?;
        state.turn_machine = TurnMachineImpl::new(next);

        // A production package needs to know whether the turn crossed the provider boundary:
        // request metadata only, never prompt, messages or streaming chunks.
        if let Some(logger) = logger.as_ref() {
            // `Math.ceil(toolCallCount / 10)` (the count is never negative).
            let iteration = if state.tool_call_count == 0 {
                0
            } else {
                (state.tool_call_count + 9) / 10
            };
            let context = trace_log_context(
                &state.turn_trace_context,
                json!({
                    "event": "model.request.started",
                    "module": "core.runtime",
                    "status": "started",
                    "messageCount": prepared.request.messages.len(),
                    "iteration": Value::from(iteration),
                }),
            );
            logger.info("Model request started", Some(&context));
        }

        let result = run_model_backed_turn_step(
            runtime,
            state,
            RunModelBackedTurnStepOptions {
                drained_steer_for_next_request,
                latest_real_user_message_index: prepared
                    .projection
                    .diagnostics
                    .latest_real_user_message_index
                    .and_then(|index| usize::try_from(index).ok()),
                messages: prepared
                    .request
                    .messages
                    .iter()
                    .map(HistoryModelInputMessage::from)
                    .collect(),
                source_entries: prepared.projection.source_entries.clone(),
                recorded_messages: recordable_messages
                    .iter()
                    .map(HistoryModelInputMessage::from)
                    .collect(),
                request_entries,
                tools: prepared.request.tools.clone(),
                tool_search: Some(prepared.tool_search.clone()),
            },
        )?;

        if result == ModelStepResult::Break {
            break;
        }
    }
    Ok(())
}
