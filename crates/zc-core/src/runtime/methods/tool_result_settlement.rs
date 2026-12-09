//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/tool-result-settlement.ts` (289
//! lines): `settleToolResults`, the closing of a step's tool results (request history, turn
//! machine, durable ToolParts, file checkpoints, recovery anchors, ledger, follow-up user input).
//!
//! Differences, each forced by the port: the three `ReadonlyMap`s are `HashMap`s keyed by the
//! tool call id string; `result.startedAt.getTime()` is the `i64` milliseconds already stored.
//!
//! The whole file compiles. Two more differences: the log calls without a trace context get a
//! plain `LogContext` from their object literal; `substring(0, 50)` of the debug log cuts at 50
//! UTF-16 units, a split surrogate pair becomes U+FFFD.

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::session_port::{
    TurnSteerDeliveryMode, TurnSteerInput, TurnSteerResult, TurnSteerSource,
};
use zc_contracts::interfaces::shared::{MessageId, PartId};
use zc_contracts::tracing::tracer::TraceContext;

use crate::agent::turn_state::ToolCall;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::internal_methods::SteerInputArg;
use crate::runtime::methods::steering::steer_turn;
use crate::runtime::methods::turn_loop_state::RegularTurnLoopState;
use crate::runtime::types::{RuntimeError, StreamedToolExecutionResult};
use crate::tool::types::ToolExecutionResult;

pub use settle::settle_tool_results;

mod settle {
    use serde_json::{Map, Value, json};
    use zc_contracts::events::stream_recovery_events::{
        StreamingToolExecutionTiming, StreamingToolLedgerStatus,
    };
    use zc_contracts::interfaces::session_store_port::MessagePart;
    use zc_contracts::model::index::ModelMessageContent;

    use crate::agent::message_history::{RuntimeMessageEntry, create_runtime_tool_result_entry};
    use crate::agent::turn_machine::{TurnMachine, TurnMachineImpl, TurnToolCompletion};
    use crate::repl::browser_turn_state::{
        RecordBrowserTurnToolResultInput, record_browser_turn_tool_result,
    };
    use crate::runtime::agent_runtime::AgentRuntime;
    use zc_contracts::logging::logger::LogContext;

    use crate::runtime::helpers::index::{
        is_error_for_tool_result, is_turn_cancellation_error, model_content_for_tool_result,
        stringify_tool_result_output,
    };
    use crate::runtime::helpers::streaming_tool_ledger::{
        EmitLedgerUpdateOptions, EmitRecoveryAnchorOptions, create_stream_recovery_anchor_id,
        emit_stream_recovery_anchor, emit_streaming_tool_ledger_update,
    };
    use crate::runtime::helpers::tool_result_media_persistence::{
        PersistToolResultMediaAttachmentsInput, persist_tool_result_media_attachments,
    };
    use crate::runtime::internal_turn_methods::EmitFileMutationCheckpointOptions;
    use crate::runtime::methods::message_persistence::persist_part;
    use crate::runtime::methods::tool_part_metadata::{
        completed_tool_part_metadata, mcp_tool_part_metadata,
    };
    use crate::runtime::methods::tool_part_persistence::project_tool_name_for_non_empty_boundary;
    use crate::runtime::methods::tools::emit_file_mutation_checkpoint;
    use crate::runtime::methods::turn_loop_state::RegularTurnLoopState;
    use crate::runtime::methods::turn_nested_model_usage::{
        EmitNestedModelUsageEventsInput, emit_nested_model_usage_events,
    };
    use crate::runtime::methods::turn_output_token_continuation::on_runtime::commit_turn_request_entries;
    use crate::runtime::methods::turn_tool_usage::record_tool_usage_from_result;
    use crate::runtime::types::RuntimeError;

    use super::{SettleToolResultsOptions, enqueue_follow_up_user_input_from_tool_result};

    /// `typeof s === "string" ? s.substring(0, 50)`: the first 50 UTF-16 code units (a
    /// surrogate pair cut in half becomes U+FFFD; JavaScript keeps the lone half).
    fn utf16_prefix(text: &str, units: usize) -> String {
        let prefix: Vec<u16> = text.encode_utf16().take(units).collect();
        String::from_utf16_lossy(&prefix)
    }

    /// A log call's plain object context (no trace fields, as the original's literal).
    fn plain_context(fields: Value) -> LogContext {
        serde_json::from_value(fields).unwrap_or_default()
    }

