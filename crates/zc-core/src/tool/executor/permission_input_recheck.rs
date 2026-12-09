//! Port of `apps/zcode-cli/packages/core/src/tool/executor/permission-input-recheck.ts` (84
//! lines): after a PermissionRequest hook changed the input, the permission decision is taken
//! again on the changed input with the same context as the first decision.
//!
//! Differences: the object parameter is [`RecheckPermissionHookModifiedInput`]; the context's
//! `workingDirectory` / `workspaceRoot` are the `Option` fields of
//! `ToolRuntimePermissionCapabilityContext` (empty text when absent); the port's
//! `resolve_runtime_permission_capability` takes the runtime capability, so the entry's
//! `resolve_permission_capability` is called here first (the original calls it inside);
//! the memory-file helpers return `Result`, so the recheck does too.

use serde_json::Value;
use zc_contracts::interfaces::permission_port::PermissionRuleset;
use zc_contracts::interfaces::session_port::CollaborationMode;

use crate::permission::service::{PermissionBehavior, PermissionContext, PermissionDecisionResult};
use crate::tool::executor::memory_file_permission::{
    MemoryFilePermissionInput, MemoryFileTargetInput, apply_memory_file_permission,
    targets_memory_file,
};
use crate::tool::executor::permission_capability::resolve_runtime_permission_capability;
use crate::tool::executor::types::ToolExecutorDeps;
use crate::tool::types::{
    ExecutableToolCall, ToolEntry, ToolError, ToolRuntimePermissionCapabilityContext,
};

/// `PermissionHookInputRecheckResult`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PermissionHookInputRecheckResult {
    /// `permissionDecision`
    pub permission_decision: Option<PermissionDecisionResult>,
}

/// The input of [`recheck_permission_hook_modified_input`].
#[derive(Clone, Copy)]
pub struct RecheckPermissionHookModifiedInput<'a> {
    /// `deps`
    pub deps: &'a ToolExecutorDeps,
    /// `entry`
    pub entry: &'a ToolEntry,
    /// `mode`
    pub mode: CollaborationMode,
    /// `modifiedInput`
    pub modified_input: &'a Value,
    /// `projectRules`
    pub project_rules: Option<&'a PermissionRuleset>,
    /// `toolCall`
    pub tool_call: &'a ExecutableToolCall,
    /// The same context as the first decision (mode, bashShellSelection, cwd snapshot), built
    /// by the executor and passed through.
    pub context: &'a ToolRuntimePermissionCapabilityContext,
}

