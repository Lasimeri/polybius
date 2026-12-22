//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/eval-workflow-snippet.ts` (323
//! lines).
//!
//! EvalWorkflowSnippet: compiles and runs a small workflow snippet synchronously through the
//! snippet port (the same compiler, sandbox and world-read path a run uses), ephemerally.
//! `resolveInput` gates on the skill and reads a `path` source; the handler calls
//! `port.evalSnippet` and renders diagnostics, a failure or the return value with the logs.
//!
//! Differences:
//! - `prepareApproval` compiles the snippet with the dynamic-workflow package
//!   (`createWorkflowProgram`, `collectDiagnostics`, `collectWorldRunCommands`) and asks only
//!   when the snippet carries `world.run` commands. That walk stays JavaScript and is reached
//!   through the script walker host surface of zc-dwf; with no walker installed the gate asks
//!   for every call, never fewer times than the original.
//! - The resolved input is the parsed input object with `code` and `path` set in the original's
//!   spread order. The output's keys are serialized in the original's object order.
//! - A failed input `parse`, a failed port call and the unresolved-code throw are `CoreError`s.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::interfaces::dynamic_workflow_snippet_port::{
    DynamicWorkflowSnippetEvalRequest, DynamicWorkflowSnippetEvalResult,
};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::create_workflow::CreateWorkflowDiagnostic;
use zc_contracts::tools::eval_workflow_snippet::{
    EVAL_WORKFLOW_SNIPPET_DEFAULT_TIMEOUT_MS, EVAL_WORKFLOW_SNIPPET_SOURCE_ERROR,
    EVAL_WORKFLOW_SNIPPET_TOOL_NAME, EvalWorkflowSnippetInput, EvalWorkflowSnippetOutput,
    eval_workflow_snippet_input_json_schema, eval_workflow_snippet_input_schema,
    eval_workflow_snippet_output_json_schema, eval_workflow_snippet_output_schema,
};
use zc_json::Maybe;
use zc_shared::zcode_protocol_v4::workflow_artifact::serialize_workflow_artifact;

use crate::tool::handlers::create_workflow::resolve_trace_context;
use crate::tool::handlers::eval_workflow_snippet_description::eval_workflow_snippet_tool_description;
use crate::tool::handlers::list_workflow_runs::{failed, port_failure, to_ordered_value};
use crate::tool::handlers::workflow_path_source::{
    ReadWorkflowScriptFileOptions, WorkflowScriptFileResult, read_workflow_script_file,
};
use crate::tool::handlers::workflow_script_notes::{
    WorkflowScriptLocation, WorkflowScriptLocationKind, format_workflow_diagnostic_lines,
};
use crate::tool::handlers::workflow_script_path::describe_workflow_script_path;
use crate::tool::handlers::workflow_skill_gate::require_dynamic_workflow_skill;
use crate::tool::types::{
    ToolApprovalGate, ToolEntry, ToolError, ToolExecutionContext, ToolHandlerFailure,
    ToolInputResolutionResult, ToolInputValidationResult, ToolMetadata,
};

const EVAL_WORKFLOW_SNIPPET_TOOL_TIMEOUT_MS: i64 = 660_000;
const EVAL_WORKFLOW_SNIPPET_MODEL_BYTES: i64 = 24_000;

const NOT_EXECUTED_NOTE: &str =
    "NOTE: The snippet was NOT executed \u{2014} fix the errors above and call the tool again.";
const UNAVAILABLE_NOTE: &str = "NOTE: The snippet was NOT executed \u{2014} snippet evaluation is not available in this session.";

const EVAL_WORKFLOW_SNIPPET_FAILURE_CODE: i64 = 400;

/// The original's object order of the output.
const OUTPUT_KEY_ORDER: [&str; 5] = ["ok", "diagnostics", "logs", "response", "durationMs"];

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn parse_input(input: &Value) -> Option<(Map<String, Value>, EvalWorkflowSnippetInput)> {
    let parsed = zc_schema::zod3::parse(&eval_workflow_snippet_input_schema(), input).ok()?;
    let model = serde_json::from_value(parsed.clone()).ok()?;
    match parsed {
        Value::Object(map) => Some((map, model)),
        _ => None,
    }
}

