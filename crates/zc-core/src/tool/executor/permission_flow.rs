//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-flow.ts` (338 lines): the
//! permission stage of one tool call, `resolveToolPermission`.
//!
//! The flow result and the answer reading are the original's shapes of
//! `permission_response::on_executor`; the capability and its context those of
//! `permission_capability::on_executor`.
//!
//! Differences from the TypeScript:
//! - The ten positional parameters are [`ResolveToolPermissionInput`].
//! - `{ ...resolveRuntimePermissionContext(deps), ...preparedContext, mode, workingDirectory,
//!   workspaceRoot }` is built field by field; a field of `preparedContext` wins when it is
//!   `Some` (a JavaScript spread of an absent key keeps the base).
//! - The memory-file helpers, the input preparation and the recheck return `Result`; their
//!   error becomes the call's failed result through `create_error_result`.

use serde_json::{Map, Value};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};
use zc_contracts::events::session_events::{PermissionDecision, random_uuid};
use zc_contracts::interfaces::permission_port::{PermissionApprovalMode, PermissionBrokerResult};
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::logging::logger::{LogContext, LogStatus};
use zc_contracts::telemetry::agent_execution::{
    ToolExecutionSpanWriter, ToolPermissionTelemetryDecision,
};
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};
use zc_rt::{CancelToken, Clock, SystemClock};

use crate::hooks::types::HookRunResult;
use crate::permission::service::{PermissionBehavior, PermissionContext};
use crate::tool::executor::approval_gate::{ResolvedToolApprovalGate, resolve_tool_approval};
use crate::tool::executor::errors::{create_error_result, create_permission_error_result};
use crate::tool::executor::events::{emit_permission_denied, emit_permission_resolved};
use crate::tool::executor::hook_flow::apply_pre_tool_permission_decision;
use crate::tool::executor::memory_file_permission::{
    MemoryFilePermissionInput, MemoryFileTargetInput, apply_memory_file_permission,
};
use crate::tool::executor::permission_capability::on_executor::{
    resolve_runtime_permission_capability, resolve_runtime_permission_context,
};
use crate::tool::executor::permission_input::prepare_permission_input;
use crate::tool::executor::permission_input_adjustments::{
    ApplyPermissionInputAdjustmentsOptions, PermissionInputAdjustmentOutcome,
    apply_permission_input_adjustments,
};
use crate::tool::executor::permission_input_recheck::{
    RecheckPermissionHookModifiedInput, recheck_permission_hook_modified_input,
};
use crate::tool::executor::permission_request::{
    PermissionRequestApproval, RequestPermissionResponseParams, request_permission_response,
};
use crate::tool::executor::permission_responder_race::{
    PermissionResponderRaceOutcome, PermissionResponderSource,
};
use crate::tool::executor::permission_response::on_executor::{
    InterpretPermissionResponseParams, PermissionFlowResult, PermissionResponseTransition,
    interpret_permission_response,
};
use crate::tool::executor::permission_rules_persistence::{
    ApplyGrantedPermissionUpdatesOptions, apply_granted_permission_updates,
    load_project_permission_ruleset,
};
use crate::tool::executor::permission_suggestions::build_default_permission_updates;
use crate::tool::executor::types::ToolExecutorDeps;
use crate::tool::executor::utils::summarize_input;
use crate::tool::types::{ExecutableToolCall, ToolEntry, ToolRuntimePermissionCapabilityContext};

/// The ten parameters of `resolveToolPermission`.
pub struct ResolveToolPermissionInput<'a> {
    /// `deps`
    pub deps: &'a ToolExecutorDeps,
    /// `toolCall`
    pub tool_call: &'a ExecutableToolCall,
    /// `entry`
    pub entry: &'a ToolEntry,
    /// `executionInput`
    pub execution_input: Value,
    /// `preToolHookResult`
    pub pre_tool_hook_result: &'a HookRunResult,
    /// `mode`
    pub mode: CollaborationMode,
    /// `traceContext`
    pub trace_context: &'a TraceContext,
    /// `signal`
    pub signal: Option<&'a CancelToken>,
    /// `telemetry`
    pub telemetry: Option<&'a dyn ToolExecutionSpanWriter>,
    /// `preparedContext`
    pub prepared_context: Option<&'a ToolRuntimePermissionCapabilityContext>,
}

