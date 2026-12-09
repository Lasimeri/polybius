//! Port of `apps/zcode-cli/packages/core/src/tool/executor/hook-flow.ts` (239 lines): the
//! executor's PreToolUse, PermissionRequest, PostToolUse and PostToolUseFailure hook runs, the
//! PreToolUse fold into a permission decision and the additional-context text.
//!
//! Differences: `signal?: AbortSignal` is `cancel: &CancelToken` (the run options carry a clone);
//! `new Date().toISOString()` is the system clock's wall time through `zc_json::date::to_iso`;
//! the failure hook's `error: unknown` is `&(dyn Error + 'static)`: `isCoreError` is a downcast to
//! `CoreError` (its `type` text is `CoreErrorType::as_str`), any other error's `name` is
//! `"Error"`. `runPermissionRequestHooks`'s answer is the contracts `PermissionBrokerResult`
//! with the fields the original leaves out as `None`.

use std::error::Error;

use serde_json::Value;
use zc_contracts::errors::index::{CoreError, CoreErrorType};
use zc_contracts::events::session_events::PermissionDecision;
use zc_contracts::hooks::index::{
    BaseHookInput, HookInput, HookPermissionDecision, HookToolError, PermissionRequestHookDecision,
};
use zc_contracts::interfaces::permission_port::PermissionBrokerResult;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{CancelToken, Clock, SystemClock};

use crate::hooks::types::{HookRunOptions, HookRunResult};
use crate::permission::service::{PermissionBehavior, PermissionDecisionResult};
use crate::runtime::types::RuntimeError;
use crate::tool::compat::hook_matcher_tool_names_for_tool;
use crate::tool::executor::types::ToolExecutorDeps;
use crate::tool::executor::utils::preview_hook_value;
use crate::tool::types::{ExecutableToolCall, ToolEntry};

/// `new Date().toISOString()`.
fn now_iso() -> String {
    zc_json::date::to_iso(SystemClock::new().wall_ms())
}

/// The common part of every tool hook input.
fn base_input(
    deps: &ToolExecutorDeps,
    mode: CollaborationMode,
    trace_context: &TraceContext,
) -> BaseHookInput {
    BaseHookInput {
        agent_name: None,
        cwd: (deps.get_working_directory)(),
        mode,
        session_id: deps.session_id.clone(),
        timestamp: now_iso(),
        trace_id: trace_context.trace_id.clone(),
        turn_id: trace_context
            .turn_id
            .clone()
            .or_else(|| deps.turn_id.clone()),
    }
}

/// The `{ matchValue, matchValues, signal }` options of every tool hook run.
fn run_options(tool_call: &ExecutableToolCall, cancel: &CancelToken) -> HookRunOptions {
    HookRunOptions {
        match_value: Some(tool_call.name.clone()),
        match_values: Some(hook_matcher_tool_names_for_tool(&tool_call.name)),
        signal: Some(cancel.clone()),
    }
}

/// `{ additionalContexts: [] }`.
fn empty_result() -> HookRunResult {
    HookRunResult::default()
}

/// A broker answer with only `decision` and `reason` (and what the caller sets after).
fn broker_result(decision: PermissionDecision, reason: &str) -> PermissionBrokerResult {
    PermissionBrokerResult {
        decision,
        reason: Some(reason.to_string()),
        preserve_reason_formatting: None,
        reason_source: None,
        modified_input: None,
        permission_updates: None,
        session_permission_updates: None,
        input_adjustments: None,
        resolved_at: None,
    }
}

/// `runPreToolUseHooks(deps, toolCall, input, entry, mode, traceContext, signal?)`.
pub fn run_pre_tool_use_hooks(
    deps: &ToolExecutorDeps,
    tool_call: &ExecutableToolCall,
    input: &Value,
    entry: &ToolEntry,
    mode: CollaborationMode,
    trace_context: &TraceContext,
    cancel: &CancelToken,
) -> Result<HookRunResult, RuntimeError> {
    let Some(hook_runner) = deps.hook_runner.as_ref() else {
        return Ok(empty_result());
    };
    hook_runner.run(
        &HookInput::PreToolUse {
            base: base_input(deps, mode, trace_context),
            risk_level: entry.metadata.risk_level,
            side_effect_scope: Some(entry.metadata.side_effect_scope),
            tool_call_id: tool_call.id.clone(),
            tool_input: input.clone(),
            tool_name: tool_call.name.clone(),
        },
        Some(run_options(tool_call, cancel)),
    )
}