fn snippet_failure(message: String) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: EVAL_WORKFLOW_SNIPPET_FAILURE_CODE,
        message,
    }
}

/// `validateEvalWorkflowSnippetInput(input)`.
fn validate_eval_workflow_snippet_input(input: &Value) -> ToolInputValidationResult {
    let Some((_, parsed)) = parse_input(input) else {
        return ToolInputValidationResult::Valid;
    };
    if parsed.code.is_some() == parsed.path.is_some() {
        return ToolInputValidationResult::Invalid(snippet_failure(
            EVAL_WORKFLOW_SNIPPET_SOURCE_ERROR.to_string(),
        ));
    }
    ToolInputValidationResult::Valid
}

/// `resolveEvalWorkflowSnippetInput(input, cwd)`.
fn resolve_eval_workflow_snippet_input(input: &Value, cwd: &str) -> ToolInputResolutionResult {
    let Some((mut resolved, parsed)) = parse_input(input) else {
        return ToolInputResolutionResult::Resolved {
            input: input.clone(),
        };
    };
    let Some(path) = parsed.path.as_deref() else {
        return ToolInputResolutionResult::Resolved {
            input: input.clone(),
        };
    };
    match read_workflow_script_file(&ReadWorkflowScriptFileOptions {
        cwd,
        input_path: path,
        parse_frontmatter: Some(false),
    }) {
        WorkflowScriptFileResult::Failed { message } => {
            ToolInputResolutionResult::Failed(snippet_failure(message))
        }
        WorkflowScriptFileResult::Ok { file } => {
            resolved.insert("code".to_string(), Value::String(file.source));
            resolved.insert("path".to_string(), Value::String(file.path));
            ToolInputResolutionResult::Resolved {
                input: Value::Object(resolved),
            }
        }
    }
}

fn output(
    ok: bool,
    diagnostics: Vec<CreateWorkflowDiagnostic>,
    logs: Vec<String>,
    response: String,
    duration_ms: i64,
) -> Result<Value, ToolError> {
    to_ordered_value(
        &EvalWorkflowSnippetOutput {
            ok,
            diagnostics,
            logs,
            response,
            duration_ms,
        },
        &OUTPUT_KEY_ORDER,
    )
}

