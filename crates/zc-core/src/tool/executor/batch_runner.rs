//! Port of `apps/zcode-cli/packages/core/src/tool/executor/batch-runner.ts` (162 lines): a
//! batch of tool calls in chunks of the allowed concurrency, and a schedule of parallel groups.
//!
//! Differences:
//! - `Promise.all` is `zc_rt::par::par_try_map` with one thread per call of the chunk; the first
//!   error is the batch's error, as a rejection of `Promise.all` is.
//! - The async generator `executeToolSchedule` is [`ToolScheduleGroups`], a
//!   [`ToolScheduleRun`]: each `next` resumes it to its next `yield` (a `batch_start` event, then
//!   the run of the group and its `batch_complete` event); `finish` is the generator's return
//!   value. The executor's `executeBatch` is a shared closure.
//! - A `maxConcurrency` of 0 is taken as 1 (the original loops forever on it).
//! - The commented-out skip of the original (after a blocking failure) is not carried over.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::logging::logger::{LogContext, LogStatus};
use zc_contracts::tracing::tracer::{
    CreateRootTraceContextOptions, create_root_trace_context, trace_context_to_log_context,
};
use zc_rt::CancelToken;
use zc_rt::par::par_try_map;

use crate::runtime::types::RuntimeError;
use crate::tool::executor::errors::create_error_result;
use crate::tool::executor::events::emit_tool_call_error;
use crate::tool::executor::types::{
    ToolBatchExecuteOptions, ToolExecuteOptions, ToolExecutorDeps, ToolScheduleRun,
};
use crate::tool::scheduler::ToolSchedule;
use crate::tool::types::{ExecutableToolCall, ToolBatchEvent, ToolExecutionResult};

const TOOL_CANCELLED_AFTER_TURN_STOP: &str =
    "Tool cancelled because a previous tool result requested a turn stop.";

/// `ExecuteToolCall`: runs one call.
pub type ExecuteToolCall<'a> = dyn Fn(
        &ExecutableToolCall,
        Option<&ToolExecuteOptions>,
    ) -> Result<ToolExecutionResult, RuntimeError>
    + Sync
    + 'a;

/// The executor's `executeBatch` as `executeToolSchedule` receives it.
pub type ExecuteToolBatch = Arc<
    dyn Fn(
            &[ExecutableToolCall],
            Option<&ToolBatchExecuteOptions>,
        ) -> Result<Vec<ToolExecutionResult>, RuntimeError>
        + Send
        + Sync,
>;

/// `executeToolBatch(deps, executeOne, toolCalls, options?)`.
pub fn execute_tool_batch(
    deps: &ToolExecutorDeps,
    execute_one: &ExecuteToolCall<'_>,
    tool_calls: &[ExecutableToolCall],
    options: Option<&ToolBatchExecuteOptions>,
) -> Result<Vec<ToolExecutionResult>, RuntimeError> {
    let max_concurrency = options
        .and_then(|options| options.max_concurrency)
        .unwrap_or(deps.max_concurrency);

    if tool_calls.len() <= max_concurrency {
        let base = options.map(|options| &options.base);
        return par_try_map(
            tool_calls.iter().collect(),
            tool_calls.len().max(1),
            |tool_call| execute_one(tool_call, base),
        );
    }

    let mut results = Vec::with_capacity(tool_calls.len());
    for batch in tool_calls.chunks(max_concurrency.max(1)) {
        let chunk_options = options.map(|options| ToolExecuteOptions {
            automation_turn: options.automation_turn,
            off_peak_turn: options.off_peak_turn,
            signal: options.signal.clone(),
            trace_context: options.trace_context.clone(),
            subagent_model_override: options.subagent_model_override.clone(),
            model: options.model.clone(),
            tool_search: options.tool_search.clone(),
        });
        let batch_results = par_try_map(batch.iter().collect(), batch.len(), |tool_call| {
            execute_one(
                tool_call,
                Some(chunk_options.as_ref().unwrap_or(&NO_OPTIONS)),
            )
        });
        results.extend(batch_results?);
    }
    Ok(results)
}

/// The options object the original builds for a chunk when the caller passed none (every
/// field `undefined`).
static NO_OPTIONS: std::sync::LazyLock<ToolExecuteOptions> =
    std::sync::LazyLock::new(ToolExecuteOptions::default);

/// Where the schedule generator stands between two `next` calls.
enum Step {
    /// Before the group at this index (its `batch_start` not yet yielded).
    Group(usize),
    /// `batch_start` of this group was yielded; the group runs on the next call.
    Run(usize, Vec<ExecutableToolCall>),
    /// `batch_complete` of this group was yielded; the turn-stop check runs on the next call.
    Completed(usize, bool),
    /// The generator returned.
    Done,
}

