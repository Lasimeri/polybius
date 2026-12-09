//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-input-adjustments.ts`
//! (105 lines): the input adjustments of the confirmation window, the step after the approval
//! and before the handler (docs/dynamic-workflow/launch.md "Adjusting the settings in the
//! window").
//!
//! The broker puts the fields the user changed in the window on the result's
//! `inputAdjustments`; this file hands them to the tool's own `applyInputAdjustments` and gets
//! the adjusted input back. It sits at the end of the permission flow rather than in the
//! handler because an adjustment belongs to "what the user approved", while the handler should
//! only face a settled input (the same reason as `resolveInput`).
//!
//! Differences: the `ok: true | false` union is [`PermissionInputAdjustmentOutcome`];
//! `isToolHandlerFailure(outcome)` is the `Failed` arm of the tool's typed result;
//! `deps.getWorkingDirectory?.()` is always present in the Rust deps, so the context always
//! carries a working directory.

use serde_json::{Map, Value};
use zc_contracts::logging::logger::{LogContext, LogStatus};
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};

use crate::tool::executor::errors::{create_error_result, create_tool_handler_failure_error};
use crate::tool::executor::types::ToolExecutorDeps;
use crate::tool::types::{
    ExecutableToolCall, ToolEntry, ToolExecutionResult, ToolInputAdjustmentResult,
    ToolInputResolutionContext,
};

/// `PermissionInputAdjustmentOutcome`.
#[derive(Debug, Clone)]
pub enum PermissionInputAdjustmentOutcome {
    /// `{ ok: true, executionInput, applied? }`
    Ok {
        /// The input the handler runs with.
        execution_input: Value,
        /// The adjustments the tool applied.
        applied: Option<Map<String, Value>>,
    },
    /// `{ ok: false, result }`
    Rejected {
        /// The failure result of the call.
        result: Box<ToolExecutionResult>,
    },
}

/// `buildToolInputResolutionContext(deps)`: the context `resolveInput` and
/// `applyInputAdjustments` share. Both must read the same ports: the model resolved by this
/// catalog before the window is resolved again by the same catalog after the approval.
pub fn build_tool_input_resolution_context(deps: &ToolExecutorDeps) -> ToolInputResolutionContext {
    let working_directory = (deps.get_working_directory)();
    ToolInputResolutionContext {
        working_directory: Some(working_directory),
        runtime_task_registry: deps.runtime_task_registry.clone(),
        dynamic_workflow_run_port: deps.dynamic_workflow_run_port.clone(),
        model_catalog_port: deps.model_catalog_port.clone(),
        session_id: Some(deps.session_id.clone()),
        has_loaded_skill: deps.has_loaded_skill.clone(),
    }
}

/// The options of [`apply_permission_input_adjustments`].
#[derive(Clone, Copy)]
pub struct ApplyPermissionInputAdjustmentsOptions<'a> {
    /// The executor's dependencies.
    pub deps: &'a ToolExecutorDeps,
    /// The tool.
    pub entry: &'a ToolEntry,
    /// The tool call.
    pub tool_call: &'a ExecutableToolCall,
    /// The approved input.
    pub execution_input: &'a Value,
    /// The fields the user changed in the window.
    pub adjustments: Option<&'a Map<String, Value>>,
    /// The trace.
    pub trace_context: &'a TraceContext,
}