/// `evalWorkflowSnippetHandler(input, context)`.
fn eval_workflow_snippet_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed: EvalWorkflowSnippetInput =
        zc_schema::zod3::parse(&eval_workflow_snippet_input_schema(), input)
            .map_err(|error| failed(&error.to_string()))
            .and_then(|value| {
                serde_json::from_value(value).map_err(|error| failed(&error.to_string()))
            })?;
    let Some(code) = parsed.code.clone() else {
        return Err(failed(
            "EvalWorkflowSnippet handler received input without resolved code",
        ));
    };
    let location = parsed.path.as_deref().map(|path| WorkflowScriptLocation {
        kind: WorkflowScriptLocationKind::Path,
        described: describe_workflow_script_path(path, Some(context.working_directory.as_str())),
        line_offset: 0,
    });
    let started_at = now_ms();

    let Some(port) = context.dynamic_workflow_snippet_port.as_deref() else {
        return output(
            false,
            Vec::new(),
            Vec::new(),
            UNAVAILABLE_NOTE.to_string(),
            0,
        );
    };

    let result = port
        .eval_snippet(
            &DynamicWorkflowSnippetEvalRequest {
                code,
                cwd: context.working_directory.clone(),
                timeout_ms: parsed
                    .timeout_ms
                    .unwrap_or(EVAL_WORKFLOW_SNIPPET_DEFAULT_TIMEOUT_MS),
                trace: resolve_trace_context(context),
            },
            &context.cancel,
        )
        .map_err(port_failure)?;
    let duration_ms = 0.max(now_ms() - started_at);

    match result {
        DynamicWorkflowSnippetEvalResult::Diagnostics { diagnostics } => {
            let diagnostics: Vec<CreateWorkflowDiagnostic> = diagnostics
                .into_iter()
                .map(|diagnostic| CreateWorkflowDiagnostic {
                    code: diagnostic.code,
                    column: diagnostic.column,
                    line: diagnostic.line,
                    message: diagnostic.message,
                })
                .collect();
            let mut lines = vec!["The snippet has errors:".to_string()];
            lines.extend(format_workflow_diagnostic_lines(
                &diagnostics,
                location.as_ref(),
            ));
            lines.push(String::new());
            lines.push(NOT_EXECUTED_NOTE.to_string());
            output(
                false,
                diagnostics,
                Vec::new(),
                lines.join("\n"),
                duration_ms,
            )
        }
        DynamicWorkflowSnippetEvalResult::Failed {
            error,
            logs,
            logs_truncated,
        } => {
            let mut lines = vec![format!(
                "The snippet failed ({}): {}",
                error.code, error.message
            )];
            lines.extend(render_logs(&logs, logs_truncated));
            output(false, Vec::new(), logs, lines.join("\n"), duration_ms)
        }
        DynamicWorkflowSnippetEvalResult::Completed {
            artifact,
            logs,
            logs_truncated,
        } => {
            let artifact = match &artifact {
                Maybe::Absent => None,
                Maybe::Null => Some(Value::Null),
                Maybe::Value(value) => Some(value.clone()),
            };
            let serialized = serialize_workflow_artifact(artifact.as_ref());
            let mut lines = vec![
                format!("The snippet completed in {duration_ms}ms."),
                match serialized {
                    None => "It returned no value.".to_string(),
                    Some(serialized) => format!("Return value:\n{serialized}"),
                },
            ];
            lines.extend(render_logs(&logs, logs_truncated));
            output(true, Vec::new(), logs, lines.join("\n"), duration_ms)
        }
    }
}

/// `renderLogs(logs, truncated)`.
fn render_logs(logs: &[String], truncated: bool) -> Vec<String> {
    if logs.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![String::new(), "Logs:".to_string()];
    lines.extend(logs.iter().map(|message| format!("- {message}")));
    if truncated {
        lines.push("- \u{2026} (logs truncated)".to_string());
    }
    lines
}

/// `prepareEvalWorkflowSnippetApproval(input)`: asks only for a snippet that compiles and
/// carries `world.run` commands.
/// The snippet walk (`createWorkflowProgram`, `collectDiagnostics`, `collectSites`,
/// `collectWorldRunCommands`) stays JavaScript (ruling R-T14-1) and is reached through
/// `zc_dwf::index::snippet_world_run_scan`. With no script walker installed in the process the
/// gate asks (as the entry did before this surface existed: every call asks, never fewer times
/// than the original).
fn prepare_eval_workflow_snippet_approval(input: &Value) -> ToolApprovalGate {
    let Some(code) = parse_input(input).and_then(|(_, parsed)| parsed.code) else {
        return ToolApprovalGate::Proceed;
    };
    let Ok(scan) = zc_dwf::index::snippet_world_run_scan(&code) else {
        return ToolApprovalGate::Ask { display: None };
    };
    if scan.compile_diagnostic_count > 0 {
        return ToolApprovalGate::Proceed;
    }
    let Some(world_run) = scan.world_run else {
        return ToolApprovalGate::Proceed;
    };
    if !world_run.diagnostics.is_empty() {
        return ToolApprovalGate::Proceed;
    }
    if world_run.commands.is_empty() {
        ToolApprovalGate::Proceed
    } else {
        ToolApprovalGate::Ask { display: None }
    }
}