/// `executeToolSchedule`'s generator.
pub struct ToolScheduleGroups {
    deps: ToolExecutorDeps,
    execute_batch: ExecuteToolBatch,
    tool_map: HashMap<String, ExecutableToolCall>,
    schedule: ToolSchedule,
    options: Option<ToolBatchExecuteOptions>,
    max_concurrency: usize,
    all_results: Vec<ToolExecutionResult>,
    step: Step,
}

/// `executeToolSchedule(deps, executeBatch, toolCalls, schedule, options?)`.
pub fn execute_tool_schedule(
    deps: ToolExecutorDeps,
    execute_batch: ExecuteToolBatch,
    tool_calls: Vec<ExecutableToolCall>,
    schedule: ToolSchedule,
    options: Option<ToolBatchExecuteOptions>,
) -> Box<dyn ToolScheduleRun> {
    let max_concurrency = options
        .as_ref()
        .and_then(|options| options.max_concurrency)
        .unwrap_or(deps.max_concurrency);
    let tool_map = tool_calls
        .into_iter()
        .map(|tool_call| (tool_call.id.clone(), tool_call))
        .collect();
    Box::new(ToolScheduleGroups {
        deps,
        execute_batch,
        tool_map,
        schedule,
        options,
        max_concurrency,
        all_results: Vec::new(),
        step: Step::Group(0),
    })
}

impl ToolScheduleGroups {
    /// The calls of these ids that exist, in order.
    fn known(&self, ids: &[String]) -> Vec<ExecutableToolCall> {
        ids.iter()
            .filter_map(|id| self.tool_map.get(id).cloned())
            .collect()
    }

    /// The options a group runs with.
    fn group_options(&self) -> ToolBatchExecuteOptions {
        let options = self.options.as_ref();
        ToolBatchExecuteOptions {
            base: ToolExecuteOptions {
                automation_turn: options.and_then(|options| options.automation_turn),
                signal: options.and_then(|options| options.signal.clone()),
                trace_context: options.and_then(|options| options.trace_context.clone()),
                subagent_model_override: options
                    .and_then(|options| options.subagent_model_override.clone()),
                model: options.and_then(|options| options.model.clone()),
                tool_search: options.and_then(|options| options.tool_search.clone()),
                ..ToolExecuteOptions::default()
            },
            max_concurrency: Some(self.max_concurrency),
        }
    }

    /// The turn stop: every call of the later groups fails as cancelled.
    fn cancel_after_turn_stop(&mut self, group_index: usize) -> Result<(), RuntimeError> {
        let later: Vec<String> = self
            .schedule
            .parallel_groups
            .iter()
            .skip(group_index + 1)
            .flatten()
            .cloned()
            .collect();
        let skipped_tools = self.known(&later);
        let event_trace_context = self
            .options
            .as_ref()
            .and_then(|options| options.trace_context.clone())
            .or_else(|| self.deps.trace_context.clone())
            .unwrap_or_else(|| {
                create_root_trace_context(CreateRootTraceContextOptions {
                    session_id: Some(self.deps.session_id.clone()),
                    turn_id: self.deps.turn_id.clone(),
                    ..CreateRootTraceContextOptions::default()
                })
            });
        let turn_id = event_trace_context
            .turn_id
            .clone()
            .or_else(|| self.deps.turn_id.clone());

        for tool_call in skipped_tools {
            let mut context = Map::new();
            context.insert("toolCallId".to_string(), Value::from(tool_call.id.as_str()));
            context.insert("toolName".to_string(), Value::from(tool_call.name.as_str()));
            let error = create_core_error(
                CoreErrorType::ToolCancelled,
                TOOL_CANCELLED_AFTER_TURN_STOP,
                Some(CreateCoreErrorOptions {
                    context: Some(context),
                    recoverable: Some(true),
                    ..CreateCoreErrorOptions::default()
                }),
            );
            let result = create_error_result(&tool_call, &error, None, None);
            self.all_results.push(result.clone());
            emit_tool_call_error(
                &self.deps,
                &result.tool_call_id,
                &event_trace_context,
                turn_id.as_ref(),
                result.error.as_ref(),
                None,
                None,
            )?;
            if let Some(logger) = &self.deps.logger {
                let mut log: LogContext = trace_context_to_log_context(&event_trace_context);
                log.event = Some("tool.call.cancelled_after_turn_stop".into());
                log.module = Some("core.tool.executor".into());
                log.status = Some(LogStatus::Cancelled);
                log.tool_call_id = Some(result.tool_call_id.clone());
                log.extra
                    .insert("toolName".into(), Value::String(result.tool_name.clone()));
                logger.warn("Tool call cancelled after turn stop", Some(&log));
            }
        }
        Ok(())
    }
}