/// The eight positional arguments of `runPermissionRequestHooks`.
#[derive(Clone, Copy)]
pub struct RunPermissionRequestHooksInput<'a> {
    /// `deps`
    pub deps: &'a ToolExecutorDeps,
    /// `toolCall`
    pub tool_call: &'a ExecutableToolCall,
    /// `input`
    pub input: &'a Value,
    /// `requestId`
    pub request_id: &'a str,
    /// `permissionDecision`
    pub permission_decision: &'a PermissionDecisionResult,
    /// `mode`
    pub mode: CollaborationMode,
    /// `traceContext`
    pub trace_context: &'a TraceContext,
    /// `signal`
    pub cancel: &'a CancelToken,
}

/// `runPermissionRequestHooks(deps, toolCall, input, requestId, permissionDecision, mode,
/// traceContext, signal?)`.
pub fn run_permission_request_hooks(
    args: RunPermissionRequestHooksInput<'_>,
) -> Result<Option<PermissionBrokerResult>, RuntimeError> {
    let RunPermissionRequestHooksInput {
        deps,
        tool_call,
        input,
        request_id,
        permission_decision,
        mode,
        trace_context,
        cancel,
    } = args;
    let Some(hook_runner) = deps.hook_runner.as_ref() else {
        return Ok(None);
    };
    let hook_result = hook_runner.run(
        &HookInput::PermissionRequest {
            base: base_input(deps, mode, trace_context),
            permission_suggestions: None,
            reason: permission_decision
                .reason
                .clone()
                .unwrap_or_else(|| format!("Tool {} requires approval", tool_call.name)),
            request_id: request_id.to_string(),
            risk_level: permission_decision.risk_level,
            side_effect_scope: permission_decision.side_effect_scope,
            tool_call_id: tool_call.id.clone(),
            tool_input: input.clone(),
            tool_name: tool_call.name.clone(),
        },
        Some(run_options(tool_call, cancel)),
    )?;
    let denied_reason = || {
        hook_result
            .stop_reason
            .clone()
            .unwrap_or_else(|| "Denied by PermissionRequest hook".to_string())
    };
    if hook_result.prevent_continuation == Some(true) {
        return Ok(Some(broker_result(
            PermissionDecision::Deny,
            &denied_reason(),
        )));
    }
    let Some(decision) = hook_result.permission_request_result.as_ref() else {
        if hook_result.permission_behavior == Some(HookPermissionDecision::Deny) {
            return Ok(Some(broker_result(
                PermissionDecision::Deny,
                &denied_reason(),
            )));
        }
        return Ok(
            (hook_result.permission_behavior == Some(HookPermissionDecision::Allow)).then(|| {
                broker_result(
                    PermissionDecision::Allow,
                    "Allowed by PermissionRequest hook",
                )
            }),
        );
    };
    match decision {
        PermissionRequestHookDecision::Deny { message, .. } => Ok(Some(broker_result(
            PermissionDecision::Deny,
            message
                .as_deref()
                .unwrap_or("Denied by PermissionRequest hook"),
        ))),
        PermissionRequestHookDecision::Allow {
            permission_updates,
            updated_permissions,
            updated_input,
        } => {
            let permission_updates = permission_updates
                .clone()
                .or_else(|| updated_permissions.clone());
            Ok(Some(match updated_input {
                None => PermissionBrokerResult {
                    permission_updates,
                    ..broker_result(
                        PermissionDecision::Allow,
                        "Allowed by PermissionRequest hook",
                    )
                },
                Some(updated_input) => PermissionBrokerResult {
                    modified_input: Some(updated_input.clone()),
                    permission_updates,
                    ..broker_result(
                        PermissionDecision::Modify,
                        "Allowed with modified input by PermissionRequest hook",
                    )
                },
            }))
        }
    }
}

