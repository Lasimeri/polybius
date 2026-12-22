//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/tools.ts` (306 lines): the runtime's
//! tool scheduling and execution entry points, the ToolCallScheduled events, the workspace
//! file-mutation checkpoint and the permission request/resolution events. Written, not compiled
//! (wrapped). Each function has the parameters and return type of the trait method of the same
//! name (`internal_turn_methods.rs`), with `runtime: &AgentRuntime` first.
//!
//! Differences, each forced by the port:
//! - `getCurrentTraceContext() ?? this.rootTraceContext`: there is no AsyncLocalStorage
//!   (deps.rs C1), so the root trace context is used where no explicit one is passed.
//! - The executor's async generator is `ToolScheduleRun` (`next(cancel)` / `finish()`); the
//!   cancel token handed to `next` is the options' `signal`, or a fresh never-cancelled token.
//! - `crypto.randomUUID()` is `zc_rt::id::random_uuid()`.
//!
//! WAITS ON: `crate::tool::executor::result_display::create_mcp_tool_display`,
//! `helpers::index::{get_file_mutation_checkpoint_candidate,
//! stringify_workspace_checkpoint_artifact, record_turn_file_change, find_parallel_group_index,
//! is_resolvable_permission_broker}` (lane t6), `ArtifactStore::write_tool_result_artifact`.
//!
//! RUN 5 first check of the whole file (then re-wrapped): 35 errors. The known wrong guesses,
//! for the next run's groups: `zc_contracts::ids` does not exist; `zc_rt::id` and
//! `zc_rt::clock::system()` do not exist; `create_mcp_tool_display` is in
//! `result_display::on_executor`; `crate::tool::types` has no `ToolCall`, `ToolDependency`,
//! `ToolSchedule`, `WriteToolResultArtifact*`; `ToolEntry` has no `permission` (lane t6 reads
//! `entry.declaration.permission`); `helpers::index::TurnFileChangeInput` does not exist; the
//! logger takes `Option<&LogContext>` (build it with `crate::runtime::deps::trace_log_context`);
//! `runtime.lock().tool_executor` is an `Option<Arc<dyn ToolExecutor>>`; `PermissionBrokerResult`
//! has no `Default`; its `decision` is `PermissionDecision`; `RuntimeError` has no
//! `From<Box<CoreError>>`.
//!
//! RUN 6 group 1 (unwrapped, compiles): `emit_file_mutation_checkpoint`. Differences:
//! `candidate.structuredPatch` (JSON hunks) is decoded into `DiffHunk`s for
//! `record_turn_file_change`; a hunk that does not decode is skipped (the original passes the
//! value through untyped).

use serde_json::json;
use zc_contracts::interfaces::tool_artifact_store_port::{
    ToolArtifactRetention, ToolArtifactWriteRequest,
};
use zc_contracts::tools::write::DiffHunk;
use zc_rt::{Clock, SystemClock};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::{RewindScope, SessionEventType, trace_log_context};
use crate::runtime::helpers::index::{
    RecordTurnFileChangeInput, WORKSPACE_CHECKPOINT_CONTENT_TYPE, create_turn_cancelled_error,
    get_file_mutation_checkpoint_candidate, is_turn_cancellation_error, record_turn_file_change,
    stringify_workspace_checkpoint_artifact, throw_if_turn_aborted,
};
use crate::runtime::internal_turn_methods::EmitFileMutationCheckpointOptions;
use crate::runtime::methods::events::{append_event, create_event};
use crate::runtime::types::RuntimeError;