/// `applyPermissionInputAdjustments(options)`.
pub fn apply_permission_input_adjustments(
    options: ApplyPermissionInputAdjustmentsOptions<'_>,
) -> PermissionInputAdjustmentOutcome {
    let ApplyPermissionInputAdjustmentsOptions {
        adjustments,
        deps,
        entry,
        execution_input,
        tool_call,
        trace_context,
    } = options;
    let Some(adjustments) = adjustments.filter(|adjustments| !adjustments.is_empty()) else {
        return PermissionInputAdjustmentOutcome::Ok {
            execution_input: execution_input.clone(),
            applied: None,
        };
    };
    let log_context = |event: &str, status: LogStatus| -> LogContext {
        let mut context = trace_context_to_log_context(trace_context);
        context.event = Some(event.to_string());
        context.module = Some("core.tool.executor".to_string());
        context.status = Some(status);
        context.tool_call_id = Some(tool_call.id.clone());
        context.extra.insert(
            "adjustedKeys".into(),
            Value::Array(adjustments.keys().cloned().map(Value::String).collect()),
        );
        context
            .extra
            .insert("toolName".into(), Value::String(tool_call.name.clone()));
        context
    };
    let Some(apply_input_adjustments) = &entry.apply_input_adjustments else {
        // The broker synthesizes adjustments only for tools that declare this step; reaching
        // here means broker and tool declaration are out of step. Run with the original
        // input and leave a trace, instead of refusing a call the user already approved.
        if let Some(logger) = &deps.logger {
            logger.warn(
                "Permission input adjustments ignored: the tool does not apply them",
                Some(&log_context(
                    "tool.permission.input_adjustments_ignored",
                    LogStatus::Completed,
                )),
            );
        }
        return PermissionInputAdjustmentOutcome::Ok {
            execution_input: execution_input.clone(),
            applied: None,
        };
    };
    let outcome = apply_input_adjustments(
        execution_input,
        adjustments,
        &build_tool_input_resolution_context(deps),
    );
    match outcome {
        ToolInputAdjustmentResult::Failed(failure) => {
            if let Some(logger) = &deps.logger {
                let mut context = log_context(
                    "tool.permission.input_adjustments_rejected",
                    LogStatus::Failed,
                );
                context
                    .extra
                    .insert("errorCode".into(), Value::from(failure.error_code));
                logger.warn("Permission input adjustments rejected", Some(&context));
            }
            PermissionInputAdjustmentOutcome::Rejected {
                result: Box::new(create_error_result(
                    tool_call,
                    &create_tool_handler_failure_error(tool_call, &failure),
                    None,
                    None,
                )),
            }
        }
        ToolInputAdjustmentResult::Adjusted { input, applied } => {
            if let Some(logger) = &deps.logger {
                let mut context = log_context(
                    "tool.permission.input_adjustments_applied",
                    LogStatus::Completed,
                );
                context.extra.insert(
                    "appliedKeys".into(),
                    Value::Array(
                        applied
                            .iter()
                            .flat_map(|applied| applied.keys().cloned())
                            .map(Value::String)
                            .collect(),
                    ),
                );
                logger.info("Permission input adjustments applied", Some(&context));
            }
            PermissionInputAdjustmentOutcome::Ok {
                execution_input: input,
                applied,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::tool::executor::permission_rules_persistence::tests::{
        RecordingLogger, bare_deps, probe_trace,
    };
    use crate::tool::handlers::glob::glob_tool_entry;

    // Every expected value was printed by the original (lanes/t7/unwrap_probe.ts, "adjust").
    #[test]
    fn hands_the_window_adjustments_to_the_tool() {
        let logger = Arc::new(RecordingLogger::default());
        let mut deps = bare_deps();
        deps.logger = Some(logger.clone());
        deps.get_working_directory = Arc::new(|| "/w".to_string());
        let trace = probe_trace();
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "c1".to_string(),
            name: "v".to_string(),
            input: json!({}),
        };
        let input = json!({ "a": 1 });
        let plain = glob_tool_entry();
        let mut adjusting = glob_tool_entry();
        adjusting.apply_input_adjustments = Some(Arc::new(|input, adjustments, context| {
            let mut adjusted = input.as_object().cloned().unwrap_or_default();
            adjusted.extend(adjustments.clone());
            adjusted.insert("cwd".to_string(), json!(context.working_directory.clone()));
            ToolInputAdjustmentResult::Adjusted {
                input: Value::Object(adjusted),
                applied: json!({ "b": 2 }).as_object().cloned(),
            }
        }));
        let empty = Map::new();
        let b = json!({ "b": 2 }).as_object().cloned().unwrap_or_default();
        let run = |entry: &ToolEntry, adjustments: Option<&Map<String, Value>>| {
            apply_permission_input_adjustments(ApplyPermissionInputAdjustmentsOptions {
                deps: &deps,
                entry,
                tool_call: &call,
                execution_input: &input,
                adjustments,
                trace_context: &trace,
            })
        };
        let unchanged = |outcome: PermissionInputAdjustmentOutcome| match outcome {
            PermissionInputAdjustmentOutcome::Ok {
                execution_input,
                applied,
            } => execution_input == json!({ "a": 1 }) && applied.is_none(),
            PermissionInputAdjustmentOutcome::Rejected { .. } => false,
        };

        assert!(unchanged(run(&plain, None)));
        assert!(unchanged(run(&plain, Some(&empty))));
        assert!(logger.take().is_empty());
        assert!(unchanged(run(&plain, Some(&b))));
        match run(&adjusting, Some(&b)) {
            PermissionInputAdjustmentOutcome::Ok {
                execution_input,
                applied,
            } => {
                assert_eq!(execution_input, json!({ "a": 1, "b": 2, "cwd": "/w" }));
                assert_eq!(applied, Some(b.clone()));
            }
            PermissionInputAdjustmentOutcome::Rejected { .. } => panic!("not rejected"),
        }

        let logs = logger.take();
        let expected = [
            (
                "warn",
                "Permission input adjustments ignored: the tool does not apply them",
                "tool.permission.input_adjustments_ignored",
            ),
            (
                "info",
                "Permission input adjustments applied",
                "tool.permission.input_adjustments_applied",
            ),
        ];
        assert_eq!(logs.len(), expected.len());
        for ((level, message, context), (want_level, want_message, want_event)) in
            logs.iter().zip(expected)
        {
            assert_eq!(*level, want_level);
            assert_eq!(message, want_message);
            assert_eq!(context.trace_id.as_deref(), Some("t"));
            assert_eq!(context.span_id.as_deref(), Some("p"));
            assert_eq!(context.event.as_deref(), Some(want_event));
            assert_eq!(context.module.as_deref(), Some("core.tool.executor"));
            assert_eq!(context.status, Some(LogStatus::Completed));
            assert_eq!(context.tool_call_id.as_deref(), Some("c1"));
            assert_eq!(context.extra.get("adjustedKeys"), Some(&json!(["b"])));
            assert_eq!(context.extra.get("toolName"), Some(&json!("v")));
        }
        assert_eq!(logs[0].2.extra.get("appliedKeys"), None);
        assert_eq!(logs[1].2.extra.get("appliedKeys"), Some(&json!(["b"])));
    }
}