/// `runPostToolUseHooks(deps, toolCall, input, output, artifactPath, traceContext, signal?)`.
pub fn run_post_tool_use_hooks(
    deps: &ToolExecutorDeps,
    tool_call: &ExecutableToolCall,
    input: &Value,
    output: &Value,
    artifact_path: Option<&str>,
    trace_context: &TraceContext,
    cancel: &CancelToken,
) -> Result<HookRunResult, RuntimeError> {
    let Some(hook_runner) = deps.hook_runner.as_ref() else {
        return Ok(empty_result());
    };
    hook_runner.run(
        &HookInput::PostToolUse {
            base: base_input(deps, (deps.get_mode)(), trace_context),
            artifact_refs: artifact_path
                .filter(|path| !path.is_empty())
                .map(|path| vec![path.to_string()]),
            tool_call_id: tool_call.id.clone(),
            tool_input: input.clone(),
            tool_name: tool_call.name.clone(),
            tool_response: output.clone(),
            tool_result_preview: preview_hook_value(output),
        },
        Some(run_options(tool_call, cancel)),
    )
}

/// `runPostToolUseFailureHooks(deps, toolCall, input, error, traceContext, signal?)`.
pub fn run_post_tool_use_failure_hooks(
    deps: &ToolExecutorDeps,
    tool_call: &ExecutableToolCall,
    input: &Value,
    error: &(dyn Error + 'static),
    trace_context: &TraceContext,
    cancel: &CancelToken,
) -> Result<HookRunResult, RuntimeError> {
    let Some(hook_runner) = deps.hook_runner.as_ref() else {
        return Ok(empty_result());
    };
    let core = error.downcast_ref::<CoreError>();
    hook_runner.run(
        &HookInput::PostToolUseFailure {
            base: base_input(deps, (deps.get_mode)(), trace_context),
            error: HookToolError {
                message: match core {
                    Some(core) => core.message.clone(),
                    None => error.to_string(),
                },
                type_: match core {
                    Some(core) => core.type_.as_str().to_string(),
                    None => "Error".to_string(),
                },
            },
            is_interrupt: Some(core.is_some_and(|core| core.type_ == CoreErrorType::ToolCancelled)),
            tool_call_id: tool_call.id.clone(),
            tool_input: input.clone(),
            tool_name: tool_call.name.clone(),
        },
        Some(run_options(tool_call, cancel)),
    )
}

/// `applyPreToolPermissionDecision(permissionDecision, hookResult, mode)`.
pub fn apply_pre_tool_permission_decision(
    permission_decision: &PermissionDecisionResult,
    hook_result: &HookRunResult,
    mode: CollaborationMode,
) -> PermissionDecisionResult {
    if permission_decision.decision == PermissionBehavior::Deny {
        return permission_decision.clone();
    }
    // A confirmation declared by alwaysAsk (e.g. the workflow run confirmation) must not be
    // silently erased by a PreToolUse hook's blanket allow: that would open a silent back
    // door to "ask in every mode". Automation still has the proper exit: a PermissionRequest
    // hook can answer this prompt (see run_permission_request_hooks).
    if hook_result.permission_behavior == Some(HookPermissionDecision::Allow)
        && permission_decision.decision == PermissionBehavior::Ask
        && permission_decision.always_ask != Some(true)
    {
        return PermissionDecisionResult {
            allowed: true,
            decision: PermissionBehavior::Allow,
            escalated: false,
            mode,
            reason: Some(
                hook_result
                    .hook_permission_decision_reason
                    .clone()
                    .unwrap_or_else(|| "Tool was allowed by PreToolUse hook".to_string()),
            ),
            rule_id: "hook.PreToolUse.allow".to_string(),
            ..permission_decision.clone()
        };
    }
    if hook_result.permission_behavior == Some(HookPermissionDecision::Ask)
        && permission_decision.decision == PermissionBehavior::Allow
    {
        return PermissionDecisionResult {
            allowed: false,
            decision: PermissionBehavior::Ask,
            escalated: true,
            mode,
            reason: Some(
                hook_result
                    .hook_permission_decision_reason
                    .clone()
                    .unwrap_or_else(|| "Tool requires approval by PreToolUse hook".to_string()),
            ),
            rule_id: "hook.PreToolUse.ask".to_string(),
            ..permission_decision.clone()
        };
    }
    permission_decision.clone()
}

/// `formatHookAdditionalContexts(additionalContexts)`.
pub fn format_hook_additional_contexts(additional_contexts: &[String]) -> String {
    std::iter::once("[Hook additional context]".to_string())
        .chain(
            additional_contexts
                .iter()
                .enumerate()
                .map(|(index, context)| format!("#{}\n{context}", index + 1)),
        )
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::*;
    use crate::hooks::types::HookRunner;
    use crate::tool::executor::permission_rules_persistence::tests::bare_deps;
    use crate::tool::handlers::glob::glob_tool_entry;

    /// Answers every run with `result` and records the input (timestamp masked) and options.
    struct FakeRunner {
        result: HookRunResult,
        seen: Mutex<Vec<Value>>,
    }

    impl HookRunner for FakeRunner {
        fn run(
            &self,
            input: &HookInput,
            options: Option<HookRunOptions>,
        ) -> Result<HookRunResult, RuntimeError> {
            let mut input = serde_json::to_value(input).expect("a hook input serializes");
            input["timestamp"] = json!("T");
            let options = options.expect("tool hooks pass options");
            self.seen
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(json!([
                    input,
                    { "matchValue": options.match_value, "matchValues": options.match_values }
                ]));
            Ok(self.result.clone())
        }
    }

    fn deps(result: Value) -> (ToolExecutorDeps, Arc<FakeRunner>) {
        let runner = Arc::new(FakeRunner {
            result: hook_result(result),
            seen: Mutex::new(Vec::new()),
        });
        let mut deps = bare_deps();
        deps.hook_runner = Some(runner.clone());
        deps.get_working_directory = Arc::new(|| "/w".to_string());
        deps.turn_id = Some("t0".to_string());
        (deps, runner)
    }

    fn hook_result(value: Value) -> HookRunResult {
        let get = |key: &str| value.get(key).cloned();
        HookRunResult {
            additional_contexts: Vec::new(),
            block_requested: None,
            hook_permission_decision_reason: get("hookPermissionDecisionReason")
                .map(|v| v.as_str().expect("a reason").to_string()),
            permission_behavior: get("permissionBehavior")
                .map(|v| serde_json::from_value(v).expect("a behavior")),
            permission_request_result: get("permissionRequestResult")
                .map(|v| serde_json::from_value(v).expect("a decision")),
            prevent_continuation: get("preventContinuation").and_then(|v| v.as_bool()),
            stop_should_continue: None,
            stop_reason: get("stopReason").map(|v| v.as_str().expect("a reason").to_string()),
            updated_input: None,
        }
    }

    fn decision(value: Value) -> PermissionDecisionResult {
        serde_json::from_value(value).expect("a permission decision")
    }

    fn base_decision(d: &str) -> Value {
        json!({
            "allowed": d == "allow", "decision": d, "escalated": d == "ask", "mode": "build",
            "reason": "r", "riskLevel": "medium", "ruleId": "x",
        })
    }

    fn with(mut value: Value, extra: Value) -> Value {
        for (key, field) in extra.as_object().expect("an object") {
            if field.is_null() {
                value.as_object_mut().expect("an object").remove(key);
            } else {
                value[key] = field.clone();
            }
        }
        value
    }

    fn call() -> ExecutableToolCall {
        ExecutableToolCall {
            model_call_wrapper: None,
            id: "c1".to_string(),
            name: "Bash".to_string(),
            input: json!({}),
        }
    }

    fn trace(turn_id: Option<&str>) -> TraceContext {
        let mut value = json!({ "traceId": "tr", "spanId": "sp" });
        if let Some(turn_id) = turn_id {
            value["turnId"] = json!(turn_id);
        }
        serde_json::from_value(value).expect("a trace context")
    }

    // Every expected value was printed by the original (lanes/t7/hook_flow_probe.ts).
    #[test]
    fn folds_pre_tool_hooks_and_formats_contexts_like_the_original() {
        let cases = [
            (
                base_decision("deny"),
                json!({ "permissionBehavior": "allow" }),
                json!({"allowed":false,"decision":"deny","escalated":false,"mode":"build","reason":"r","riskLevel":"medium","ruleId":"x"}),
            ),
            (
                base_decision("ask"),
                json!({ "permissionBehavior": "allow" }),
                json!({"allowed":true,"decision":"allow","escalated":false,"mode":"plan","reason":"Tool was allowed by PreToolUse hook","riskLevel":"medium","ruleId":"hook.PreToolUse.allow"}),
            ),
            (
                base_decision("ask"),
                json!({ "permissionBehavior": "allow", "hookPermissionDecisionReason": "because" }),
                json!({"allowed":true,"decision":"allow","escalated":false,"mode":"plan","reason":"because","riskLevel":"medium","ruleId":"hook.PreToolUse.allow"}),
            ),
            (
                with(base_decision("ask"), json!({ "alwaysAsk": true })),
                json!({ "permissionBehavior": "allow" }),
                json!({"allowed":false,"decision":"ask","escalated":true,"mode":"build","reason":"r","riskLevel":"medium","ruleId":"x","alwaysAsk":true}),
            ),
            (
                base_decision("allow"),
                json!({ "permissionBehavior": "ask" }),
                json!({"allowed":false,"decision":"ask","escalated":true,"mode":"plan","reason":"Tool requires approval by PreToolUse hook","riskLevel":"medium","ruleId":"hook.PreToolUse.ask"}),
            ),
            (
                base_decision("allow"),
                json!({}),
                json!({"allowed":true,"decision":"allow","escalated":false,"mode":"build","reason":"r","riskLevel":"medium","ruleId":"x"}),
            ),
        ];
        for (permission_decision, hook, expected) in cases {
            let folded = apply_pre_tool_permission_decision(
                &decision(permission_decision),
                &hook_result(hook),
                CollaborationMode::Plan,
            );
            assert_eq!(serde_json::to_value(&folded).expect("serializes"), expected);
        }
        assert_eq!(
            format_hook_additional_contexts(&["a".to_string(), "b\nc".to_string()]),
            "[Hook additional context]\n#1\na\n#2\nb\nc"
        );
        assert_eq!(
            format_hook_additional_contexts(&[]),
            "[Hook additional context]"
        );
    }

    #[test]
    fn maps_permission_request_hooks_like_the_original() {
        let cases = [
            (json!({}), Value::Null),
            (
                json!({ "preventContinuation": true, "stopReason": "stop" }),
                json!({"decision":"deny","reason":"stop"}),
            ),
            (
                json!({ "preventContinuation": true }),
                json!({"decision":"deny","reason":"Denied by PermissionRequest hook"}),
            ),
            (
                json!({ "permissionBehavior": "deny" }),
                json!({"decision":"deny","reason":"Denied by PermissionRequest hook"}),
            ),
            (
                json!({ "permissionBehavior": "allow" }),
                json!({"decision":"allow","reason":"Allowed by PermissionRequest hook"}),
            ),
            (json!({ "permissionBehavior": "ask" }), Value::Null),
            (
                json!({ "permissionRequestResult": { "behavior": "deny", "message": "no" } }),
                json!({"decision":"deny","reason":"no"}),
            ),
            (
                json!({ "permissionRequestResult": { "behavior": "deny" } }),
                json!({"decision":"deny","reason":"Denied by PermissionRequest hook"}),
            ),
            (
                json!({ "permissionRequestResult": { "behavior": "allow", "updatedPermissions": [{ "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "Bash" }] }] } }),
                json!({"decision":"allow","permissionUpdates":[{"type":"addRules","behavior":"allow","rules":[{"toolName":"Bash"}]}],"reason":"Allowed by PermissionRequest hook"}),
            ),
            (
                json!({ "permissionRequestResult": { "behavior": "allow", "updatedInput": { "a": 1 } } }),
                json!({"decision":"modify","modifiedInput":{"a":1},"reason":"Allowed with modified input by PermissionRequest hook"}),
            ),
        ];
        let permission_decision = decision(with(
            base_decision("ask"),
            json!({ "reason": null, "sideEffectScope": "workspace" }),
        ));
        let cancel = CancelToken::new();
        let mut first_seen = None;
        for (result, expected) in cases {
            let (deps, runner) = deps(result);
            let answer = run_permission_request_hooks(RunPermissionRequestHooksInput {
                deps: &deps,
                tool_call: &call(),
                input: &json!({ "x": 1 }),
                request_id: "req1",
                permission_decision: &permission_decision,
                mode: CollaborationMode::Plan,
                trace_context: &trace(None),
                cancel: &cancel,
            })
            .expect("the fake runner answers");
            assert_eq!(serde_json::to_value(&answer).expect("serializes"), expected);
            first_seen.get_or_insert_with(|| runner.seen.lock().expect("unpoisoned")[0].clone());
        }
        assert_eq!(
            first_seen.expect("one run"),
            json!([{"cwd":"/w","hookEventName":"PermissionRequest","mode":"plan","reason":"Tool Bash requires approval","requestId":"req1","riskLevel":"medium","sessionId":"s","sideEffectScope":"workspace","timestamp":"T","toolCallId":"c1","toolInput":{"x":1},"toolName":"Bash","traceId":"tr","turnId":"t0"},{"matchValue":"Bash","matchValues":["Bash"]}])
        );
        let mut no_runner = bare_deps();
        no_runner.hook_runner = None;
        let answer = run_permission_request_hooks(RunPermissionRequestHooksInput {
            deps: &no_runner,
            tool_call: &call(),
            input: &json!({}),
            request_id: "r",
            permission_decision: &permission_decision,
            mode: CollaborationMode::Plan,
            trace_context: &trace(None),
            cancel: &cancel,
        })
        .expect("no runner answers");
        assert_eq!(answer, None);
    }

    #[test]
    fn builds_tool_hook_inputs_like_the_original() {
        let cancel = CancelToken::new();
        let (deps, runner) = deps(json!({}));
        let mut entry = glob_tool_entry();
        entry.metadata.risk_level = serde_json::from_value(json!("high")).expect("a risk");
        entry.metadata.side_effect_scope = serde_json::from_value(json!("none")).expect("a scope");
        let input = json!({ "x": 1 });
        run_pre_tool_use_hooks(
            &deps,
            &call(),
            &input,
            &entry,
            CollaborationMode::Plan,
            &trace(Some("t9")),
            &cancel,
        )
        .expect("pre");
        run_post_tool_use_hooks(
            &deps,
            &call(),
            &input,
            &json!({ "out": "o" }),
            Some("/a/p"),
            &trace(None),
            &cancel,
        )
        .expect("post");
        let cancelled = zc_contracts::errors::index::create_core_error(
            CoreErrorType::ToolCancelled,
            "cancelled",
            None,
        );
        run_post_tool_use_failure_hooks(&deps, &call(), &input, &cancelled, &trace(None), &cancel)
            .expect("failure core");
        let plain = std::io::Error::other("plain");
        run_post_tool_use_failure_hooks(&deps, &call(), &input, &plain, &trace(None), &cancel)
            .expect("failure plain");
        let seen = runner.seen.lock().expect("unpoisoned").clone();
        let expected = [
            json!([{"cwd":"/w","hookEventName":"PreToolUse","mode":"plan","riskLevel":"high","sessionId":"s","sideEffectScope":"none","timestamp":"T","toolCallId":"c1","toolInput":{"x":1},"toolName":"Bash","traceId":"tr","turnId":"t9"},{"matchValue":"Bash","matchValues":["Bash"]}]),
            json!([{"artifactRefs":["/a/p"],"cwd":"/w","hookEventName":"PostToolUse","mode":"build","sessionId":"s","timestamp":"T","toolCallId":"c1","toolInput":{"x":1},"toolName":"Bash","toolResponse":{"out":"o"},"toolResultPreview":"{\"out\":\"o\"}","traceId":"tr","turnId":"t0"},{"matchValue":"Bash","matchValues":["Bash"]}]),
            json!([{"cwd":"/w","error":{"message":"cancelled","type":"tool_cancelled"},"hookEventName":"PostToolUseFailure","isInterrupt":true,"mode":"build","sessionId":"s","timestamp":"T","toolCallId":"c1","toolInput":{"x":1},"toolName":"Bash","traceId":"tr","turnId":"t0"},{"matchValue":"Bash","matchValues":["Bash"]}]),
            json!([{"cwd":"/w","error":{"message":"plain","type":"Error"},"hookEventName":"PostToolUseFailure","isInterrupt":false,"mode":"build","sessionId":"s","timestamp":"T","toolCallId":"c1","toolInput":{"x":1},"toolName":"Bash","traceId":"tr","turnId":"t0"},{"matchValue":"Bash","matchValues":["Bash"]}]),
        ];
        assert_eq!(seen, expected);
        let mut no_runner = bare_deps();
        no_runner.hook_runner = None;
        let result = run_pre_tool_use_hooks(
            &no_runner,
            &call(),
            &json!({}),
            &entry,
            CollaborationMode::Plan,
            &trace(None),
            &cancel,
        )
        .expect("no runner");
        assert_eq!(result, HookRunResult::default());
    }
}