    /// A serializable value as a JSON object (`{...value}`); anything else spreads nothing.
    fn object_of<T: serde::Serialize>(value: &T) -> Map<String, Value> {
        match serde_json::to_value(value) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        }
    }

    /// `settleToolResults(state, options)`.
    pub fn settle_tool_results(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        options: SettleToolResultsOptions<'_>,
    ) -> Result<(), RuntimeError> {
        let results = &options.results;
        let tool_parts = options.tool_parts;
        let tool_call_by_id = options.tool_call_by_id;
        let streamed_results_by_id = options.streamed_results_by_id;
        // Root cause: the tool calls were already in history, but the old logic added the
        // results one by one after async saves; a failure midway left calls without results. The
        // whole batch of real results must enter both model histories synchronously before any
        // async closing. This only guarantees the current process history; the recovery anchor
        // still depends on each item persisting.
        let entries: Vec<RuntimeMessageEntry> = results
            .iter()
            .map(|result| {
                RuntimeMessageEntry::Message(create_runtime_tool_result_entry(
                    &result.tool_call_id,
                    &result.tool_name,
                    model_content_for_tool_result(result),
                    is_error_for_tool_result(result),
                    tool_call_by_id
                        .get(&result.tool_call_id)
                        .and_then(|call| call.model_call_wrapper),
                ))
            })
            .collect();
        commit_turn_request_entries(runtime, &mut state.turn_request_state, &entries);
        let (session_id, logger, artifact_store, session_store, registry) = {
            let internal = runtime.lock();
            (
                internal.session_id.clone(),
                internal.logger.clone(),
                internal.artifact_store.clone(),
                internal.session_store.clone(),
                internal.registry.clone(),
            )
        };
        for result in results {
            record_browser_turn_tool_result(RecordBrowserTurnToolResultInput {
                output: &result.output,
                session_id: session_id.to_string(),
                tool_name: result.tool_name.clone(),
                turn_id: state.turn_id.to_string(),
            });
        }
        emit_nested_model_usage_events(
            runtime,
            EmitNestedModelUsageEventsInput {
                events: &mut state.events,
                results,
                trace_context: &options.model_trace_context,
            },
        )?;
        for tool_result in results {
            let result_content = if tool_result.success {
                model_content_for_tool_result(tool_result)
            } else {
                ModelMessageContent::Text(match tool_result.error.as_ref() {
                    Some(error) => error.message.clone(),
                    None => stringify_tool_result_output(tool_result),
                })
            };
            state.turn_machine = TurnMachineImpl::new(state.turn_machine.complete_tool(
                &tool_result.tool_call_id,
                TurnToolCompletion {
                    success: tool_result.success,
                    content: result_content,
                },
            ));
        }
        let aggregated = state
            .turn_machine
            .aggregate_results()
            .map_err(|error| RuntimeError::from(*error))?;
        state.turn_machine = TurnMachineImpl::new(aggregated);
        if let Some(logger) = logger.as_ref() {
            let fields = json!({
                "resultCount": results.len(),
                "results": results.iter().map(|r| json!({
                    "toolName": r.tool_name,
                    "success": r.success,
                    "output": match &r.output {
                        Value::String(text) => json!(utf16_prefix(text, 50)),
                        _ => json!("[object]"),
                    },
                })).collect::<Vec<_>>(),
            });
            logger.debug("Tools executed", Some(&plain_context(fields)));
            let fields = json!({ "resultCount": results.len() });
            logger.debug("Injecting tool results", Some(&plain_context(fields)));
        }
        let mut deferred_checkpoint_cancellation: Option<RuntimeError> = None;
        let abort_signal = state.turn_abort_signal.clone();
        for result in results {
            record_tool_usage_from_result(runtime, result, &options.model_trace_context);
            let content = stringify_tool_result_output(result);
            let projected_result_tool_name =
                project_tool_name_for_non_empty_boundary(&result.tool_name);
            let persisted = tool_parts.get(&result.tool_call_id);
            if let Some(persisted) = persisted {
                let media_persistence = if result.success {
                    let model_content = model_content_for_tool_result(result);
                    persist_tool_result_media_attachments(PersistToolResultMediaAttachmentsInput {
                        artifact_store: artifact_store.as_deref(),
                        assistant_message_id: &options.assistant_message_id,
                        content: &model_content,
                        session_id: &session_id,
                        session_store: session_store.as_deref(),
                        tool_call_id: &result.tool_call_id,
                        tool_name: &result.tool_name,
                        trace_context: &options.model_trace_context,
                        turn_id: &state.turn_id,
                    })?
                } else {
                    None
                };
                let mut part_metadata = projected_result_tool_name
                    .metadata
                    .clone()
                    .unwrap_or_default();
                if let Some(wrapper) = tool_call_by_id
                    .get(&result.tool_call_id)
                    .and_then(|call| call.model_call_wrapper.as_ref())
                {
                    part_metadata.insert("modelCallWrapper".into(), json!(wrapper));
                }
                let part_state = if result.success {
                    let mut metadata = object_of(&completed_tool_part_metadata(result));
                    if let Some(media) = media_persistence.as_ref() {
                        metadata.insert(
                            "modelContentLayout".into(),
                            json!(media.model_content_layout),
                        );
                    }
                    let mut part_state = json!({
                        "status": "completed",
                        "input": persisted.input,
                        "output": content,
                        "title": projected_result_tool_name.tool_name,
                        "metadata": metadata,
                        "time": { "start": result.started_at, "end": result.completed_at },
                    });
                    if let Some(media) = media_persistence.as_ref() {
                        part_state["attachments"] = json!(media.attachments);
                    }
                    part_state
                } else {
                    // Fix reason: state.error faces the UI / logs and may be vaguer than the
                    // modelContent the model really received; the string content is kept beside
                    // it for an exact replay on cold resume.
                    let mut metadata = mcp_tool_part_metadata(
                        registry
                            .get_metadata(&result.tool_name)
                            .and_then(|metadata| metadata.mcp_presentation)
                            .as_ref(),
                    )
                    .map(|metadata| object_of(&metadata))
                    .unwrap_or_default();
                    if let Some(ModelMessageContent::Text(text)) = result.model_content.as_ref() {
                        metadata.insert("modelContent".into(), json!(text));
                    }
                    json!({
                        "status": "error",
                        "input": persisted.input,
                        "error": result
                            .error
                            .as_ref()
                            .map_or_else(|| content.clone(), |error| error.message.clone()),
                        "metadata": metadata,
                        "time": { "start": result.started_at, "end": result.completed_at },
                    })
                };
                let part: MessagePart = serde_json::from_value(json!({
                        "id": persisted.part_id,
                        "sessionID": session_id,
                        "messageID": options.assistant_message_id,
                        "type": "tool",
                        "callID": result.tool_call_id,
                        "declarationIndex": persisted.declaration_index,
                        "tool": projected_result_tool_name.tool_name,
                        "metadata": part_metadata,
                        "state": part_state,
                }))
                .map_err(|error| RuntimeError::named("TypeError", error.to_string()))?;
                persist_part(runtime, &part, &options.model_trace_context, None)?;
            }
            if let Some(logger) = logger.as_ref() {
                let fields = json!({
                    "toolCallId": result.tool_call_id,
                    "toolName": result.tool_name,
                    "success": result.success,
                    "contentLength": content.encode_utf16().count(),
                });
                logger.debug("addToolResult", Some(&plain_context(fields)));
            }
            // Fix reason: the checkpoint is an extra step after the tool result closes. A Stop
            // here must finish the persistence of every sibling first and must not enter the
            // reminder flush early.
            if let Err(error) = emit_file_mutation_checkpoint(
                runtime,
                EmitFileMutationCheckpointOptions {
                    abort_signal: Some(&abort_signal),
                    events: &mut state.events,
                    message_id: state.user_message_id.clone(),
                    result,
                    tool_message_id: Some(options.assistant_message_id.clone()),
                    trace_context: options.model_trace_context.clone(),
                },
            ) {
                if !is_turn_cancellation_error(&error, Some(&state.turn_abort_signal)) {
                    return Err(error);
                }
                deferred_checkpoint_cancellation.get_or_insert(error);
                continue;
            }
            if let Some(tool_call) = tool_call_by_id.get(&result.tool_call_id) {
                let tool_call_id = result.tool_call_id.clone();
                let result_part_id = persisted.map(|persisted| persisted.part_id.clone());
                let recovery_anchor_id =
                    create_stream_recovery_anchor_id(&options.assistant_message_id, &tool_call_id);
                emit_stream_recovery_anchor(
                    runtime,
                    &mut state.events,
                    &options.model_trace_context,
                    EmitRecoveryAnchorOptions {
                        assistant_message_id: options.assistant_message_id.clone(),
                        tool_call_id: tool_call_id.clone(),
                        tool_name: projected_result_tool_name.tool_name.clone(),
                        success: result.success,
                        result_part_id: result_part_id.clone(),
                        committed_at: result.completed_at,
                    },
                )?;
                emit_streaming_tool_ledger_update(
                    runtime,
                    &mut state.events,
                    &options.model_trace_context,
                    EmitLedgerUpdateOptions {
                        assistant_message_id: options.assistant_message_id.clone(),
                        tool_call,
                        status: StreamingToolLedgerStatus::ToolResultCommitted,
                        execution_timing: Some(
                            if streamed_results_by_id.contains_key(&result.tool_call_id) {
                                StreamingToolExecutionTiming::DuringStream
                            } else {
                                StreamingToolExecutionTiming::EndOfStream
                            },
                        ),
                        input: persisted.map(|persisted| persisted.input.clone()),
                        started_at: Some(result.started_at),
                        committed_at: Some(result.completed_at),
                        result_part_id,
                        recovery_anchor_id: Some(recovery_anchor_id),
                        blocked_reason: None,
                    },
                )?;
            }
            enqueue_follow_up_user_input_from_tool_result(
                runtime,
                state,
                result,
                &options.model_trace_context,
            )?;
        }

        if let Some(error) = deferred_checkpoint_cancellation {
            return Err(error);
        }
        Ok(())
    }
}

