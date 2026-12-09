//! Port of `apps/zcode-cli/packages/core/src/tool/executor/approval-gate.ts` (75 lines): after
//! the permission service decided `ask`, the tool's own `prepareApproval` answer and its
//! declared options policy fold into what this ask carries.
//!
//! Differences: the anonymous `gate: "ask" | "proceed"` is [`ResolvedToolApprovalGate`]. The
//! hook is a Rust closure that cannot throw; a panic in it takes the original's `catch` path
//! (the same warning, an ask without a preview), as `runner_helpers` treats the admission
//! closure. `entry.permission?.askOptions?.allowAlways` is the declaration's permission spec.

use serde_json::{Map, Value};
use zc_contracts::interfaces::permission_port::PermissionOptionsPolicy;
use zc_contracts::logging::logger::{LogContext, LogStatus};
use zc_contracts::tools::contract::ToolAskAllowAlways;
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;
use zc_contracts::tracing::tracer::{TraceContext, trace_context_to_log_context};

use crate::tool::executor::types::ToolExecutorDeps;
use crate::tool::types::{ExecutableToolCall, ToolApprovalGate, ToolEntry};

/// `ResolvedToolApproval.gate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedToolApprovalGate {
    /// `"ask"`
    Ask,
    /// `"proceed"`
    Proceed,
}

/// `ResolvedToolApproval`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedToolApproval {
    /// Ask or proceed.
    pub gate: ResolvedToolApprovalGate,
    /// The preview shown with the question.
    pub display: Option<ToolResultDisplayPayload>,
    /// Which options the question offers.
    pub options_policy: Option<PermissionOptionsPolicy>,
}

/// Calls the tool's own `prepareApproval` after the permission service decided ask, and
/// folds its answer with the tool's declared options policy into "what this ask carries".
///
/// The direction only narrows: the hook can only let an ask proceed or give it a preview,
/// never turn an allow into an ask. A tool that declares no hook asks as before.
fn resolve_options_policy(
    allow_always: Option<ToolAskAllowAlways>,
) -> Option<PermissionOptionsPolicy> {
    match allow_always {
        Some(ToolAskAllowAlways::No) => Some(PermissionOptionsPolicy::NoAlwaysAllow),
        Some(ToolAskAllowAlways::Session) => Some(PermissionOptionsPolicy::SessionAlwaysAllow),
        None => None,
    }
}

/// `resolveToolApproval(deps, toolCall, entry, executionInput, traceContext)`.
pub fn resolve_tool_approval(
    deps: &ToolExecutorDeps,
    tool_call: &ExecutableToolCall,
    entry: &ToolEntry,
    execution_input: &Value,
    trace_context: &TraceContext,
) -> ResolvedToolApproval {
    // `permission` is required by its type, but the executor is also driven by entries that
    // declare only part of the fields (test stubs, dynamically registered tools). The code
    // around tolerates that by spreading instead of reading fields; the gate does the same.
    let options_policy = resolve_options_policy(
        entry
            .declaration
            .permission
            .ask_options
            .map(|ask_options| ask_options.allow_always),
    );

    let Some(prepare_approval) = &entry.prepare_approval else {
        return ResolvedToolApproval {
            gate: ResolvedToolApprovalGate::Ask,
            display: None,
            options_policy,
        };
    };

    // The working directory is the handler's own source (the deps' getWorkingDirectory
    // already folds the static workingDirectory in, in impl.ts); otherwise the preview
    // would look at one directory and the execution write to another.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        prepare_approval(execution_input)
    })) {
        Ok(ToolApprovalGate::Proceed) => ResolvedToolApproval {
            gate: ResolvedToolApprovalGate::Proceed,
            display: None,
            options_policy: None,
        },
        Ok(ToolApprovalGate::Ask { display }) => ResolvedToolApproval {
            gate: ResolvedToolApprovalGate::Ask,
            display: display.map(|display| *display),
            options_policy,
        },
        Err(panic) => {
            // Bug prevention: the hook that builds a preview must never decide whether the
            // user is asked. Failing open toward execution would silently run a tool that
            // was never approved, so the ask stands and only the preview degrades.
            if let Some(logger) = &deps.logger {
                let mut context: LogContext = trace_context_to_log_context(trace_context);
                context.event = Some("tool.permission.approval_preview_failed".into());
                context.module = Some("core.tool.executor".into());
                context.status = Some(LogStatus::Failed);
                context.tool_call_id = Some(tool_call.id.clone());
                let mut extra = Map::new();
                extra.insert("error".into(), Value::String(panic_text(&*panic)));
                extra.insert("toolName".into(), Value::String(tool_call.name.clone()));
                context.extra.extend(extra);
                logger.warn(
                    "Tool approval preview failed; asking without a preview",
                    Some(&context),
                );
            }
            ResolvedToolApproval {
                gate: ResolvedToolApprovalGate::Ask,
                display: None,
                options_policy,
            }
        }
    }
}

fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = panic.downcast_ref::<&str>() {
        return (*text).to_string();
    }
    if let Some(text) = panic.downcast_ref::<String>() {
        return text.clone();
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use zc_contracts::tools::contract::ToolAskOptions;

    use super::*;
    use crate::tool::executor::permission_rules_persistence::tests::{
        RecordingLogger, bare_deps, probe_trace,
    };
    use crate::tool::handlers::glob::glob_tool_entry;

    fn entry(allow_always: Option<ToolAskAllowAlways>) -> ToolEntry {
        let mut entry = glob_tool_entry();
        entry.metadata.name = "v".to_string();
        entry.declaration.permission.ask_options =
            allow_always.map(|allow_always| ToolAskOptions { allow_always });
        entry
    }

    fn call() -> ExecutableToolCall {
        ExecutableToolCall {
            model_call_wrapper: None,
            id: "c1".to_string(),
            name: "v".to_string(),
            input: json!({}),
        }
    }

    // Every expected value was printed by the original (lanes/t7/unwrap_probe.ts, "approval").
    #[test]
    fn folds_the_hook_answer_with_the_declared_options_policy() {
        let logger = Arc::new(RecordingLogger::default());
        let mut deps = bare_deps();
        deps.logger = Some(logger.clone());
        let trace = probe_trace();
        let resolve =
            |entry: &ToolEntry| resolve_tool_approval(&deps, &call(), entry, &json!({}), &trace);
        let ask = |options_policy| ResolvedToolApproval {
            gate: ResolvedToolApprovalGate::Ask,
            display: None,
            options_policy,
        };

        assert_eq!(resolve(&entry(None)), ask(None));
        assert_eq!(
            resolve(&entry(Some(ToolAskAllowAlways::No))),
            ask(Some(PermissionOptionsPolicy::NoAlwaysAllow))
        );
        assert_eq!(
            resolve(&entry(Some(ToolAskAllowAlways::Session))),
            ask(Some(PermissionOptionsPolicy::SessionAlwaysAllow))
        );

        let mut proceed = entry(Some(ToolAskAllowAlways::No));
        proceed.prepare_approval = Some(Arc::new(|_| ToolApprovalGate::Proceed));
        assert_eq!(
            resolve(&proceed),
            ResolvedToolApproval {
                gate: ResolvedToolApprovalGate::Proceed,
                display: None,
                options_policy: None,
            }
        );

        let display: ToolResultDisplayPayload =
            // The probe's untyped preview is passed through as is; a typed one stands in here.
            serde_json::from_value(json!({
                "kind": "task_stop", "taskId": "t1", "taskType": "bash", "message": "preview",
            }))
                .expect("a text display parses");
        let mut with_preview = entry(Some(ToolAskAllowAlways::Session));
        let preview = display.clone();
        with_preview.prepare_approval = Some(Arc::new(move |_| ToolApprovalGate::Ask {
            display: Some(Box::new(preview.clone())),
        }));
        assert_eq!(
            resolve(&with_preview),
            ResolvedToolApproval {
                gate: ResolvedToolApprovalGate::Ask,
                display: Some(display),
                options_policy: Some(PermissionOptionsPolicy::SessionAlwaysAllow),
            }
        );
        assert!(logger.take().is_empty());

        let mut throwing = entry(Some(ToolAskAllowAlways::No));
        throwing.prepare_approval = Some(Arc::new(|_| panic!("boom")));
        assert_eq!(
            resolve(&throwing),
            ask(Some(PermissionOptionsPolicy::NoAlwaysAllow))
        );
        let logs = logger.take();
        assert_eq!(logs.len(), 1);
        let (level, message, context) = &logs[0];
        assert_eq!(*level, "warn");
        assert_eq!(
            message,
            "Tool approval preview failed; asking without a preview"
        );
        assert_eq!(context.trace_id.as_deref(), Some("t"));
        assert_eq!(context.span_id.as_deref(), Some("p"));
        assert_eq!(
            context.event.as_deref(),
            Some("tool.permission.approval_preview_failed")
        );
        assert_eq!(context.module.as_deref(), Some("core.tool.executor"));
        assert_eq!(context.status, Some(LogStatus::Failed));
        assert_eq!(context.tool_call_id.as_deref(), Some("c1"));
        assert_eq!(context.extra.get("error"), Some(&json!("boom")));
        assert_eq!(context.extra.get("toolName"), Some(&json!("v")));
    }
}