/// `recheckPermissionHookModifiedInput(input)`.
pub fn recheck_permission_hook_modified_input(
    input: RecheckPermissionHookModifiedInput<'_>,
) -> Result<PermissionHookInputRecheckResult, ToolError> {
    // Root cause (2026-09-17 review): a reduced context with only runtimeScope/cwd used to be
    // rebuilt here, dropping mode and bashShellSelection; once guarded reused the recheck path,
    // the matcher silently failed. The context has exactly one place where it is built.
    let runtime_permission_context = input.context;
    let working_directory = runtime_permission_context
        .working_directory
        .clone()
        .unwrap_or_default();
    let workspace_root = runtime_permission_context
        .workspace_root
        .clone()
        .unwrap_or_default();
    let session_mode_port = input.deps.session_mode_port.as_ref();
    let permission_context = PermissionContext {
        input: input.modified_input.clone(),
        mode: input.mode,
        pre_plan_mode: session_mode_port.and_then(|port| port.get_pre_plan_mode()),
        plan_enabled: session_mode_port.and_then(|port| port.is_plan_enabled()),
        risk_level: input.entry.metadata.risk_level,
        tool_name: input.tool_call.name.clone(),
        // Same source as the first decision: after a hook changed the input, the draft
        // exemption is still checked against the same working directory.
        working_directory: Some(working_directory.clone()),
    };
    let rule_policy = input
        .entry
        .resolve_permission_rule_policy
        .as_ref()
        .and_then(|resolve| resolve(input.modified_input, Some(runtime_permission_context)));
    let runtime_capability = input
        .entry
        .resolve_permission_capability
        .as_ref()
        .and_then(|resolve| resolve(input.modified_input, Some(runtime_permission_context)));
    let decision = input.deps.permission_service.check_permission(
        &permission_context,
        Some(&resolve_runtime_permission_capability(
            input.entry,
            runtime_capability.as_ref(),
        )),
        input.project_rules,
        rule_policy.as_deref(),
    );
    let memory_root = input.deps.get_memory_root.as_ref().and_then(|get| get());
    let target = MemoryFileTargetInput {
        execution_input: input.modified_input,
        memory_root: memory_root.as_deref(),
        tool_name: &input.tool_call.name,
        working_directory: &working_directory,
        workspace_root: &workspace_root,
    };
    let decision = apply_memory_file_permission(MemoryFilePermissionInput {
        target,
        decision: &decision,
    })?;

    if decision.decision == PermissionBehavior::Deny {
        return Ok(PermissionHookInputRecheckResult {
            permission_decision: Some(decision),
        });
    }
    if decision.decision != PermissionBehavior::Ask
        || (decision.rule_id != "rule.project.ask" && !targets_memory_file(target)?)
    {
        return Ok(PermissionHookInputRecheckResult::default());
    }

    // Only the policy facts the old mode must keep are returned; registering, publishing and
    // settling the request are all the executor's.
    Ok(PermissionHookInputRecheckResult {
        permission_decision: Some(decision),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::tool::executor::permission_rules_persistence::tests::bare_deps;
    use crate::tool::handlers::glob::glob_tool_entry;

    // Every expected value was printed by the original (lanes/t7/recheck_probe.ts).
    #[test]
    fn rechecks_the_modified_input_like_the_original() {
        let deps = bare_deps();
        let entry = glob_tool_entry();
        let input = json!({ "pattern": "*.rs" });
        let call = ExecutableToolCall {
            model_call_wrapper: None,
            id: "c1".to_string(),
            name: "glob".to_string(),
            input: input.clone(),
        };
        let context = ToolRuntimePermissionCapabilityContext {
            working_directory: Some("/ws".to_string()),
            workspace_root: Some("/ws".to_string()),
            ..Default::default()
        };
        let cases = [
            ("build", Value::Null, "{}"),
            ("plan", Value::Null, "{}"),
            (
                "build",
                json!({ "ask": [{ "toolName": "glob" }] }),
                r#"{"permissionDecision":{"decision":"ask","allowed":false,"escalated":true,"mode":"build","reason":"Tool glob requires approval by project permission rules","riskLevel":"low","ruleId":"rule.project.ask","sideEffectScope":"none"}}"#,
            ),
            (
                "build",
                json!({ "deny": [{ "toolName": "glob" }] }),
                r#"{"permissionDecision":{"decision":"deny","allowed":false,"escalated":false,"mode":"build","reason":"Tool glob is denied by project permission rules","riskLevel":"low","ruleId":"rule.project.deny","sideEffectScope":"none"}}"#,
            ),
            ("build", json!({ "allow": [{ "toolName": "glob" }] }), "{}"),
        ];
        for (mode, rules, expected) in cases {
            let mode: CollaborationMode = serde_json::from_value(json!(mode)).expect("a mode");
            let rules: Option<PermissionRuleset> =
                serde_json::from_value(rules).expect("a ruleset");
            let result =
                recheck_permission_hook_modified_input(RecheckPermissionHookModifiedInput {
                    deps: &deps,
                    entry: &entry,
                    mode,
                    modified_input: &input,
                    project_rules: rules.as_ref(),
                    tool_call: &call,
                    context: &context,
                })
                .expect("no memory path error");
            let printed = match result.permission_decision {
                Some(decision) => json!({ "permissionDecision": decision }).to_string(),
                None => "{}".to_string(),
            };
            assert_eq!(printed, expected);
        }
    }
}