/// `formatEvalWorkflowSnippetModelContent(output)`.
fn format_eval_workflow_snippet_model_content(output: &Value) -> ModelMessageContent {
    match zc_schema::zod3::parse(&eval_workflow_snippet_output_schema(), output) {
        Ok(parsed) => ModelMessageContent::Text(
            parsed
                .get("response")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        Err(_) => {
            ModelMessageContent::Text("EvalWorkflowSnippet returned an invalid result.".to_string())
        }
    }
}

/// `evalWorkflowSnippetToolEntry`.
pub fn eval_workflow_snippet_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Compile and synchronously run a small dynamic-workflow TypeScript snippet (world reads + pure logic) against the real workflow execution path, fully ephemerally".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: eval_workflow_snippet_input_json_schema(),
            output_schema: eval_workflow_snippet_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "evalWorkflowSnippet".to_string(),
                reason: "evalWorkflowSnippet.runConfirmation: snippets carrying world.run commands must be confirmed".to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::Workspace,
                needs_approval: true,
                pattern_sources: vec![ToolPermissionPatternSource::ToolName],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: EVAL_WORKFLOW_SNIPPET_MODEL_BYTES,
                max_model_bytes: EVAL_WORKFLOW_SNIPPET_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(EVAL_WORKFLOW_SNIPPET_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: EVAL_WORKFLOW_SNIPPET_TOOL_TIMEOUT_MS,
                    max_ms: Some(EVAL_WORKFLOW_SNIPPET_TOOL_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::BestEffort,
                user_visible_message: "Snippet evaluation cancelled".to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: true,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        retain_execution: None,
        aliases: Vec::new(),
        model_content_protection: None,
        max_model_chars: None,
        result_artifact_content_type: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: None,
            name: EVAL_WORKFLOW_SNIPPET_TOOL_NAME.to_string(),
            description: Some(eval_workflow_snippet_tool_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(EVAL_WORKFLOW_SNIPPET_TOOL_TIMEOUT_MS),
            max_output_bytes: Some(EVAL_WORKFLOW_SNIPPET_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Workspace,
            risk_level: RiskLevel::Low,
            needs_approval: true,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        permission_capability_group: None,
        handler: Arc::new(eval_workflow_snippet_handler),
        resolve_model_contract: None,
        validate_input: Some(Arc::new(|input: &Value, _context| {
            validate_eval_workflow_snippet_input(input)
        })),
        resolve_input: Some(Arc::new(|input: &Value, context| {
            if let Some(refused) =
                require_dynamic_workflow_skill(context, EVAL_WORKFLOW_SNIPPET_TOOL_NAME)
            {
                return ToolInputResolutionResult::Failed(refused);
            }
            resolve_eval_workflow_snippet_input(
                input,
                context.working_directory.as_deref().unwrap_or("."),
            )
        })),
        apply_input_adjustments: None,
        format_model_content: Some(Arc::new(format_eval_workflow_snippet_model_content)),
        format_persisted_model_content: None,
        resolve_timeout_budget_ms: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: Some(Arc::new(prepare_eval_workflow_snippet_approval)),
        runtime_input_schema: Some(eval_workflow_snippet_input_schema()),
        runtime_output_schema: Some(eval_workflow_snippet_output_schema()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_contracts::interfaces::dynamic_workflow_snippet_port::DynamicWorkflowSnippetPort;
    use zc_contracts::interfaces::session_port::PortError;
    use zc_rt::CancelToken;

    use super::*;

    struct ScriptedSnippetPort(Value);

    impl DynamicWorkflowSnippetPort for ScriptedSnippetPort {
        fn eval_snippet(
            &self,
            _request: &DynamicWorkflowSnippetEvalRequest,
            _cancel: &CancelToken,
        ) -> Result<DynamicWorkflowSnippetEvalResult, PortError> {
            Ok(serde_json::from_value(self.0.clone()).expect("scripted"))
        }
    }

    fn run(answer: Option<Value>) -> Value {
        let mut context = ToolExecutionContext::new("c", "s", "work", "work", CancelToken::new());
        context.dynamic_workflow_snippet_port = answer.map(|answer| {
            Arc::new(ScriptedSnippetPort(answer)) as Arc<dyn DynamicWorkflowSnippetPort>
        });
        let mut output =
            eval_workflow_snippet_handler(&json!({ "code": "x" }), &context).expect("ok");
        output["durationMs"] = json!(0);
        output
    }

    /// lanes/t14/walker_probe.ts, lines `worldrun`: the original's approval answers proceed,
    /// ask, proceed, proceed for the four recorded snippets. With no walker every call asks.
    #[test]
    fn the_approval_asks_as_the_original() {
        let is_ask =
            |gate: ToolApprovalGate| matches!(gate, ToolApprovalGate::Ask { display: None });
        {
            let _guard = zc_dwf::index::install_scripted_workflow_script_walker(None);
            assert!(is_ask(prepare_eval_workflow_snippet_approval(
                &json!({ "code": "x" })
            )));
        }
        let _guard = zc_dwf::index::install_scripted_workflow_script_walker(Some((
            &zc_dwf::index::WALKER_PROBE_HOLE_SITES,
            &zc_dwf::index::WALKER_PROBE_WORLD_RUN,
        )));
        let asks: Vec<bool> = zc_dwf::index::WALKER_PROBE_WORLD_RUN
            .iter()
            .map(|(code, _)| {
                is_ask(prepare_eval_workflow_snippet_approval(
                    &json!({ "code": code }),
                ))
            })
            .collect();
        assert_eq!(asks, [false, true, false, false]);
        assert!(matches!(
            prepare_eval_workflow_snippet_approval(&json!({ "path": "a.ts" })),
            ToolApprovalGate::Proceed
        ));
    }

    /// lanes/t7/saved_workflows_probe.ts, lines `ews*` (durationMs pinned to 0 on both sides).
    #[test]
    fn the_snippet_answers_as_the_original() {
        assert_eq!(
            run(None).to_string(),
            "{\"ok\":false,\"diagnostics\":[],\"logs\":[],\"response\":\"NOTE: The snippet was NOT executed \u{2014} snippet evaluation is not available in this session.\",\"durationMs\":0}"
        );
        assert_eq!(
            run(Some(json!({ "kind": "diagnostics", "diagnostics": [
                { "code": 2304, "column": 3, "line": 2, "message": "Cannot find name 'y'." }
            ] })))
            .to_string(),
            "{\"ok\":false,\"diagnostics\":[{\"code\":2304,\"column\":3,\"line\":2,\"message\":\"Cannot find name 'y'.\"}],\"logs\":[],\"response\":\"The snippet has errors:\\nL2:C3 Cannot find name 'y'.\\n\\nNOTE: The snippet was NOT executed \u{2014} fix the errors above and call the tool again.\",\"durationMs\":0}"
        );
        assert_eq!(
            run(Some(
                json!({ "kind": "failed", "error": { "code": "E", "message": "bad" },
                              "logs": ["a"], "logsTruncated": true })
            ))
            .to_string(),
            "{\"ok\":false,\"diagnostics\":[],\"logs\":[\"a\"],\"response\":\"The snippet failed (E): bad\\n\\nLogs:\\n- a\\n- \u{2026} (logs truncated)\",\"durationMs\":0}"
        );
        let completed = run(Some(json!({ "kind": "completed", "artifact": { "n": 1 },
                                          "logs": [], "logsTruncated": false })));
        assert_eq!(completed["ok"], true);
        assert!(
            completed["response"]
                .as_str()
                .unwrap()
                .ends_with("ms.\nReturn value:\n{\n  \"n\": 1\n}")
        );
    }

    #[test]
    fn exactly_one_source_is_accepted() {
        let message = |input: Value| match validate_eval_workflow_snippet_input(&input) {
            ToolInputValidationResult::Invalid(failure) => failure.message,
            ToolInputValidationResult::Valid => "valid".to_string(),
        };
        assert_eq!(message(json!({})), EVAL_WORKFLOW_SNIPPET_SOURCE_ERROR);
        assert_eq!(
            message(json!({ "code": "x", "path": "p" })),
            EVAL_WORKFLOW_SNIPPET_SOURCE_ERROR
        );
        assert_eq!(message(json!({ "code": "x" })), "valid");
    }
}
