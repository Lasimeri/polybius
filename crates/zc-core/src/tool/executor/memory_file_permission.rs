//! Port of `apps/zcode-cli/packages/core/src/tool/executor/memory-file-permission.ts` (86
//! lines): a Write or Edit of a Markdown file inside the memory root is allowed without asking,
//! unless an earlier decision must stand.
//!
//! Differences: the path resolvers of `memory/memory_file_path.rs` return
//! `Result<Option<String>, ToolError>` (the original throws), so `apply_memory_file_permission`
//! and `targets_memory_file` return `Result` and pass the error on; the object parameters are
//! input structs with borrowed fields.

use serde_json::Value;

use crate::memory::memory_file_path::{
    ResolveContainedMemoryFilePathInput, resolve_contained_memory_file_path,
    resolve_safe_memory_file_path,
};
use crate::permission::service::{PermissionBehavior, PermissionDecisionResult};
use crate::tool::types::ToolError;

/// `MemoryFileTargetInput`.
#[derive(Debug, Clone, Copy)]
pub struct MemoryFileTargetInput<'a> {
    /// `executionInput`
    pub execution_input: &'a Value,
    /// `memoryRoot`
    pub memory_root: Option<&'a str>,
    /// `toolName`
    pub tool_name: &'a str,
    /// `workingDirectory`
    pub working_directory: &'a str,
    /// `workspaceRoot`
    pub workspace_root: &'a str,
}

/// `MemoryFilePermissionInput` (`extends MemoryFileTargetInput`).
#[derive(Debug, Clone, Copy)]
pub struct MemoryFilePermissionInput<'a> {
    /// The target fields.
    pub target: MemoryFileTargetInput<'a>,
    /// `decision`
    pub decision: &'a PermissionDecisionResult,
}

/// `applyMemoryFilePermission(input)`.
pub fn apply_memory_file_permission(
    input: MemoryFilePermissionInput<'_>,
) -> Result<PermissionDecisionResult, ToolError> {
    let target = resolve_memory_file_target(input.target)?;
    let (Some(target), Some(memory_root)) = (target, input.target.memory_root) else {
        return Ok(input.decision.clone());
    };
    if memory_root.is_empty() {
        return Ok(input.decision.clone());
    }

    if !target.ends_with(".md")
        || resolve_safe_memory_file_path(ResolveContainedMemoryFilePathInput {
            file_path: &target,
            root_dir: memory_root,
            working_directory: input.target.working_directory,
            workspace_root: input.target.workspace_root,
        })?
        .is_none()
    {
        return Ok(input.decision.clone());
    }
    if preserves_existing_permission_decision(input.decision) {
        return Ok(input.decision.clone());
    }

    Ok(PermissionDecisionResult {
        allowed: true,
        decision: PermissionBehavior::Allow,
        escalated: false,
        reason: Some("Memory Markdown writes are allowed".to_string()),
        rule_id: "memory.file.markdown".to_string(),
        ..input.decision.clone()
    })
}

/// `targetsMemoryFile(input)`.
pub fn targets_memory_file(input: MemoryFileTargetInput<'_>) -> Result<bool, ToolError> {
    Ok(resolve_memory_file_target(input)?.is_some())
}

fn resolve_memory_file_target(
    input: MemoryFileTargetInput<'_>,
) -> Result<Option<String>, ToolError> {
    if input.tool_name != "Write" && input.tool_name != "Edit" {
        return Ok(None);
    }
    let Some(memory_root) = input.memory_root.filter(|root| !root.is_empty()) else {
        return Ok(None);
    };

    let Some(requested_path) = file_path_from_input(input.execution_input) else {
        return Ok(None);
    };
    resolve_contained_memory_file_path(ResolveContainedMemoryFilePathInput {
        file_path: requested_path,
        root_dir: memory_root,
        working_directory: input.working_directory,
        workspace_root: input.workspace_root,
    })
}

fn file_path_from_input(input: &Value) -> Option<&str> {
    let file_path = input.as_object()?.get("file_path")?.as_str()?;
    (!file_path.is_empty()).then_some(file_path)
}