/// `emitFileMutationCheckpoint(options)`.
pub fn emit_file_mutation_checkpoint(
    runtime: &AgentRuntime,
    options: EmitFileMutationCheckpointOptions<'_>,
) -> Result<(), RuntimeError> {
    let (artifact_store, session_id, logger) = {
        let internal = runtime.lock();
        (
            internal.artifact_store.clone(),
            internal.session_id.clone(),
            internal.logger.clone(),
        )
    };
    let Some(artifact_store) = artifact_store else {
        return Ok(());
    };
    if !options.result.success {
        return Ok(());
    }
    let Some(candidate) = get_file_mutation_checkpoint_candidate(&options.result.output) else {
        return Ok(());
    };
    let result = options.result;
    let trace_context = &options.trace_context;
    let abort_signal = options.abort_signal;

    let attempt = (|| -> Result<(), RuntimeError> {
        throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;
        let created_at = zc_json::date::to_iso(SystemClock::new().wall_ms());
        let artifact = artifact_store.write_tool_result_artifact(
            &ToolArtifactWriteRequest {
                session_id: session_id.clone(),
                turn_id: trace_context.turn_id.clone(),
                tool_call_id: result.tool_call_id.clone(),
                tool_name: result.tool_name.clone(),
                content: stringify_workspace_checkpoint_artifact(
                    &candidate,
                    &result.tool_call_id,
                    &result.tool_name,
                    &created_at,
                ),
                content_type: Some(WORKSPACE_CHECKPOINT_CONTENT_TYPE.to_string()),
                retention: Some(ToolArtifactRetention::Session),
                trace: Some(trace_context.clone()),
            },
            &abort_signal.cloned().unwrap_or_default(),
        )?;
        throw_if_turn_aborted(abort_signal).map_err(|error| RuntimeError::from(*error))?;

        let event = create_event(
            runtime,
            SessionEventType::CheckpointCreated,
            json!({
                "checkpointId": format!("checkpoint_{}", zc_shared::uuid::create_uuid()),
                "messageId": options.message_id,
                "targetMessageId": options.message_id,
                "toolMessageId": options.tool_message_id,
                "scope": RewindScope::Workspace,
                "snapshotRef": artifact.uri,
                "diffRef": artifact.uri,
                "fileCount": 1,
            }),
            trace_context,
        );
        append_event(runtime, event.clone(), trace_context)?;
        options.events.push(event);
        let hunks: Vec<DiffHunk> = candidate
            .structured_patch
            .iter()
            .filter_map(|hunk| serde_json::from_value(hunk.clone()).ok())
            .collect();
        record_turn_file_change(
            &mut runtime.lock().current_turn_file_changes,
            RecordTurnFileChangeInput {
                after_content: candidate.content.as_deref(),
                before_content: candidate.original_file.as_deref(),
                path: &candidate.file_path,
                structured_patch: &hunks,
                tool_name: &result.tool_name,
            },
        );
        if let Some(logger) = logger.as_ref() {
            let context = trace_log_context(
                trace_context,
                json!({
                    "event": "checkpoint.created",
                    "fileCount": 1,
                    "module": "core.runtime",
                    "status": "completed",
                    "toolCallId": result.tool_call_id,
                    "toolName": result.tool_name,
                }),
            );
            logger.debug("Workspace checkpoint created", Some(&context));
        }
        Ok(())
    })();

    if let Err(error) = attempt {
        if is_turn_cancellation_error(&error, abort_signal) {
            return Err(RuntimeError::from(create_turn_cancelled_error(&error)));
        }
        if let Some(logger) = logger.as_ref() {
            let context = trace_log_context(
                trace_context,
                json!({
                    "errorMessage": error.message(),
                    "event": "checkpoint.create.failed",
                    "filePath": candidate.file_path,
                    "module": "core.runtime",
                    "status": "failed",
                    "toolCallId": result.tool_call_id,
                    "toolName": result.tool_name,
                }),
            );
            logger.warn("Workspace checkpoint creation failed", Some(&context));
        }
    }
    Ok(())
}

pub use scheduling::{
    emit_permission_request, emit_tool_scheduled_events, execute_tools, resolve_permission,
    schedule_tools,
};

/// RUN 6 group 2: scheduling, execution and the permission events.
mod scheduling {
    use serde_json::{Value, json};
    use zc_contracts::events::session_events::{PermissionDecision, SessionEvent};
    use zc_contracts::interfaces::permission_port::PermissionBrokerResult;
    use zc_contracts::interfaces::shared::{MessageId, ToolCallId};
    use zc_contracts::logging::logger::LogContext;
    use zc_contracts::tools::contract::ToolSideEffectScope;
    use zc_contracts::tracing::tracer::TraceContext;
    use zc_rt::{Clock, SystemClock};

    use crate::agent::turn_state::ToolCall;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::SessionEventType;
    use crate::runtime::helpers::index::{
        find_parallel_group_index, is_resolvable_permission_broker,
    };
    use crate::runtime::methods::events::{append_event, create_event};
    use crate::runtime::types::{
        ExecuteToolsOptions, ExecuteToolsResult, PermissionDecisionResult, RuntimeError,
    };
    use crate::tool::executor::result_display::on_executor::create_mcp_tool_display;
    use crate::tool::executor::types::{ToolBatchExecuteOptions, ToolExecuteOptions};
    use crate::tool::scheduler::{ToolDependency, ToolSchedule};
    use crate::tool::types::{ExecutableToolCall, ToolBatchEvent};

    /// A log call's plain object context (no trace fields, as the original's literal).
    fn plain_context(fields: Value) -> LogContext {
        serde_json::from_value(fields).unwrap_or_default()
    }