impl ToolScheduleRun for ToolScheduleGroups {
    fn next(&mut self, _cancel: &CancelToken) -> Result<Option<ToolBatchEvent>, RuntimeError> {
        loop {
            match std::mem::replace(&mut self.step, Step::Done) {
                Step::Group(group_index) => {
                    let Some(group) = self.schedule.parallel_groups.get(group_index).cloned()
                    else {
                        return Ok(None);
                    };
                    let group_tools = self.known(&group);
                    if group_tools.is_empty() {
                        self.step = Step::Group(group_index + 1);
                        continue;
                    }
                    self.step = Step::Run(group_index, group_tools);
                    return Ok(Some(ToolBatchEvent::BatchStart {
                        parallel_group_index: group_index,
                        tool_call_ids: group,
                    }));
                }
                Step::Run(group_index, group_tools) => {
                    let options = self.group_options();
                    let group_results = (self.execute_batch)(&group_tools, Some(&options))?;
                    self.all_results.extend(group_results.iter().cloned());
                    let should_stop_turn = group_results.iter().any(|result| {
                        result
                            .turn_control
                            .as_ref()
                            .is_some_and(|control| control.stop_turn_after_result)
                    });
                    self.step = Step::Completed(group_index, should_stop_turn);
                    return Ok(Some(ToolBatchEvent::BatchComplete {
                        parallel_group_index: group_index,
                        results: group_results,
                    }));
                }
                Step::Completed(group_index, should_stop_turn) => {
                    if should_stop_turn {
                        self.cancel_after_turn_stop(group_index)?;
                        return Ok(None);
                    }
                    self.step = Step::Group(group_index + 1);
                }
                Step::Done => return Ok(None),
            }
        }
    }

    fn finish(self: Box<Self>) -> Result<Vec<ToolExecutionResult>, RuntimeError> {
        Ok(self.all_results)
    }
}

#[cfg(test)]
mod tests {
    // Every expected value is lanes/t7/batch_runner_probe.ts's output.
    use std::sync::Mutex;

    use zc_contracts::events::session_events::SessionEvent;

    use super::*;
    use crate::tool::executor::permission_rules_persistence::tests::{bare_deps, probe_trace};
    use crate::tool::types::{ToolExecutionTurnControl, ToolExecutionTurnControlReason};

    fn call(id: &str) -> ExecutableToolCall {
        ExecutableToolCall {
            model_call_wrapper: None,
            id: id.to_string(),
            name: "Read".to_string(),
            input: serde_json::json!({}),
        }
    }

    fn ok(tool_call: &ExecutableToolCall, stop: bool) -> ToolExecutionResult {
        ToolExecutionResult {
            tool_call_id: tool_call.id.clone(),
            tool_name: tool_call.name.clone(),
            success: true,
            output: Value::from(tool_call.id.as_str()),
            turn_control: stop.then_some(ToolExecutionTurnControl {
                reason: ToolExecutionTurnControlReason::AutomationCreateLimit,
                stop_turn_after_result: true,
            }),
            follow_up_user_input: None,
            display: None,
            model_content: None,
            read_file_state_metadata: None,
            serialization: None,
            performance: None,
            error: None,
            duration_ms: 0,
            started_at: 0,
            completed_at: 0,
        }
    }

    fn ids(results: &[ToolExecutionResult]) -> Vec<&str> {
        results
            .iter()
            .map(|result| result.tool_call_id.as_str())
            .collect()
    }

    #[test]
    fn batches_run_at_once_or_in_chunks_with_the_original_options() {
        let mut deps = bare_deps();
        deps.max_concurrency = 2;
        let seen = Mutex::new(Vec::new());
        let one = |tool_call: &ExecutableToolCall, options: Option<&ToolExecuteOptions>| {
            seen.lock().unwrap().push((
                tool_call.id.clone(),
                options.map(|options| options.automation_turn),
            ));
            Ok(ok(tool_call, false))
        };
        let results = execute_tool_batch(&deps, &one, &[call("a"), call("b")], None).unwrap();
        assert_eq!(ids(&results), ["a", "b"]);
        let mut small = std::mem::take(&mut *seen.lock().unwrap());
        small.sort();
        assert_eq!(small, [("a".to_string(), None), ("b".to_string(), None)]);
        let options = ToolBatchExecuteOptions {
            base: ToolExecuteOptions {
                automation_turn: Some(true),
                ..ToolExecuteOptions::default()
            },
            max_concurrency: Some(2),
        };
        let results = execute_tool_batch(
            &deps,
            &one,
            &[call("a"), call("b"), call("c")],
            Some(&options),
        )
        .unwrap();
        assert_eq!(ids(&results), ["a", "b", "c"]);
        let mut chunked = std::mem::take(&mut *seen.lock().unwrap());
        chunked.sort();
        assert_eq!(
            chunked,
            ["a", "b", "c"].map(|id| (id.to_string(), Some(Some(true))))
        );
    }

