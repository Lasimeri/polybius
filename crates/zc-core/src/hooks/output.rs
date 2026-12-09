//! Port of `apps/zcode-cli/packages/core/src/hooks/output.ts` (160 lines): a hook's JSON output
//! read into a run result, the merge of run results and the matcher rules.
//!
//! Differences: `output: HookJSONOutput | void` is an `Option`; the thrown core error of a wrong
//! event name is the `Err` (boxed, as the other callers of `CoreError` in this crate); JavaScript
//! truthiness of strings (`if (output.reason)`) is "present and not empty"; the matcher's
//! `new RegExp(matcher)` is a `zc_regex::JsRegex` without flags, an invalid one matching nothing.

use serde_json::{Map, Value};
use zc_contracts::errors::{CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::hooks::{
    HookDecision, HookEventName, HookJsonOutput, HookPermissionDecision, HookSpecificOutput,
};
use zc_regex::JsRegex;

use super::types::HookRunResult;

fn present(value: &Option<String>) -> Option<&String> {
    value.as_ref().filter(|value| !value.is_empty())
}

/// `processHookOutput(expectedEvent, output)`.
pub fn process_hook_output(
    expected_event: HookEventName,
    output: Option<&HookJsonOutput>,
) -> Result<HookRunResult, Box<CoreError>> {
    let mut result = HookRunResult::default();
    let Some(output) = output else {
        return Ok(result);
    };

    if output.continue_ == Some(false) && expected_event != HookEventName::Stop {
        result.block_requested = Some(true);
        result.stop_reason = output.stop_reason.clone().or(output.reason.clone());
        if should_prevent_continuation(expected_event) {
            result.prevent_continuation = Some(true);
        }
        if is_permission_event(expected_event) {
            result.permission_behavior = Some(HookPermissionDecision::Deny);
        }
    }
    if expected_event == HookEventName::Stop && output.continue_ == Some(true) {
        result.stop_should_continue = Some(true);
        result.stop_reason = output.stop_reason.clone().or(output.reason.clone());
    }
    if output.decision == Some(HookDecision::Approve) && is_permission_event(expected_event) {
        result.permission_behavior = Some(HookPermissionDecision::Allow);
    }
    if output.decision == Some(HookDecision::Block) {
        result.block_requested = Some(true);
        result.stop_reason = output
            .stop_reason
            .clone()
            .or(output.reason.clone())
            .or(output.system_message.clone());
        if is_permission_event(expected_event) {
            result.permission_behavior = Some(HookPermissionDecision::Deny);
        }
        if should_prevent_continuation(expected_event) {
            result.prevent_continuation = Some(true);
        }
        if expected_event == HookEventName::Stop {
            result.stop_should_continue = Some(true);
            if let Some(system_message) = present(&output.system_message) {
                result.additional_contexts.push(system_message.clone());
            }
            if let Some(reason) = present(&output.reason) {
                result.additional_contexts.push(reason.clone());
            }
        }
    }
    if let Some(additional_context) = present(&output.additional_context) {
        result.additional_contexts.push(additional_context.clone());
    }
    if let Some(additional_context) = present(&output.additional_context_snake) {
        result.additional_contexts.push(additional_context.clone());
    }

    let Some(specific) = &output.hook_specific_output else {
        return Ok(result);
    };
    let hook_event_name = specific_event_name(specific);
    if hook_event_name != expected_event {
        let mut context = Map::new();
        context.insert(
            "expectedEvent".into(),
            serde_json::to_value(expected_event).unwrap_or(Value::Null),
        );
        context.insert(
            "hookEventName".into(),
            serde_json::to_value(hook_event_name).unwrap_or(Value::Null),
        );
        return Err(Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            "Hook returned wrong event name",
            Some(CreateCoreErrorOptions {
                context: Some(context),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    }

    apply_hook_specific_output(&mut result, specific);
    Ok(result)
}

/// `specific.hookEventName`.
fn specific_event_name(specific: &HookSpecificOutput) -> HookEventName {
    match specific {
        HookSpecificOutput::PreToolUse { .. } => HookEventName::PreToolUse,
        HookSpecificOutput::UserPromptSubmit { .. } => HookEventName::UserPromptSubmit,
        HookSpecificOutput::SessionStart { .. } => HookEventName::SessionStart,
        HookSpecificOutput::PostToolUse { .. } => HookEventName::PostToolUse,
        HookSpecificOutput::PostToolUseFailure { .. } => HookEventName::PostToolUseFailure,
        HookSpecificOutput::PermissionRequest { .. } => HookEventName::PermissionRequest,
        HookSpecificOutput::Stop { .. } => HookEventName::Stop,
    }
}

/// `mergeHookRunResult(target, next)`.
pub fn merge_hook_run_result(target: &mut HookRunResult, next: &HookRunResult) {
    target
        .additional_contexts
        .extend(next.additional_contexts.iter().cloned());
    if next.block_requested == Some(true) {
        target.block_requested = Some(true);
        target.stop_reason = next.stop_reason.clone().or(target.stop_reason.take());
    }
    if next.prevent_continuation == Some(true) {
        target.prevent_continuation = Some(true);
        target.stop_reason = next.stop_reason.clone();
    }
    if next.stop_should_continue.is_some() {
        target.stop_should_continue = next.stop_should_continue;
        target.stop_reason = next.stop_reason.clone().or(target.stop_reason.take());
    }
    if next.updated_input.is_some() {
        target.updated_input = next.updated_input.clone();
    }
    if next.permission_request_result.is_some() {
        target.permission_request_result = next.permission_request_result.clone();
    }
    if let Some(reason) = present(&next.hook_permission_decision_reason) {
        target.hook_permission_decision_reason = Some(reason.clone());
    }
    if let Some(permission_behavior) = next.permission_behavior {
        target.permission_behavior = Some(merge_permission_behavior(
            target.permission_behavior,
            permission_behavior,
        ));
    }
}

/// `matchesHookMatcher(matchValue, matcher)`: no matcher or `*` matches all; an identifier list
/// (`A|B`) matches exactly; anything else is a regular expression.
pub fn matches_hook_matcher(match_value: Option<&str>, matcher: Option<&str>) -> bool {
    let matcher = match matcher {
        None | Some("") | Some("*") => return true,
        Some(matcher) => matcher,
    };
    let Some(match_value) = match_value.filter(|value| !value.is_empty()) else {
        return false;
    };
    if matcher
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '|')
    {
        return matcher.split('|').any(|name| name == match_value);
    }
    match JsRegex::new(matcher, "") {
        Ok(expression) => expression.is_match(match_value),
        Err(_) => false,
    }
}

fn is_permission_event(event: HookEventName) -> bool {
    event == HookEventName::PreToolUse || event == HookEventName::PermissionRequest
}

fn apply_hook_specific_output(result: &mut HookRunResult, specific: &HookSpecificOutput) {
    match specific {
        HookSpecificOutput::PreToolUse {
            additional_context,
            permission_decision,
            permission_decision_reason,
            updated_input,
        } => {
            if let Some(permission_decision) = permission_decision {
                result.permission_behavior = Some(*permission_decision);
                result.hook_permission_decision_reason = permission_decision_reason.clone();
            }
            if let Some(updated_input) = updated_input {
                result.updated_input = Some(updated_input.clone());
            }
            if let Some(additional_context) = present(additional_context) {
                result.additional_contexts.push(additional_context.clone());
            }
        }
        HookSpecificOutput::PermissionRequest { decision } => {
            if let Some(decision) = decision {
                result.permission_request_result = Some(decision.clone());
            }
        }
        HookSpecificOutput::PostToolUse { additional_context }
        | HookSpecificOutput::PostToolUseFailure { additional_context }
        | HookSpecificOutput::UserPromptSubmit { additional_context }
        | HookSpecificOutput::SessionStart { additional_context }
        | HookSpecificOutput::Stop { additional_context } => {
            if let Some(additional_context) = present(additional_context) {
                result.additional_contexts.push(additional_context.clone());
            }
        }
    }
}

fn merge_permission_behavior(
    current: Option<HookPermissionDecision>,
    next: HookPermissionDecision,
) -> HookPermissionDecision {
    if current == Some(HookPermissionDecision::Deny) || next == HookPermissionDecision::Deny {
        return HookPermissionDecision::Deny;
    }
    if current == Some(HookPermissionDecision::Ask) || next == HookPermissionDecision::Ask {
        return HookPermissionDecision::Ask;
    }
    next
}

fn should_prevent_continuation(event: HookEventName) -> bool {
    event == HookEventName::PreToolUse
        || event == HookEventName::PermissionRequest
        || event == HookEventName::UserPromptSubmit
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// The result as the probe prints it (`JSON.stringify` drops absent fields).
    pub(crate) fn shown(result: &HookRunResult) -> Value {
        let mut map = Map::new();
        map.insert(
            "additionalContexts".into(),
            json!(result.additional_contexts),
        );
        let mut put = |key: &str, value: Option<Value>| {
            if let Some(value) = value {
                map.insert(key.into(), value);
            }
        };
        put("blockRequested", result.block_requested.map(Value::Bool));
        put(
            "hookPermissionDecisionReason",
            result
                .hook_permission_decision_reason
                .clone()
                .map(Value::String),
        );
        put(
            "permissionBehavior",
            result.permission_behavior.map(|behavior| json!(behavior)),
        );
        put(
            "permissionRequestResult",
            result
                .permission_request_result
                .as_ref()
                .map(|decision| json!(decision)),
        );
        put(
            "preventContinuation",
            result.prevent_continuation.map(Value::Bool),
        );
        put(
            "stopShouldContinue",
            result.stop_should_continue.map(Value::Bool),
        );
        put("stopReason", result.stop_reason.clone().map(Value::String));
        put("updatedInput", result.updated_input.clone());
        Value::Object(map)
    }

    #[test]
    fn uses_exact_pipe_wildcard_and_regex_matcher_rules() {
        // Ported from tests/hooks-seven-events.test.ts.
        assert!(matches_hook_matcher(Some("Write"), Some("Write")));
        assert!(!matches_hook_matcher(Some("WriteFile"), Some("Write")));
        assert!(matches_hook_matcher(Some("Edit"), Some("Write|Edit")));
        assert!(matches_hook_matcher(Some("anything"), Some("*")));
        assert!(matches_hook_matcher(
            Some("mcp__docs__read"),
            Some("^mcp__.*__read$")
        ));
        assert!(!matches_hook_matcher(Some("Write"), Some("[")));
    }

    #[test]
    fn processed_outputs_match_the_original() {
        // Pinned by lanes/t7/batch3_probe.ts ("# processHookOutput").
        use HookEventName::*;
        let cases = [
            (PreToolUse, None, json!({"additionalContexts":[]})),
            (
                PreToolUse,
                Some(json!({ "continue": false, "reason": "r1" })),
                json!({"additionalContexts":[],"blockRequested":true,"stopReason":"r1",
                    "preventContinuation":true,"permissionBehavior":"deny"}),
            ),
            (
                PostToolUse,
                Some(json!({ "continue": false, "stopReason": "s1", "reason": "r1" })),
                json!({"additionalContexts":[],"blockRequested":true,"stopReason":"s1"}),
            ),
            (
                Stop,
                Some(json!({ "continue": false, "reason": "r" })),
                json!({"additionalContexts":[]}),
            ),
            (
                Stop,
                Some(json!({ "continue": true, "reason": "again" })),
                json!({"additionalContexts":[],"stopShouldContinue":true,"stopReason":"again"}),
            ),
            (
                PreToolUse,
                Some(json!({ "decision": "approve" })),
                json!({"additionalContexts":[],"permissionBehavior":"allow"}),
            ),
            (
                PostToolUse,
                Some(json!({ "decision": "approve" })),
                json!({"additionalContexts":[]}),
            ),
            (
                PermissionRequest,
                Some(json!({ "decision": "block", "systemMessage": "sys" })),
                json!({"additionalContexts":[],"blockRequested":true,"stopReason":"sys",
                    "permissionBehavior":"deny","preventContinuation":true}),
            ),
            (
                Stop,
                Some(json!({ "decision": "block", "systemMessage": "sys", "reason": "why" })),
                json!({"additionalContexts":["sys","why"],"blockRequested":true,
                    "stopReason":"why","stopShouldContinue":true}),
            ),
            (
                UserPromptSubmit,
                Some(json!({ "decision": "block", "reason": "no" })),
                json!({"additionalContexts":[],"blockRequested":true,"stopReason":"no",
                    "preventContinuation":true}),
            ),
            (
                SessionStart,
                Some(json!({ "additionalContext": "a", "additional_context": "b",
                    "hookSpecificOutput": { "hookEventName": "SessionStart",
                    "additionalContext": "c" } })),
                json!({"additionalContexts":["a","b","c"]}),
            ),
            (
                PreToolUse,
                Some(
                    json!({ "hookSpecificOutput": { "hookEventName": "PreToolUse",
                    "permissionDecision": "ask", "permissionDecisionReason": "pr",
                    "updatedInput": { "x": 1 }, "additionalContext": "ctx" } }),
                ),
                json!({"additionalContexts":["ctx"],"permissionBehavior":"ask",
                    "hookPermissionDecisionReason":"pr","updatedInput":{"x":1}}),
            ),
            (
                PermissionRequest,
                Some(
                    json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest",
                    "decision": { "behavior": "deny", "message": "m" } } }),
                ),
                json!({"additionalContexts":[],
                    "permissionRequestResult":{"behavior":"deny","message":"m"}}),
            ),
        ];
        for (event, output, expected) in cases {
            let output: Option<HookJsonOutput> = output
                .map(|output| serde_json::from_value(output).expect("the probe output parses"));
            let result = process_hook_output(event, output.as_ref())
                .expect("the probe outputs are accepted");
            assert_eq!(shown(&result), expected);
        }

        let wrong: HookJsonOutput =
            serde_json::from_value(json!({ "hookSpecificOutput": { "hookEventName": "Stop" } }))
                .expect("the probe output parses");
        let error = process_hook_output(PreToolUse, Some(&wrong))
            .expect_err("a wrong event name is an error");
        assert_eq!(error.type_.as_str(), "tool_execution_failed");
        assert_eq!(error.message, "Hook returned wrong event name");
        assert_eq!(
            error.context.map(Value::Object),
            Some(json!({"expectedEvent":"PreToolUse","hookEventName":"Stop"}))
        );
        assert!(error.recoverable);
    }

    #[test]
    fn merged_results_match_the_original() {
        // Pinned by lanes/t7/batch3_probe.ts ("# mergeHookRunResult").
        let mut target = HookRunResult {
            additional_contexts: vec!["t".into()],
            stop_reason: Some("old".into()),
            permission_behavior: Some(HookPermissionDecision::Allow),
            ..HookRunResult::default()
        };
        merge_hook_run_result(
            &mut target,
            &HookRunResult {
                additional_contexts: vec!["n".into()],
                block_requested: Some(true),
                ..HookRunResult::default()
            },
        );
        assert_eq!(
            shown(&target),
            json!({"additionalContexts":["t","n"],"stopReason":"old",
                "permissionBehavior":"allow","blockRequested":true})
        );
        merge_hook_run_result(
            &mut target,
            &HookRunResult {
                prevent_continuation: Some(true),
                ..HookRunResult::default()
            },
        );
        assert_eq!(
            shown(&target),
            json!({"additionalContexts":["t","n"],"permissionBehavior":"allow",
                "blockRequested":true,"preventContinuation":true})
        );
        merge_hook_run_result(
            &mut target,
            &HookRunResult {
                stop_should_continue: Some(false),
                stop_reason: Some("stop".into()),
                updated_input: Some(json!({ "y": 2 })),
                permission_request_result: Some(
                    serde_json::from_value(json!({ "behavior": "allow" }))
                        .expect("an allow decision parses"),
                ),
                hook_permission_decision_reason: Some("why".into()),
                permission_behavior: Some(HookPermissionDecision::Ask),
                ..HookRunResult::default()
            },
        );
        let rest = json!({"additionalContexts":["t","n"],"stopReason":"stop",
            "permissionBehavior":"ask","blockRequested":true,"preventContinuation":true,
            "stopShouldContinue":false,"updatedInput":{"y":2},
            "permissionRequestResult":{"behavior":"allow"},"hookPermissionDecisionReason":"why"});
        assert_eq!(shown(&target), rest);
        let mut deny = rest.clone();
        deny["permissionBehavior"] = json!("deny");
        for behavior in [HookPermissionDecision::Deny, HookPermissionDecision::Allow] {
            merge_hook_run_result(
                &mut target,
                &HookRunResult {
                    permission_behavior: Some(behavior),
                    ..HookRunResult::default()
                },
            );
            assert_eq!(shown(&target), deny);
        }
    }
}