    /// `scheduleTools(toolCalls)`.
    pub fn schedule_tools(
        runtime: &AgentRuntime,
        tool_calls: &[ToolCall],
    ) -> Result<ToolSchedule, RuntimeError> {
        let (registry, scheduler) = {
            let internal = runtime.lock();
            (internal.registry.clone(), internal.tool_scheduler.clone())
        };
        let dependencies: Vec<ToolDependency> = tool_calls
            .iter()
            .map(|tc| {
                let entry = registry.get(&tc.name);
                let metadata = entry.as_ref().map(|entry| &entry.metadata);
                // `entry?.permission?.sideEffectScope ?? metadata?.sideEffectScope`: the
                // declaration's permission spec always carries a scope.
                let side_effect_scope = entry
                    .as_ref()
                    .map(|entry| entry.declaration.permission.side_effect_scope);
                ToolDependency {
                    tool_call_id: tc.id.clone(),
                    tool_name: Some(tc.name.clone()),
                    depends_on: Vec::new(),
                    // `metadata?.readOnly === undefined ? undefined : readOnly && scope === "none"`.
                    read_only: metadata.map(|metadata| {
                        metadata.read_only && side_effect_scope == Some(ToolSideEffectScope::None)
                    }),
                    destructive: metadata.map(|metadata| metadata.destructive),
                    concurrent_safe: metadata.map(|metadata| metadata.concurrent_safe),
                    side_effect_scope,
                }
            })
            .collect();

        scheduler
            .schedule(&dependencies)
            .map_err(|error| RuntimeError::from(*error))
    }

    /// `executeTools(toolCalls, schedule, options?)`.
    pub fn execute_tools(
        runtime: &AgentRuntime,
        tool_calls: &[ToolCall],
        schedule: &ToolSchedule,
        options: Option<ExecuteToolsOptions>,
    ) -> Result<ExecuteToolsResult, RuntimeError> {
        let options = options.unwrap_or_default();
        let executable_calls: Vec<ExecutableToolCall> = tool_calls
            .iter()
            .map(|tc| ExecutableToolCall {
                id: tc.id.clone(),
                name: tc.name.clone(),
                input: tc.input.clone(),
                model_call_wrapper: tc.model_call_wrapper,
            })
            .collect();
        let (logger, executor, root_trace_context) = {
            let internal = runtime.lock();
            (
                internal.logger.clone(),
                internal.executor.clone(),
                internal.root_trace_context.clone(),
            )
        };
        // The constructor sets the executor before the runtime is handed out (`config.rs`
        // `get_tool_executor`); an absent one is an error here, never a panic.
        let executor =
            executor.ok_or_else(|| RuntimeError::new("executeTools: no tool executor"))?;
        let trace_context = options.trace_context.clone().unwrap_or(root_trace_context);
        let mut events: Vec<SessionEvent> = Vec::new();

        if let Some(logger) = logger.as_ref() {
            let fields = json!({
                "toolCalls": executable_calls.len(),
                "parallelGroups": schedule.parallel_groups.len(),
            });
            logger.debug(
                "executeTools: executing schedule",
                Some(&plain_context(fields)),
            );
        }

        let cancel = options.signal.clone().unwrap_or_default();
        let mut generator = executor.execute_schedule(
            executable_calls,
            schedule.clone(),
            Some(ToolBatchExecuteOptions {
                base: ToolExecuteOptions {
                    automation_turn: options.automation_turn,
                    off_peak_turn: options.off_peak_turn,
                    signal: options.signal.clone(),
                    trace_context: Some(trace_context.clone()),
                    subagent_model_override: options.subagent_model_override.clone(),
                    model: options.model.clone(),
                    tool_search: options.tool_search.clone(),
                },
                ..Default::default()
            }),
        );

        while let Some(event) = generator.next(&cancel)? {
            match event {
                ToolBatchEvent::BatchStart { tool_call_ids, .. } => {
                    if let Some(on_batch_start) = options.on_batch_start.as_ref() {
                        on_batch_start(&tool_call_ids)?;
                    }
                }
                ToolBatchEvent::BatchComplete {
                    results: batch_results,
                    ..
                } => {
                    let batch_complete_event = create_event(
                        runtime,
                        SessionEventType::ToolBatchComplete,
                        json!({
                            "toolCallIds": batch_results
                                .iter()
                                .map(|result| result.tool_call_id.clone())
                                .collect::<Vec<_>>(),
                            "successCount": batch_results.iter().filter(|result| result.success).count(),
                            "errorCount": batch_results.iter().filter(|result| !result.success).count(),
                        }),
                        &trace_context,
                    );
                    append_event(runtime, batch_complete_event.clone(), &trace_context)?;
                    events.push(batch_complete_event);
                }
                // The original reads only the two batch events of the generator.
                ToolBatchEvent::ToolStart { .. }
                | ToolBatchEvent::ToolComplete { .. }
                | ToolBatchEvent::Error { .. } => {}
            }
        }
        let results = generator.finish()?;

        if let Some(logger) = logger.as_ref() {
            let fields = json!({ "resultCount": results.len() });
            logger.debug("executeTools: completed", Some(&plain_context(fields)));
        }
        Ok(ExecuteToolsResult { results, events })
    }