    #[test]
    fn a_turn_stop_cancels_the_later_groups() {
        let emitted = Arc::new(Mutex::new(Vec::new()));
        let mut deps = bare_deps();
        deps.max_concurrency = 2;
        let sink = Arc::clone(&emitted);
        deps.emit_event = Arc::new(move |event: SessionEvent| {
            let value = serde_json::to_value(&event).expect("an event serializes");
            sink.lock().unwrap().push((
                value["type"].as_str().unwrap_or_default().to_string(),
                value["payload"]["toolCallId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                value["payload"]["error"]["message"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            ));
            Ok(())
        });
        let batches = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&batches);
        let run_batch: ExecuteToolBatch = Arc::new(move |tool_calls, options| {
            record.lock().unwrap().push((
                ids_of(tool_calls),
                options.and_then(|options| options.max_concurrency),
            ));
            Ok(tool_calls
                .iter()
                .map(|tool_call| ok(tool_call, tool_call.id == "b"))
                .collect())
        });
        let schedule = ToolSchedule {
            items: Vec::new(),
            parallel_groups: [
                vec!["zz"],
                vec!["a"],
                vec!["b", "c"],
                vec!["d"],
                vec!["e", "missing"],
            ]
            .map(|group| group.into_iter().map(String::from).collect())
            .to_vec(),
            execution_order: Vec::new(),
        };
        let mut trace = probe_trace();
        trace.turn_id = Some("turn-1".to_string());
        let mut run = execute_tool_schedule(
            deps,
            run_batch,
            ["a", "b", "c", "d", "e"].map(call).to_vec(),
            schedule,
            Some(ToolBatchExecuteOptions {
                base: ToolExecuteOptions {
                    trace_context: Some(trace),
                    ..ToolExecuteOptions::default()
                },
                max_concurrency: None,
            }),
        );
        let mut yielded = Vec::new();
        while let Some(event) = run.next(&CancelToken::new()).unwrap() {
            yielded.push(match event {
                ToolBatchEvent::BatchStart {
                    parallel_group_index,
                    tool_call_ids,
                } => format!("batch_start {parallel_group_index} {tool_call_ids:?}"),
                ToolBatchEvent::BatchComplete {
                    parallel_group_index,
                    results,
                } => format!("batch_complete {parallel_group_index} {:?}", ids(&results)),
                other => panic!("unexpected event {other:?}"),
            });
        }
        assert_eq!(
            yielded,
            [
                r#"batch_start 1 ["a"]"#,
                r#"batch_complete 1 ["a"]"#,
                r#"batch_start 2 ["b", "c"]"#,
                r#"batch_complete 2 ["b", "c"]"#,
            ]
        );
        assert_eq!(
            *batches.lock().unwrap(),
            [
                (vec!["a".to_string()], Some(2)),
                (vec!["b".to_string(), "c".to_string()], Some(2)),
            ]
        );
        let results = run.finish().unwrap();
        let summary: Vec<_> = results
            .iter()
            .map(|result| {
                (
                    result.tool_call_id.as_str(),
                    result.success,
                    result.error.as_ref().map(|error| error.type_.as_str()),
                    result.error.as_ref().map(|error| error.message.as_str()),
                )
            })
            .collect();
        let cancelled = Some(TOOL_CANCELLED_AFTER_TURN_STOP);
        assert_eq!(
            summary,
            [
                ("a", true, None, None),
                ("b", true, None, None),
                ("c", true, None, None),
                ("d", false, Some("tool_cancelled"), cancelled),
                ("e", false, Some("tool_cancelled"), cancelled),
            ]
        );
        let message = TOOL_CANCELLED_AFTER_TURN_STOP.to_string();
        assert_eq!(
            *emitted.lock().unwrap(),
            [
                (
                    "tool_call_error".to_string(),
                    "d".to_string(),
                    message.clone()
                ),
                ("tool_call_error".to_string(), "e".to_string(), message),
            ]
        );
    }

    fn ids_of(tool_calls: &[ExecutableToolCall]) -> Vec<String> {
        tool_calls
            .iter()
            .map(|tool_call| tool_call.id.clone())
            .collect()
    }
}