/// `ToolResultPart`.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolResultPart {
    /// `partID`.
    pub part_id: PartId,
    /// `declarationIndex`.
    pub declaration_index: usize,
    /// `input`.
    pub input: Map<String, Value>,
    /// `startedAt`.
    pub started_at: i64,
}

/// The options of `settle_tool_results`.
pub struct SettleToolResultsOptions<'a> {
    /// `assistantMessageId`.
    pub assistant_message_id: MessageId,
    /// `modelTraceContext`.
    pub model_trace_context: TraceContext,
    /// `results`.
    pub results: Vec<ToolExecutionResult>,
    /// `toolParts`.
    pub tool_parts: &'a HashMap<String, ToolResultPart>,
    /// `toolCallById`.
    pub tool_call_by_id: &'a HashMap<String, ToolCall>,
    /// `streamedResultsById`.
    pub streamed_results_by_id: &'a HashMap<String, StreamedToolExecutionResult>,
}

/// `enqueueFollowUpUserInputFromToolResult(state, result, traceContext)`. The tool's
/// `reasonSource` becomes the steer input's `source` by its wire string (the two enums share
/// their strings, as the original's one string type).
pub fn enqueue_follow_up_user_input_from_tool_result(
    runtime: &AgentRuntime,
    state: &RegularTurnLoopState,
    result: &ToolExecutionResult,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let Some(follow_up) = result.follow_up_user_input.as_ref() else {
        return Ok(());
    };

    let input = follow_up
        .input
        .trim_matches(zc_json::number::is_js_whitespace);
    if input.is_empty() {
        return Ok(());
    }

    let source: Option<TurnSteerSource> = serde_json::to_value(follow_up.reason_source)
        .ok()
        .and_then(|value| serde_json::from_value(value).ok());
    let steer_result = steer_turn(
        runtime,
        SteerInputArg::Input(Box::new(TurnSteerInput {
            model_selection_scope: None,
            highspeed_fallback_selection: None,
            input: input.to_owned(),
            input_id: None,
            query_id: None,
            expected_turn_id: state
                .active_turn
                .as_ref()
                .map(|active_turn| active_turn.turn_id.clone()),
            command_kind: None,
            source,
            input_presentation: None,
            delivery: Some(TurnSteerDeliveryMode::Guide),
            intent: None,
            attachments: None,
            pending_input_id: None,
            trace_context: Some(trace_context.clone()),
            tool_disallowlist: None,
        })),
    )?;
    let logger = runtime.lock().logger.clone();
    let Some(logger) = logger else {
        return Ok(());
    };

    match steer_result {
        TurnSteerResult::Queued {
            pending_input_id, ..
        } => {
            let fields = json!({
                "event": "tool.follow_up_user_input.queued",
                "module": "core.runtime",
                "pendingInputId": pending_input_id,
                "reasonSource": follow_up.reason_source,
                "status": "waiting",
                "toolCallId": result.tool_call_id,
                "toolName": result.tool_name,
            });
            logger.debug(
                "Queued follow-up user input from tool result",
                Some(&trace_log_context(trace_context, fields)),
            );
        }
        TurnSteerResult::Rejected {
            active_turn_id,
            reason,
        } => {
            // Fix reason: ExitPlanMode approval feedback must become a real user message; a
            // rejection here means the active turn state is broken or the input exceeds the
            // steer limit, and it must not be swallowed silently.
            let fields = json!({
                "activeTurnId": active_turn_id,
                "event": "tool.follow_up_user_input.rejected",
                "module": "core.runtime",
                "reason": reason,
                "reasonSource": follow_up.reason_source,
                "status": "failed",
                "toolCallId": result.tool_call_id,
                "toolName": result.tool_name,
            });
            logger.warn(
                "Failed to queue follow-up user input from tool result",
                Some(&trace_log_context(trace_context, fields)),
            );
        }
    }
    Ok(())
}