fn cancelled_result(tool_call: &ExecutableToolCall) -> PermissionFlowResult {
    let error = create_core_error(
        CoreErrorType::ToolCancelled,
        "Tool execution cancelled",
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..Default::default()
        }),
    );
    PermissionFlowResult::Denied(Box::new(create_error_result(tool_call, &error, None, None)))
}

fn failed_result(tool_call: &ExecutableToolCall, error: &CoreError) -> PermissionFlowResult {
    PermissionFlowResult::Denied(Box::new(create_error_result(tool_call, error, None, None)))
}

fn log_context(
    trace_context: &TraceContext,
    event: &str,
    status: LogStatus,
    tool_call: &ExecutableToolCall,
    extra: Map<String, Value>,
) -> LogContext {
    let mut context: LogContext = trace_context_to_log_context(trace_context);
    context.event = Some(event.into());
    context.module = Some("core.tool.executor".into());
    context.status = Some(status);
    context.tool_call_id = Some(tool_call.id.clone());
    context.extra.extend(extra);
    context
        .extra
        .insert("toolName".into(), Value::String(tool_call.name.clone()));
    context
}

fn json<T: serde::Serialize>(value: T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// `resolveToolPermission(deps, toolCall, entry, executionInput, preToolHookResult, mode,
/// traceContext, signal?, telemetry?, preparedContext?)`.
pub fn resolve_tool_permission(input: ResolveToolPermissionInput<'_>) -> PermissionFlowResult {
    let ResolveToolPermissionInput {
        deps,
        tool_call,
        entry,
        mut execution_input,
        pre_tool_hook_result,
        mode,
        trace_context,
        signal,
        telemetry,
        prepared_context,
    } = input;
    let base = resolve_runtime_permission_context(deps);
    let prepared = prepared_context.cloned().unwrap_or_default();
    let context = ToolRuntimePermissionCapabilityContext {
        runtime_scope: prepared.runtime_scope.or(base.runtime_scope),
        bash_shell_selection: prepared.bash_shell_selection.or(base.bash_shell_selection),
        mode: Some(mode),
        working_directory: prepared.working_directory.or(base.working_directory),
        workspace_root: prepared.workspace_root.or(base.workspace_root),
    };
    let working_directory = context.working_directory.clone().unwrap_or_default();
    let workspace_root = context.workspace_root.clone().unwrap_or_default();
    let project_rules = match load_project_permission_ruleset(deps) {
        Ok(rules) => rules,
        Err(error) => {
            let core = create_core_error(
                CoreErrorType::StorageError,
                "Failed to load project permission rules",
                Some(CreateCoreErrorOptions {
                    cause: Some(std::sync::Arc::new(error)),
                    recoverable: Some(true),
                    ..Default::default()
                }),
            );
            return failed_result(tool_call, &core);
        }
    };
    let mut first_input = true;
    let mut hooks_available = true;
    let mut permission_wait_ms: i64 = 0;
    // Root cause: re-entering recursively re-ran the hooks and took a question's answer
    // for a new operation; an explicit transition only re-judges the new input.
    loop {
        if signal.is_some_and(CancelToken::is_cancelled) {
            return cancelled_result(tool_call);
        }
        let rule_policy = entry
            .resolve_permission_rule_policy
            .as_ref()
            .and_then(|resolve| resolve(&execution_input, Some(&context)));
        let session_mode_port = deps.session_mode_port.as_ref();
        let mut decision = deps.permission_service.check_permission(
            &PermissionContext {
                tool_name: tool_call.name.clone(),
                input: execution_input.clone(),
                risk_level: entry.metadata.risk_level,
                mode,
                plan_enabled: session_mode_port.and_then(|port| port.is_plan_enabled()),
                pre_plan_mode: session_mode_port.and_then(|port| port.get_pre_plan_mode()),
                // The draft pre-approval and the real tool input share the prepared cwd;
                // it must not be dropped when Guarded is merged.
                working_directory: Some(working_directory.clone()),
            },
            Some(&resolve_runtime_permission_capability(
                entry,
                &execution_input,
                &context,
            )),
            project_rules.as_ref(),
            rule_policy.as_deref(),
        );
        if first_input && decision.approval_mode != Some(PermissionApprovalMode::UserOnce) {
            decision = apply_pre_tool_permission_decision(&decision, pre_tool_hook_result, mode);
        }
        first_input = false;
        let memory_root = deps.get_memory_root.as_ref().and_then(|get| get());
        decision = match apply_memory_file_permission(MemoryFilePermissionInput {
            target: MemoryFileTargetInput {
                execution_input: &execution_input,
                memory_root: memory_root.as_deref(),
                tool_name: &tool_call.name,
                working_directory: &working_directory,
                workspace_root: &workspace_root,
            },
            decision: &decision,
        }) {
            Ok(decision) => decision,
            Err(error) => {
                return PermissionFlowResult::Denied(Box::new(create_error_result(
                    tool_call, &*error, None, None,
                )));
            }
        };
        // Why: the unified approval flow once lost the original log contract; the
        // correlation fields are restored, the input is still logged only as a summary.
        if let Some(logger) = &deps.logger {
            let mut extra = Map::new();
            extra.insert("decision".into(), json(decision.decision));
            extra.insert(
                "inputSummary".into(),
                Value::Object(summarize_input(&tool_call.input)),
            );
            extra.insert("mode".into(), json(mode));
            extra.insert("reason".into(), json(&decision.reason));
            extra.insert("riskLevel".into(), json(decision.risk_level));
            extra.insert("ruleId".into(), json(&decision.rule_id));
            extra.insert("sideEffectScope".into(), json(decision.side_effect_scope));
            let status = match decision.decision {
                PermissionBehavior::Allow => LogStatus::Completed,
                PermissionBehavior::Ask => LogStatus::Waiting,
                _ => LogStatus::Failed,
            };
            logger.debug(
                "Tool permission evaluated",
                Some(&log_context(
                    trace_context,
                    "tool.permission.evaluated",
                    status,
                    tool_call,
                    extra,
                )),
            );
        }
        if decision.allowed {
            if let Some(telemetry) = telemetry {
                telemetry.set_permission_decision(if permission_wait_ms != 0 {
                    ToolPermissionTelemetryDecision::Granted
                } else {
                    ToolPermissionTelemetryDecision::NotRequired
                });
            }
            return PermissionFlowResult::Allowed {
                execution_input,
                permission_wait_ms: Some(permission_wait_ms),
                input_adjustments: None,
            };
        }
        if decision.decision == PermissionBehavior::Deny {
            if let Some(telemetry) = telemetry {
                telemetry.set_permission_decision(ToolPermissionTelemetryDecision::Denied);
            }
            if let Err(error) =
                emit_permission_denied(deps, tool_call, decision.reason.as_deref(), trace_context)
            {
                return PermissionFlowResult::Denied(Box::new(create_error_result(
                    tool_call, &error, None, None,
                )));
            }
            if let Some(logger) = &deps.logger {
                let mut extra = Map::new();
                extra.insert("decision".into(), json(decision.decision));
                extra.insert("mode".into(), json(mode));
                extra.insert("reason".into(), json(&decision.reason));
                extra.insert("ruleId".into(), json(&decision.rule_id));
                logger.warn(
                    "Tool permission denied",
                    Some(&log_context(
                        trace_context,
                        "tool.permission.denied",
                        LogStatus::Failed,
                        tool_call,
                        extra,
                    )),
                );
            }
            let mut error_context = Map::new();
            error_context.insert("mode".into(), json(mode));
            error_context.insert("ruleId".into(), json(&decision.rule_id));
            return PermissionFlowResult::Denied(Box::new(create_permission_error_result(
                tool_call,
                decision.reason.as_deref(),
                &error_context,
                None,
            )));
        }

        // A tool preview only governs an ordinary approval; it never overrides Guarded's
        // single confirmation.
        let tool_approval = if decision.approval_mode == Some(PermissionApprovalMode::UserOnce) {
            None
        } else {
            Some(resolve_tool_approval(
                deps,
                tool_call,
                entry,
                &execution_input,
                trace_context,
            ))
        };
        let gate = tool_approval
            .as_ref()
            .map_or(ResolvedToolApprovalGate::Ask, |approval| approval.gate);
        // The decision's own options policy (an MCP question under Plan) overrides the
        // tool's declared one.
        let approval = PermissionRequestApproval {
            display: tool_approval
                .as_ref()
                .and_then(|approval| approval.display.clone()),
            options_policy: match decision.options_policy {
                Some(policy) if gate == ResolvedToolApprovalGate::Ask => Some(policy),
                _ => tool_approval
                    .as_ref()
                    .and_then(|approval| approval.options_policy),
            },
        };
        if gate == ResolvedToolApprovalGate::Proceed {
            if let Some(telemetry) = telemetry {
                telemetry.set_permission_decision(ToolPermissionTelemetryDecision::NotRequired);
            }
            return PermissionFlowResult::Allowed {
                execution_input,
                permission_wait_ms: Some(permission_wait_ms),
                input_adjustments: None,
            };
        }

        let request_id = format!("perm_{}", random_uuid());
        let clock = SystemClock::new();
        let started_at = clock.wall_ms();
        let suggested_permission_updates =
            if decision.approval_mode == Some(PermissionApprovalMode::UserOnce) {
                Vec::new()
            } else {
                rule_policy
                    .as_ref()
                    .map(|policy| policy.suggested_permission_updates())
                    .unwrap_or_else(|| {
                        build_default_permission_updates(
                            &tool_call.name,
                            &execution_input,
                            entry.permission_capability_group,
                        )
                    })
            };
        if let Some(telemetry) = telemetry {
            telemetry.mark_permission_requested();
        }
        let attempt = (|| -> Result<
                (PermissionResponseTransition, PermissionBrokerResult),
                crate::runtime::types::RuntimeError,
            > {
                let mut outcome = request_permission_response(RequestPermissionResponseParams {
                    deps,
                    tool_call,
                    input: &execution_input,
                    decision: &decision,
                    mode,
                    request_id: &request_id,
                    trace_context,
                    suggested_permission_updates: &suggested_permission_updates,
                    approval: Some(&approval),
                    run_hooks: hooks_available
                        && decision.approval_mode != Some(PermissionApprovalMode::UserOnce),
                    signal,
                })?;
                hooks_available = false;
                let mut rewrite = None;
                // Outside guarded, the published re-judge scope and grant semantics of the
                // hook, project and memory rules are kept.
                if mode != CollaborationMode::Guarded
                    && outcome.source == PermissionResponderSource::Hook
                    && outcome.result.decision == PermissionDecision::Modify
                {
                    let normalized = prepare_permission_input(
                        outcome
                            .result
                            .modified_input
                            .as_ref()
                            .unwrap_or(&execution_input),
                        entry,
                    )
                    .map_err(|error| *error)?;
                    let recheck =
                        recheck_permission_hook_modified_input(RecheckPermissionHookModifiedInput {
                            context: &context,
                            deps,
                            entry,
                            mode,
                            modified_input: &normalized,
                            project_rules: project_rules.as_ref(),
                            tool_call,
                        })
                        .map_err(|error| *error)?;
                    let recheck_decision = recheck.permission_decision;
                    if recheck_decision
                        .as_ref()
                        .is_some_and(|d| d.decision == PermissionBehavior::Ask)
                    {
                        // The old branch called the broker again with the same requestId, so a
                        // late answer could approve the new input. The project/memory re-judge
                        // scope is kept; the lifecycle takes the same end-then-new transition.
                        rewrite = Some(PermissionResponseTransition::Rewrite { input: normalized });
                    } else {
                        execution_input = normalized;
                        let mut result = outcome.result.clone();
                        result.modified_input = None;
                        result.decision = if recheck_decision
                            .as_ref()
                            .is_some_and(|d| d.decision == PermissionBehavior::Deny)
                        {
                            PermissionDecision::Deny
                        } else {
                            PermissionDecision::Allow
                        };
                        result.reason = recheck_decision
                            .and_then(|d| d.reason)
                            .or(outcome.result.reason.clone());
                        outcome = PermissionResponderRaceOutcome {
                            source: PermissionResponderSource::Hook,
                            result,
                        };
                    }
                }
                let transition = match rewrite {
                    Some(rewrite) => rewrite,
                    None => interpret_permission_response(InterpretPermissionResponseParams {
                        deps,
                        tool_call,
                        entry,
                        input: &execution_input,
                        mode,
                        decision: &decision,
                        outcome: &outcome,
                        request_id: &request_id,
                    })
                    .map_err(|error| *error)?,
                };
                let mut resolved = outcome.result.clone();
                resolved.resolved_at = resolved.resolved_at.or(Some(clock.wall_ms()));
                Ok((transition, resolved))
            })();
        let (transition, resolved) = match attempt {
            Ok(pair) => pair,
            Err(error) => {
                let thrown_core = match &error {
                    crate::runtime::types::RuntimeError::Thrown(thrown) => thrown.core.clone(),
                    crate::runtime::types::RuntimeError::Cancelled(_) => None,
                };
                let core_error = match thrown_core {
                    Some(core) => *core,
                    None => {
                        let mut error_context = Map::new();
                        error_context.insert("requestId".into(), json(&request_id));
                        error_context.insert("toolCallId".into(), json(&tool_call.id));
                        error_context.insert("toolName".into(), json(&tool_call.name));
                        create_core_error(
                            if mode == CollaborationMode::Guarded {
                                CoreErrorType::ToolExecutionFailed
                            } else {
                                CoreErrorType::PermissionDenied
                            },
                            "Permission request failed",
                            Some(CreateCoreErrorOptions {
                                cause: Some(std::sync::Arc::new(error)),
                                context: Some(error_context),
                                recoverable: Some(true),
                                ..Default::default()
                            }),
                        )
                    }
                };
                let resolved: PermissionBrokerResult = PermissionBrokerResult {
                    decision: PermissionDecision::Deny,
                    reason: Some(core_error.message.clone()),
                    resolved_at: Some(clock.wall_ms()),
                    ..serde_json::from_value(serde_json::json!({ "decision": "deny" }))
                        .expect("a bare decision is a broker result")
                };
                (
                    PermissionResponseTransition::Complete(failed_result(tool_call, &core_error)),
                    resolved,
                )
            }
        };
        permission_wait_ms += 0.max(clock.wall_ms() - started_at);
        // Only here does a request end: validation errors, cancellation, rewrites and
        // normal answers all emit exactly one final state.
        if let Err(error) =
            emit_permission_resolved(deps, tool_call, &request_id, &resolved, trace_context)
        {
            return PermissionFlowResult::Denied(Box::new(create_error_result(
                tool_call, &error, None, None,
            )));
        }
        if let Some(logger) = &deps.logger {
            let mut extra = Map::new();
            extra.insert("requestId".into(), json(&request_id));
            extra.insert("mode".into(), json(mode));
            extra.insert("ruleId".into(), json(&decision.rule_id));
            extra.insert("decision".into(), json(resolved.decision));
            extra.insert("reason".into(), json(&resolved.reason));
            let status = if matches!(
                resolved.decision,
                PermissionDecision::Allow | PermissionDecision::Modify
            ) {
                LogStatus::Completed
            } else {
                LogStatus::Failed
            };
            logger.info(
                "Tool permission resolved",
                Some(&log_context(
                    trace_context,
                    "tool.permission.resolved",
                    status,
                    tool_call,
                    extra,
                )),
            );
        }
        let result = match transition {
            PermissionResponseTransition::Rewrite { input } => {
                execution_input = input;
                continue;
            }
            PermissionResponseTransition::Complete(result) => result,
        };
        if let Some(telemetry) = telemetry {
            telemetry.set_permission_decision(match result {
                PermissionFlowResult::Allowed { .. } => ToolPermissionTelemetryDecision::Granted,
                PermissionFlowResult::Denied(_) => ToolPermissionTelemetryDecision::Denied,
            });
        }
        let PermissionFlowResult::Allowed {
            execution_input: allowed_input,
            ..
        } = result
        else {
            return result;
        };
        if signal.is_some_and(CancelToken::is_cancelled) {
            return cancelled_result(tool_call);
        }
        if let Some(update_failure) =
            apply_granted_permission_updates(ApplyGrantedPermissionUpdatesOptions {
                deps,
                permission_updates: resolved.permission_updates.as_deref(),
                request_id: &request_id,
                session_permission_updates: resolved.session_permission_updates.as_deref(),
                tool_call,
                trace_context,
            })
        {
            return PermissionFlowResult::Denied(Box::new(update_failure));
        }
        return match apply_permission_input_adjustments(ApplyPermissionInputAdjustmentsOptions {
            deps,
            entry,
            tool_call,
            execution_input: &allowed_input,
            adjustments: resolved.input_adjustments.as_ref(),
            trace_context,
        }) {
            PermissionInputAdjustmentOutcome::Rejected { result } => {
                PermissionFlowResult::Denied(result)
            }
            PermissionInputAdjustmentOutcome::Ok {
                execution_input,
                applied,
            } => PermissionFlowResult::Allowed {
                execution_input,
                permission_wait_ms: Some(permission_wait_ms),
                input_adjustments: applied,
            },
        };
    }
}

#[cfg(test)]
mod tests {
    // Every expected value is lanes/t7/permission_flow_probe.ts's output.
    use std::sync::{Arc, Mutex};

    use serde_json::json;
    use zc_contracts::events::session_events::SessionEvent;
    use zc_contracts::interfaces::permission_port::{
        PermissionBrokerPort, PermissionBrokerRequest, PermissionBrokerRequestOptions,
    };
    use zc_contracts::interfaces::session_port::PortError;

    use super::*;
    use crate::tool::executor::permission_rules_persistence::tests::{bare_deps, probe_trace};
    use crate::tool::handlers::read::read_tool_entry;
    use crate::tool::handlers::write::write_tool_entry;

    struct AnswerBroker(Option<Value>);

    impl PermissionBrokerPort for AnswerBroker {
        fn request_permission(
            &self,
            _request: &PermissionBrokerRequest,
            _options: &PermissionBrokerRequestOptions,
        ) -> Result<PermissionBrokerResult, PortError> {
            Ok(
                serde_json::from_value(self.0.clone().expect("only asked when a case answers"))
                    .expect("a broker answer parses"),
            )
        }
    }

    #[test]
    fn six_cases_match_the_original() {
        let cases = [
            ("read-build", true, CollaborationMode::Build, None, false),
            ("write-plan", false, CollaborationMode::Plan, None, false),
            (
                "write-allow",
                false,
                CollaborationMode::Build,
                Some(json!({"decision": "allow"})),
                false,
            ),
            (
                "write-deny",
                false,
                CollaborationMode::Build,
                Some(json!({"decision": "deny", "reason": "no"})),
                false,
            ),
            (
                "write-modify",
                false,
                CollaborationMode::Build,
                Some(
                    json!({"decision": "modify", "modifiedInput": {"file_path": "/w/b.txt", "content": "y"}}),
                ),
                false,
            ),
            (
                "write-cancelled",
                false,
                CollaborationMode::Build,
                Some(json!({"decision": "allow"})),
                true,
            ),
        ];
        let mut seen = Vec::new();
        for (label, read, mode, answer, cancelled) in cases {
            let events = Arc::new(Mutex::new(Vec::<String>::new()));
            let mut deps = bare_deps();
            deps.get_working_directory = Arc::new(|| "/w".to_string());
            deps.get_workspace_root = Arc::new(|| "/w".to_string());
            deps.permission_broker = Arc::new(AnswerBroker(answer));
            let sink = Arc::clone(&events);
            deps.emit_event = Arc::new(move |event: SessionEvent| {
                let value = serde_json::to_value(&event).expect("an event serializes");
                sink.lock()
                    .unwrap()
                    .push(value["type"].as_str().unwrap_or_default().to_string());
                Ok(())
            });
            let entry = if read {
                read_tool_entry()
            } else {
                write_tool_entry()
            };
            let call = ExecutableToolCall {
                model_call_wrapper: None,
                id: "c1".to_string(),
                name: if read { "Read" } else { "Write" }.to_string(),
                input: json!({"file_path": "/w/a.txt", "content": "x"}),
            };
            let signal = CancelToken::new();
            if cancelled {
                signal.cancel(zc_rt::CancelReason::User);
            }
            let result = resolve_tool_permission(ResolveToolPermissionInput {
                deps: &deps,
                tool_call: &call,
                entry: &entry,
                execution_input: call.input.clone(),
                pre_tool_hook_result: &HookRunResult::default(),
                mode,
                trace_context: &probe_trace(),
                signal: Some(&signal),
                telemetry: None,
                prepared_context: None,
            });
            let events = events.lock().unwrap().join(",");
            let line = match result {
                PermissionFlowResult::Allowed {
                    execution_input,
                    permission_wait_ms,
                    input_adjustments,
                } => format!(
                    "{label} allowed {} {} {} [{events}]",
                    zc_json::stringify::to_string(&execution_input),
                    permission_wait_ms.is_some(),
                    input_adjustments.is_some()
                ),
                PermissionFlowResult::Denied(result) => {
                    let error = result.error.expect("a denial carries its error");
                    format!(
                        "{label} denied {} {} {:?} {} [{events}]",
                        error.type_,
                        error.message,
                        error.code,
                        error
                            .detail
                            .is_some_and(|detail| detail.starts_with("request=perm_")),
                    )
                }
            };
            seen.push(line);
        }
        assert_eq!(
            seen,
            [
                r#"read-build allowed {"file_path":"/w/a.txt","content":"x"} true false []"#,
                "write-plan denied permission_denied Plan mode only allows read-only, non-destructive tools Some(\"PERMISSION_DENIED\") false [permission_denied]",
                r#"write-allow allowed {"file_path":"/w/a.txt","content":"x"} true false [permission_requested,permission_resolved]"#,
                "write-deny denied permission_denied no Some(\"PERMISSION_DENIED\") true [permission_requested,permission_resolved]",
                r#"write-modify allowed {"file_path":"/w/b.txt","content":"y"} true false [permission_requested,permission_resolved]"#,
                "write-cancelled denied tool_cancelled Tool execution cancelled Some(\"TOOL_CANCELLED\") false []",
            ]
        );
    }
}