    /// `emitToolScheduledEvents(toolCalls, schedule, assistantMessageId, traceContext)`.
    pub fn emit_tool_scheduled_events(
        runtime: &AgentRuntime,
        tool_calls: &[ToolCall],
        schedule: &ToolSchedule,
        assistant_message_id: &MessageId,
        trace_context: &TraceContext,
    ) -> Result<Vec<SessionEvent>, RuntimeError> {
        let mut events = Vec::new();
        let registry = runtime.lock().registry.clone();

        for item in &schedule.items {
            // `new Map(toolCalls.map(...))`: the last call of a repeated id wins.
            let Some(tool_call) = tool_calls
                .iter()
                .rev()
                .find(|tool_call| tool_call.id == item.tool_call_id)
            else {
                continue;
            };
            if tool_call
                .name
                .trim_matches(zc_json::number::is_js_whitespace)
                .is_empty()
            {
                // Projecting an empty name into an ordinary string for the scheduled event would
                // collide with a legal tool of the same name. An empty name only needs the
                // registry-miss result to recover the model; it builds no product tool life cycle.
                continue;
            }
            // The MCP name comes from registry discovery, not the synthesised provider tool name.
            // Carried from the scheduled stage so that the whole
            // pending/permission/running/stop life cycle can be shown.
            let display = create_mcp_tool_display(
                registry
                    .get_metadata(&tool_call.name)
                    .and_then(|metadata| metadata.mcp_presentation)
                    .as_ref(),
            );
            let mut payload = json!({
                "toolCallId": item.tool_call_id,
                "assistantMessageId": assistant_message_id,
                "toolName": tool_call.name,
                "input": tool_call.input,
                "dependencies": item.dependencies,
                "parallelGroupIndex": find_parallel_group_index(schedule, &item.tool_call_id),
                "canRunParallel": item.can_run_parallel,
                "display": display,
                "schedule": {
                    "parallelGroups": schedule.parallel_groups,
                    "executionOrder": schedule.execution_order,
                },
            });
            // `undefined` in the original, so the key is absent (recorded:
            // lanes/t23/stream_compare.out, scenario read, line 14).
            if display.is_none()
                && let Some(payload) = payload.as_object_mut()
            {
                payload.shift_remove("display");
            }
            let event = create_event(
                runtime,
                SessionEventType::ToolCallScheduled,
                payload,
                trace_context,
            );
            append_event(runtime, event.clone(), trace_context)?;
            events.push(event);
        }

        Ok(events)
    }

    /// `emitPermissionRequest(toolCallId, toolName, riskLevel)`.
    pub fn emit_permission_request(
        runtime: &AgentRuntime,
        tool_call_id: &ToolCallId,
        tool_name: &str,
        risk_level: &str,
    ) -> Result<(), RuntimeError> {
        let trace_context = runtime.lock().root_trace_context.clone();
        let event = create_event(
            runtime,
            SessionEventType::PermissionRequested,
            json!({
                "toolCallId": tool_call_id,
                "toolName": tool_name,
                "riskLevel": risk_level,
                "reason": format!("Tool {tool_name} requires approval"),
                "input": {},
            }),
            &trace_context,
        );
        append_event(runtime, event, &trace_context)
    }

    /// `resolvePermission(toolCallId, decision)`.
    pub fn resolve_permission(
        runtime: &AgentRuntime,
        tool_call_id: &ToolCallId,
        decision: PermissionDecisionResult,
    ) -> Result<(), RuntimeError> {
        let broker_result = PermissionBrokerResult {
            decision: if decision.allowed {
                PermissionDecision::Allow
            } else {
                PermissionDecision::Deny
            },
            reason: decision.reason.clone(),
            preserve_reason_formatting: None,
            reason_source: None,
            modified_input: decision.modified_input.clone(),
            permission_updates: decision.permission_updates.clone(),
            session_permission_updates: None,
            input_adjustments: None,
            resolved_at: Some(SystemClock::new().wall_ms()),
        };

        let (permission_broker, trace_context) = {
            let internal = runtime.lock();
            (
                internal.permission_broker.clone(),
                internal.root_trace_context.clone(),
            )
        };
        if is_resolvable_permission_broker(permission_broker.as_ref())
            && permission_broker.resolve_permission(tool_call_id, &broker_result)
        {
            return Ok(());
        }

        let event = create_event(
            runtime,
            SessionEventType::PermissionResolved,
            json!({
                "toolCallId": tool_call_id,
                "decision": broker_result.decision,
                "reason": broker_result.reason,
                "modifiedInput": broker_result.modified_input,
            }),
            &trace_context,
        );
        append_event(runtime, event, &trace_context)
    }
}