fn preserves_existing_permission_decision(decision: &PermissionDecisionResult) -> bool {
    if decision.decision == PermissionBehavior::Deny {
        return decision.rule_id != "mode.plan.nonReadOnly";
    }
    // alwaysAsk is the tool's own "always ask"; it must not be let through here. No call
    // reaches this branch today (only Write/Edit hit a memory target, and neither declares
    // alwaysAsk), but once one of them does, without this check the mode-independent ask
    // would silently vanish for memory files, which is exactly what this flag prevents.
    if decision.always_ask == Some(true) {
        return true;
    }
    decision.decision == PermissionBehavior::Ask
        && (decision.rule_id == "rule.project.ask" || decision.rule_id == "hook.PreToolUse.ask")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn decision(value: Value) -> PermissionDecisionResult {
        serde_json::from_value(value).expect("a test decision parses")
    }

    fn base(decision: &str, rule_id: &str) -> Value {
        json!({"allowed":false,"decision":decision,"escalated":true,"mode":"build","reason":"r","riskLevel":"medium","ruleId":rule_id})
    }

    // Every expected value was printed by the original (lanes/t7/leaf_probe.ts).
    #[test]
    fn only_markdown_inside_the_memory_root_is_let_through() {
        let allowed = decision(
            json!({"allowed":true,"decision":"allow","escalated":false,"mode":"build","reason":"Memory Markdown writes are allowed","riskLevel":"medium","ruleId":"memory.file.markdown"}),
        );
        let ask = decision(base("ask", "mode.default.ask"));
        let cases: [(&str, Option<&str>, Value, bool, &PermissionDecisionResult); 6] = [
            (
                "Read",
                Some("/ws/mem"),
                json!({"file_path":"mem/a.md"}),
                false,
                &ask,
            ),
            ("Write", None, json!({"file_path":"mem/a.md"}), false, &ask),
            (
                "Write",
                Some("/ws/mem"),
                json!({"file_path":"src/a.md"}),
                false,
                &ask,
            ),
            (
                "Write",
                Some("/ws/mem"),
                json!({"file_path":"mem/a.md"}),
                true,
                &allowed,
            ),
            (
                "Edit",
                Some("/ws/mem"),
                json!({"file_path":"mem/a.txt"}),
                true,
                &ask,
            ),
            (
                "Edit",
                Some("/ws/mem"),
                json!({"file_path":""}),
                false,
                &ask,
            ),
        ];
        for (tool_name, memory_root, input, targets, expected) in cases {
            let target = MemoryFileTargetInput {
                execution_input: &input,
                memory_root,
                tool_name,
                working_directory: "/ws",
                workspace_root: "/ws",
            };
            assert_eq!(targets_memory_file(target).ok(), Some(targets), "{input}");
            let applied = apply_memory_file_permission(MemoryFilePermissionInput {
                target,
                decision: &ask,
            });
            assert_eq!(applied.ok().as_ref(), Some(expected), "{input}");
        }

        let input = json!({"file_path":"mem/a.md"});
        let target = MemoryFileTargetInput {
            execution_input: &input,
            memory_root: Some("/ws/mem"),
            tool_name: "Write",
            working_directory: "/ws",
            workspace_root: "/ws",
        };
        let mut always_ask = base("ask", "mode.default.ask");
        always_ask["alwaysAsk"] = json!(true);
        let kept = [
            base("deny", "rule.project.deny"),
            base("ask", "rule.project.ask"),
            base("ask", "hook.PreToolUse.ask"),
            always_ask,
        ];
        for prior in kept {
            let prior = decision(prior);
            let applied = apply_memory_file_permission(MemoryFilePermissionInput {
                target,
                decision: &prior,
            });
            assert_eq!(applied.ok(), Some(prior));
        }
        let plan = decision(base("deny", "mode.plan.nonReadOnly"));
        let applied = apply_memory_file_permission(MemoryFilePermissionInput {
            target,
            decision: &plan,
        });
        assert_eq!(applied.ok(), Some(allowed));
    }
}
