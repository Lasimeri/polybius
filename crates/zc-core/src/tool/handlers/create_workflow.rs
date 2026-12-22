//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/create-workflow.ts` (474 lines).
//!
//! Typechecks a dynamic-workflow script against the facade and, once the user has confirmed at
//! the gate, starts the run in the background through `DynamicWorkflowRunPort`. Two paths, by
//! whether the port is injected: present (production) a clean compile plus Allow goes to
//! `port.submit` and the output is `{status: "backgrounded", backgroundTaskId: runId}`; absent
//! (unwired hosts, tests) only diagnostics and the graph come back, nothing runs. A bad script
//! never reaches the window (`prepareApproval` proceeds) and the handler answers diagnostics.
//!
//! Differences:
//! - The analyzer is reached through `analyze_script` (ruling R-T14-1). When no analyzer is
//!   installed (`WorkflowHostUnavailable`) the handler answers the tool's existing "workflow
//!   execution is not available" output (`ok: false`, no diagnostics, the
//!   `EXECUTION_UNAVAILABLE_NOTE`), and `prepareApproval` proceeds without a window.
//! - The output is the contract struct `CreateWorkflowOutput`, serialized in the original's
//!   object literal key order (`CREATE_WORKFLOW_OUTPUT_KEY_ORDER`: `causalityGraph` last).
//! - A failed input `parse` is a `tool_execution_failed` `CoreError` with the schema error's
//!   message; a failed port call is a `tool_execution_failed` (or `tool_cancelled`) `CoreError`
//!   with the port error's message (the original lets the thrown value through).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, create_core_error};
use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSubmitRequest;
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolAskAllowAlways, ToolAskOptions, ToolCancellationCleanup,
    ToolCancellationPolicy, ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource,
    ToolPermissionSpec, ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::create_workflow::{
    CreateWorkflowDiagnostic, CreateWorkflowInput, CreateWorkflowOutput, CreateWorkflowStatus,
    create_workflow_input_json_schema, create_workflow_input_schema,
    create_workflow_output_json_schema, create_workflow_output_schema,
    create_workflow_phase_alongside, create_workflow_phase_names,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_dwf::AnalyzeResult;

use crate::tool::handlers::create_workflow_description::create_workflow_tool_description;
use crate::tool::handlers::create_workflow_source::{
    CREATE_WORKFLOW_FAILURE_CODE, resolve_create_workflow_input, validate_create_workflow_source,
};
use crate::tool::handlers::model_reference::{
    describe_workflow_subagent_model, parse_workflow_subagent_model,
};
use crate::tool::handlers::workflow_analysis_display::{
    bound_graph_of_analysis, display_of_analysis,
};
use crate::tool::handlers::workflow_draft_read_state::{
    AuthoredWorkflowDraft, WorkflowDraftAuthoringTool, record_authored_workflow_draft,
};
use crate::tool::handlers::workflow_drafts::{
    WriteWorkflowDraftInput, resolve_workflow_draft_name, write_workflow_draft,
};
use crate::tool::handlers::workflow_script_analysis::analyze_script;
use crate::tool::handlers::workflow_script_models::{
    all_script_models_bound, describe_script_model_bindings, read_script_model_bindings,
    script_model_selections, unresolved_script_model_diagnostics,
    with_script_model_bindings_resolved,
};
use crate::tool::handlers::workflow_script_notes::{
    WorkflowSavedDraftNoteOptions, WorkflowScriptLocation, WorkflowScriptLocationKind,
    format_workflow_diagnostic_lines, workflow_launched_script_sentence, workflow_saved_draft_note,
    workflow_script_file_note,
};
use crate::tool::handlers::workflow_script_path::describe_workflow_script_path;
use crate::tool::handlers::workflow_settings_adjustment::{
    WorkflowRunSettingsDescription, apply_workflow_settings_adjustments,
    describe_workflow_run_settings, read_applied_workflow_settings,
    with_workflow_adjustable_settings,
};
use crate::tool::handlers::workflow_skill_gate::{
    create_workflow_needs_skill, require_dynamic_workflow_skill,
};
use crate::tool::types::{
    ToolApprovalGate, ToolEntry, ToolError, ToolExecutionContext, ToolInputResolutionResult,
    ToolInputValidationResult, ToolMetadata,
};

const CREATE_WORKFLOW_TOOL_NAME: &str = "CreateWorkflow";
const CREATE_WORKFLOW_TIMEOUT_MS: i64 = 15_000;
const CREATE_WORKFLOW_MODEL_BYTES: i64 = 24_000;

/// `DIAGNOSTICS_NOT_EXECUTED_NOTE`.
pub const DIAGNOSTICS_NOT_EXECUTED_NOTE: &str =
    "NOTE: The workflow was NOT executed \u{2014} fix the errors above and resubmit.";
/// `EXECUTION_UNAVAILABLE_NOTE`.
pub const EXECUTION_UNAVAILABLE_NOTE: &str = "NOTE: The workflow was NOT executed \u{2014} workflow execution is not available in this session, so the script was only typechecked.";

fn failed(type_: CoreErrorType, message: &str) -> ToolError {
    Box::new(create_core_error(type_, message, None))
}

fn port_failure(error: PortError) -> ToolError {
    match error {
        PortError::Cancelled(_) => failed(CoreErrorType::ToolCancelled, &error.to_string()),
        PortError::Unsupported { method } => failed(
            CoreErrorType::ToolExecutionFailed,
            &format!("{method} is not supported"),
        ),
        PortError::Failed { message, .. } => failed(CoreErrorType::ToolExecutionFailed, &message),
    }
}

/// The key order of the original's `CreateWorkflowOutput` object literals (CreateWorkflow and
/// AmendWorkflow): `causalityGraph` last on every path, after `status` and `backgroundTaskId`
/// on the backgrounded one; `retuned` after `response` on the retune path.
pub(crate) const CREATE_WORKFLOW_OUTPUT_KEY_ORDER: [&str; 7] = [
    "diagnostics",
    "ok",
    "response",
    "retuned",
    "status",
    "backgroundTaskId",
    "causalityGraph",
];

fn to_output_value(output: CreateWorkflowOutput) -> Result<Value, ToolError> {
    to_create_workflow_output_value(&output)
}

/// A `CreateWorkflowOutput` (or a failure) serialized as the original's object literals are:
/// the output keys in `CREATE_WORKFLOW_OUTPUT_KEY_ORDER`; a diagnostic the analyzer emitted in
/// its own sorted order (`code`, `column`, `line`, `message`), and an unresolved-model
/// diagnostic (code 9011, built by `unresolvedScriptModelDiagnostics` as the literal `{ code,
/// line, column, message }`) in that literal's order (measured, lanes/t14/create_handler_probe.ts).
pub(crate) fn to_create_workflow_output_value<T: serde::Serialize>(
    value: &T,
) -> Result<Value, ToolError> {
    let mut value = crate::tool::handlers::list_workflow_runs::to_ordered_value(
        value,
        &CREATE_WORKFLOW_OUTPUT_KEY_ORDER,
    )?;
    if let Some(Value::Array(diagnostics)) = value.get_mut("diagnostics") {
        for diagnostic in diagnostics.iter_mut() {
            let Value::Object(fields) = diagnostic else {
                continue;
            };
            let order: &[&str] = if fields.get("code").and_then(Value::as_i64)
                == Some(zc_dwf::MODEL_UNRESOLVED_CODE)
            {
                &["code", "line", "column", "message"]
            } else {
                &["code", "column", "line", "message"]
            };
            let mut ordered = Map::new();
            for key in order {
                if let Some(field) = fields.remove(*key) {
                    ordered.insert((*key).to_string(), field);
                }
            }
            ordered.extend(std::mem::take(fields));
            *diagnostic = Value::Object(ordered);
        }
    }
    Ok(value)
}

/// The analyzer's diagnostics in the contract's shape.
fn analysis_diagnostics(analysis: &AnalyzeResult) -> Vec<CreateWorkflowDiagnostic> {
    analysis
        .diagnostics
        .iter()
        .map(|diagnostic| CreateWorkflowDiagnostic {
            code: diagnostic.code,
            column: diagnostic.column,
            line: diagnostic.line,
            message: diagnostic.message.clone(),
        })
        .collect()
}

/// The tool's "workflow execution is not available" output, also the answer when the analyzer
/// host is absent.
fn execution_unavailable_output() -> CreateWorkflowOutput {
    CreateWorkflowOutput {
        diagnostics: Vec::new(),
        ok: false,
        response: EXECUTION_UNAVAILABLE_NOTE.to_string(),
        causality_graph: None,
        status: None,
        background_task_id: None,
        retuned: None,
        fill: None,
    }
}

/// `createWorkflowHandler(input, context)`.
fn create_workflow_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    // The input is already normalized by resolveInput: `script` is always present.
    let parsed_value = zc_schema::zod3::parse(&create_workflow_input_schema(), input)
        .map_err(|error| failed(CoreErrorType::ToolExecutionFailed, &error.to_string()))?;
    let parsed: CreateWorkflowInput = serde_json::from_value(parsed_value)
        .map_err(|error| failed(CoreErrorType::ToolExecutionFailed, &error.to_string()))?;
    let Some(script) = parsed.script.as_deref() else {
        return Err(failed(
            CoreErrorType::ToolExecutionFailed,
            "CreateWorkflow handler received input without a resolved script",
        ));
    };
    let saved = parsed.saved.as_ref();
    let cwd = context.working_directory.as_str();

    let Ok(analysis) = analyze_script(script) else {
        return to_output_value(execution_unavailable_output());
    };
    // The models the script names: resolveInput bound the resolvable ones; unbound names are
    // reported here as 9011, on the same path as compile errors.
    let model_bindings = read_script_model_bindings(input);
    let model_diagnostics = if analysis.ok {
        unresolved_script_model_diagnostics(
            &analysis,
            &model_bindings,
            context.model_catalog_port.as_deref(),
            None,
        )
    } else {
        Vec::new()
    };
    let mut diagnostics = analysis_diagnostics(&analysis);
    let ok = analysis.ok && model_diagnostics.is_empty();
    diagnostics.extend(model_diagnostics);
    let causality_graph = bound_graph_of_analysis(&analysis);

    // The working copy of an inline script is written whatever the compile result.
    let inline_draft = if saved.is_none() && parsed.path.is_none() {
        let name = resolve_workflow_draft_name(
            parsed.name.as_deref(),
            causality_graph
                .as_ref()
                .and_then(|graph| graph.phases.as_deref()),
        );
        write_workflow_draft(&WriteWorkflowDraftInput {
            cwd: Some(cwd),
            name: &name,
            source: script,
        })
    } else {
        None
    };
    if let Some(draft) = &inline_draft {
        record_authored_workflow_draft(
            context,
            &AuthoredWorkflowDraft {
                path: &draft.path,
                source: script,
                tool_name: WorkflowDraftAuthoringTool::CreateWorkflow,
            },
        );
    }
    let inline_draft_path = inline_draft.as_ref().map(|draft| draft.path.as_str());
    let location = describe_script_location(&parsed, inline_draft_path, cwd);

    if !ok {
        let header = match saved {
            None => "The workflow script has errors:".to_string(),
            Some(saved) => format!(
                "The saved workflow '{}'{} has errors:",
                saved.name,
                saved
                    .path
                    .as_deref()
                    .map_or(String::new(), |path| format!(" ({path})"))
            ),
        };
        let mut lines = vec![header];
        lines.extend(format_workflow_diagnostic_lines(
            &diagnostics,
            location.as_ref(),
        ));
        lines.push(String::new());
        lines.push(diagnostics_note(&parsed, location.as_ref(), cwd));
        return to_output_value(CreateWorkflowOutput {
            diagnostics,
            ok,
            response: lines.join("\n"),
            causality_graph,
            status: None,
            background_task_id: None,
            retuned: None,
            fill: None,
        });
    }

    let Some(port) = context.dynamic_workflow_run_port.as_ref() else {
        // Unwired host: placeholder semantics, deliberately not "pretend it started".
        return to_output_value(CreateWorkflowOutput {
            diagnostics,
            ok,
            response: format!(
                "The workflow script compiled cleanly.\n\n{EXECUTION_UNAVAILABLE_NOTE}"
            ),
            causality_graph,
            status: None,
            background_task_id: None,
            retuned: None,
            fill: None,
        });
    };

    // The run records the ABSOLUTE path (part of the run's identity).
    let script_path = resolve_submitted_script_path(&parsed, inline_draft_path);

    let phases = causality_graph
        .as_ref()
        .and_then(|graph| graph.phases.as_deref());
    let phase_names = create_workflow_phase_names(phases);
    let phase_alongside = if phase_names.is_some() {
        create_workflow_phase_alongside(phases).map(|rows| {
            rows.into_iter()
                .map(|row| row.into_iter().map(|index| index as i64).collect())
                .collect()
        })
    } else {
        None
    };
    let subagent_model = parse_workflow_subagent_model(parsed.subagent_model.as_deref())?;
    let model_selections = script_model_selections(&model_bindings)?.map(|selections| {
        let mut record = JsRecord::new();
        for (name, selection) in selections {
            record.insert(name, selection);
        }
        record
    });
    // A failed submit bubbles up as a failed tool call, never a success with a run id.
    let submitted = port
        .submit(
            &DynamicWorkflowRunSubmitRequest {
                script_text: script.to_string(),
                cwd: context.working_directory.clone(),
                name: parsed.name.clone(),
                // `saved` keeps its args in `saved.args`, `path` in the top-level `args`.
                args: parsed
                    .args
                    .clone()
                    .or_else(|| saved.and_then(|saved| saved.args.clone())),
                parent_session_id: Some(context.session_id.clone()),
                tool_call_id: Some(context.tool_call_id.clone()),
                launch_input_id: None,
                phase_names,
                max_concurrency: parsed.max_concurrency.map(|limit| limit as f64),
                subagent_model,
                model_bindings: model_selections,
                script_path: script_path.map(str::to_string),
                phase_alongside,
                trace: resolve_trace_context(context),
            },
            &context.cancel,
        )
        .map_err(port_failure)?;

    let run_id = submitted.run_id;
    let default_concurrency = port.default_concurrency().ok();
    let adjustments = context.input_adjustments.clone().map(Value::Object);
    let applied = read_applied_workflow_settings(adjustments.as_ref());
    let describe_limit =
        || describe_workflow_concurrency_limit(parsed.max_concurrency, default_concurrency);
    let describe_model = || describe_workflow_subagent_model(parsed.subagent_model.as_deref());
    let describe_script_models = || describe_script_model_bindings(&model_bindings);
    let settings_sentences = describe_workflow_run_settings(WorkflowRunSettingsDescription {
        applied: &applied,
        default_concurrency,
        describe_limit: &describe_limit,
        describe_model: &describe_model,
        describe_script_models: Some(&describe_script_models),
    });

    to_output_value(CreateWorkflowOutput {
        diagnostics,
        ok,
        response: format!(
            "The workflow script compiled cleanly and the run started in the background with ID: {run_id}. It is still running \u{2014} you will be notified with the final output when it completes. Do not wait for it or poll it with TaskOutput; continue with other work unless the user asked you to wait.{settings_sentences}{}",
            location
                .as_ref()
                .map_or(String::new(), workflow_launched_script_sentence)
        ),
        causality_graph,
        status: Some(CreateWorkflowStatus::Backgrounded),
        background_task_id: Some(run_id),
        retuned: None,
        fill: None,
    })
}

/// `resolveSubmittedScriptPath(parsed, inlineDraft)`: the `path` source's file, the `saved`
/// source's fresh copy, or the inline draft; each may be absent.
fn resolve_submitted_script_path<'a>(
    parsed: &'a CreateWorkflowInput,
    inline_draft: Option<&'a str>,
) -> Option<&'a str> {
    if let Some(path) = parsed.path.as_deref() {
        return Some(path);
    }
    if let Some(saved) = parsed.saved.as_ref() {
        return saved.draft.as_deref();
    }
    inline_draft
}

/// `describeScriptLocation(parsed, inlineDraft, cwd)`.
fn describe_script_location(
    parsed: &CreateWorkflowInput,
    inline_draft: Option<&str>,
    cwd: &str,
) -> Option<WorkflowScriptLocation> {
    let absolute = resolve_submitted_script_path(parsed, inline_draft)?;
    Some(WorkflowScriptLocation {
        kind: if parsed.path.is_none() {
            WorkflowScriptLocationKind::Draft
        } else {
            WorkflowScriptLocationKind::Path
        },
        described: describe_workflow_script_path(absolute, Some(cwd)),
        line_offset: parsed.script_line_offset.unwrap_or(0),
    })
}

/// `diagnosticsNote(parsed, location, cwd)`.
fn diagnostics_note(
    parsed: &CreateWorkflowInput,
    location: Option<&WorkflowScriptLocation>,
    cwd: &str,
) -> String {
    let saved = parsed.saved.as_ref();
    let Some(location) = location else {
        return match saved {
            None => DIAGNOSTICS_NOT_EXECUTED_NOTE.to_string(),
            Some(_) => "NOTE: The workflow was NOT executed \u{2014} the saved file needs fixing (edit it, or save a corrected version).".to_string(),
        };
    };
    if let Some(saved) = saved {
        let saved_path = match saved.path.as_deref() {
            None => location.described.clone(),
            Some(path) => describe_workflow_script_path(path, Some(cwd)),
        };
        return workflow_saved_draft_note(&WorkflowSavedDraftNoteOptions {
            saved_name: &saved.name,
            saved_path: &saved_path,
            draft: &location.described,
        });
    }
    workflow_script_file_note(location)
}

/// `describeWorkflowConcurrencyLimit(limit, defaultConcurrency)` (shared with AmendWorkflow):
/// only when a limit is set; `(the default)` when it equals the default.
pub fn describe_workflow_concurrency_limit(
    limit: Option<i64>,
    default_concurrency: Option<i64>,
) -> String {
    let Some(limit) = limit else {
        return String::new();
    };
    let subject = if limit == 1 {
        "1 subagent runs".to_string()
    } else {
        format!("{limit} subagents run")
    };
    let default = if Some(limit) == default_concurrency {
        " (the default)"
    } else {
        ""
    };
    format!(" At most {subject} at once{default}.")
}

/// `resolveTraceContext(context)`: the call's trace context, or one built from its ids.
pub fn resolve_trace_context(context: &ToolExecutionContext) -> TraceContext {
    context
        .trace_context
        .clone()
        .unwrap_or_else(|| TraceContext {
            trace_id: context.trace_id.clone(),
            query_id: None,
            span_id: context.span_id.clone(),
            parent_span_id: context.parent_span_id.clone(),
            parent_id: None,
            session_id: Some(context.session_id.clone()),
            turn_id: context.turn_id.clone(),
            attributes: None,
        })
}

/// `prepareCreateWorkflowApproval(input)`: schema failures, compile failures and unbound script
/// models proceed without a window; otherwise ask with the analysis display.
fn prepare_create_workflow_approval(input: &Value) -> ToolApprovalGate {
    let Ok(parsed) = zc_schema::zod3::parse(&create_workflow_input_schema(), input) else {
        return ToolApprovalGate::Proceed;
    };
    let Some(script) = parsed.get("script").and_then(Value::as_str) else {
        return ToolApprovalGate::Proceed;
    };
    let Ok(analysis) = analyze_script(script) else {
        return ToolApprovalGate::Proceed;
    };
    if !analysis.ok {
        return ToolApprovalGate::Proceed;
    }
    if !all_script_models_bound(&analysis, &read_script_model_bindings(&parsed)) {
        return ToolApprovalGate::Proceed;
    }
    ToolApprovalGate::Ask {
        display: display_of_analysis(&analysis, None).map(Box::new),
    }
}

/// `formatCreateWorkflowModelContent(output)`.
fn format_create_workflow_model_content(output: &Value) -> ModelMessageContent {
    match zc_schema::zod3::parse(&create_workflow_output_schema(), output) {
        Ok(parsed) => ModelMessageContent::Text(
            parsed
                .get("response")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        Err(_) => {
            ModelMessageContent::Text("CreateWorkflow returned an invalid result.".to_string())
        }
    }
}

/// `createWorkflowToolEntry`.
pub fn create_workflow_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Typecheck a dynamic-workflow TypeScript script against the facade and, once confirmed, start the run in the background".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: create_workflow_input_json_schema(),
            output_schema: create_workflow_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "createWorkflow".to_string(),
                reason: "createWorkflow.runConfirmation: user must confirm running the analyzed script".to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::None,
                needs_approval: true,
                pattern_sources: vec![ToolPermissionPatternSource::ToolName],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                // A workflow is a whole block of execution and model calls: every permission
                // mode asks first.
                always_ask: Some(True),
                // Session-scoped "always allow" only; persistent approval never applies.
                ask_options: Some(ToolAskOptions {
                    allow_always: ToolAskAllowAlways::Session,
                }),
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: CREATE_WORKFLOW_MODEL_BYTES,
                max_model_bytes: CREATE_WORKFLOW_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(CREATE_WORKFLOW_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: CREATE_WORKFLOW_TIMEOUT_MS,
                    max_ms: Some(CREATE_WORKFLOW_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: false,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message:
                    "CreateWorkflow typechecks synchronously and cannot be cancelled".to_string(),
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
            name: CREATE_WORKFLOW_TOOL_NAME.to_string(),
            description: Some(create_workflow_tool_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(CREATE_WORKFLOW_TIMEOUT_MS),
            max_output_bytes: Some(CREATE_WORKFLOW_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: true,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        permission_capability_group: None,
        handler: Arc::new(create_workflow_handler),
        resolve_model_contract: None,
        // The one-of-sources rule holds for the model's input only, so it lives here.
        validate_input: Some(Arc::new(|input: &Value, _context| {
            match validate_create_workflow_source(input) {
                Ok(()) => ToolInputValidationResult::Valid,
                Err(failure) => ToolInputValidationResult::Invalid(failure),
            }
        })),
        // The only disk read of the whole flow; hooks, rules, window and handler see the same
        // bytes afterwards.
        resolve_input: Some(Arc::new(|input: &Value, context| {
            // The skill gate before any resolution (the saved source is exempt).
            if create_workflow_needs_skill(input)
                && let Some(refused) = require_dynamic_workflow_skill(context, CREATE_WORKFLOW_TOOL_NAME)
            {
                return ToolInputResolutionResult::Failed(refused);
            }
            let resolved = resolve_create_workflow_input(
                input,
                context.working_directory.as_deref().unwrap_or("."),
                context.model_catalog_port.as_deref(),
            );
            let resolution =
                with_script_model_bindings_resolved(resolved, context.model_catalog_port.as_deref(), None);
            with_workflow_adjustable_settings(resolution, context, None)
        })),
        apply_input_adjustments: Some(Arc::new(
            |input: &Value, adjustments: &Map<String, Value>, context| {
                apply_workflow_settings_adjustments(
                    input,
                    &Value::Object(adjustments.clone()),
                    context,
                    CREATE_WORKFLOW_FAILURE_CODE,
                    &create_workflow_input_schema(),
                )
            },
        )),
        format_model_content: Some(Arc::new(format_create_workflow_model_content)),
        format_persisted_model_content: None,
        resolve_timeout_budget_ms: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: Some(Arc::new(prepare_create_workflow_approval)),
        runtime_input_schema: Some(create_workflow_input_schema()),
        runtime_output_schema: Some(create_workflow_output_schema()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t14/amend_probe.ts, lines limitAbsent4, limit1Absent, limit44.
    #[test]
    fn the_concurrency_limit_sentence_reads_like_the_original() {
        assert_eq!(describe_workflow_concurrency_limit(None, Some(4)), "");
        assert_eq!(
            describe_workflow_concurrency_limit(Some(1), None),
            " At most 1 subagent runs at once."
        );
        assert_eq!(
            describe_workflow_concurrency_limit(Some(4), Some(4)),
            " At most 4 subagents run at once (the default)."
        );
    }

    fn context() -> ToolExecutionContext {
        // No draft is written: the inputs use the `path` source, and the path is never read.
        ToolExecutionContext::new("call", "session", "work", "work", zc_rt::CancelToken::new())
    }

    fn path_input(script: &str) -> Value {
        serde_json::json!({ "path": "work/flow.ts", "script": script })
    }

    #[test]
    fn an_absent_analyzer_answers_execution_unavailable() {
        let _guard = zc_dwf::install_scripted_workflow_script_analyzer(None);
        let output = create_workflow_handler(&path_input("return 1;\n"), &context()).expect("ok");
        assert_eq!(output["ok"], false);
        assert_eq!(output["response"], EXECUTION_UNAVAILABLE_NOTE);
        assert_eq!(
            prepare_create_workflow_approval(&path_input("return 1;\n")),
            ToolApprovalGate::Proceed
        );
    }

    #[test]
    fn a_script_with_errors_reports_file_lines_and_no_window() {
        let _guard =
            zc_dwf::install_scripted_workflow_script_analyzer(Some(&zc_dwf::ANALYZE_PROBE_ANSWERS));
        let script = zc_dwf::ANALYZE_PROBE_ANSWERS[0].0;
        let output = create_workflow_handler(&path_input(script), &context()).expect("ok");
        assert_eq!(output["ok"], false);
        assert_eq!(output["diagnostics"][0]["code"], 2322);
        let response = output["response"].as_str().expect("response");
        assert!(response.starts_with("The workflow script has errors:\n"));
        assert_eq!(
            prepare_create_workflow_approval(&path_input(script)),
            ToolApprovalGate::Proceed
        );
    }

    #[test]
    fn an_unbound_script_model_is_reported_as_9011() {
        let _guard =
            zc_dwf::install_scripted_workflow_script_analyzer(Some(&zc_dwf::ANALYZE_PROBE_ANSWERS));
        // The recorded script compiles and names model "fast"; the input carries no
        // `model_bindings`, so the handler reports the unbound name.
        let script = zc_dwf::ANALYZE_PROBE_ANSWERS[1].0;
        let output = create_workflow_handler(&path_input(script), &context()).expect("ok");
        assert_eq!(output["ok"], false);
        assert_eq!(output["diagnostics"][0]["code"], 9011);
    }

    /// A run port that accepts every submission as run `run-1`, default concurrency 4.
    struct SubmitPort;

    impl zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunPort for SubmitPort {
        fn implements(
            &self,
            method: zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunOptionalMethod,
        ) -> bool {
            method
                == zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunOptionalMethod::DefaultConcurrency
        }
        fn submit(
            &self,
            _request: &DynamicWorkflowRunSubmitRequest,
            _cancel: &zc_rt::CancelToken,
        ) -> Result<
            zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSubmitResult,
            PortError,
        > {
            Ok(
                zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSubmitResult {
                    ok: True,
                    run_id: "run-1".to_string(),
                },
            )
        }
        fn default_concurrency(&self) -> Result<i64, PortError> {
            Ok(4)
        }
        fn get_task(
            &self,
            _task_id: &str,
        ) -> Result<
            Option<zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSnapshot>,
            PortError,
        > {
            Ok(None)
        }
        fn wait_for_task(
            &self,
            _task_id: &str,
            _cancel: &zc_rt::CancelToken,
        ) -> Result<
            Option<zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSnapshot>,
            PortError,
        > {
            Ok(None)
        }
        fn cancel(
            &self,
            _run_id: &str,
            _initiator: Option<
                &zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunCancelInitiator,
            >,
        ) -> Result<bool, PortError> {
            Ok(false)
        }
        fn list_events(
            &self,
            _run_id: &str,
            _options: &zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunEventPage,
        ) -> Result<
            zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunEventsResult,
            PortError,
        > {
            Err(PortError::Unsupported {
                method: "listEvents",
            })
        }
    }

    const NOT_EXECUTED_FLOW_TS: &str = "NOTE: The workflow was NOT executed. The script file is flow.ts. Edit that file in place and resubmit with `path: \\\"flow.ts\\\"` \u{2014} do not paste the script inline again.";

    /// The bounded graph of the phases script as the original's output carries it.
    const PHASES_GRAPH: &str = r#"{"steps":[{"id":"ask#1","kind":"ask","label":"a","line":3,"column":19,"lane":"actor#1","phase":"phase#1"},{"id":"ask#2","kind":"ask","label":"b","line":6,"column":19,"lane":"actor#2","phase":"phase#2"},{"id":"hole#ee171321","kind":"hole","label":"decide","line":7,"column":17,"lane":"main","phase":"phase#2"}],"lanes":[{"id":"main"},{"id":"actor#1","name":"planner","line":2,"column":11},{"id":"actor#2","name":"builder","line":5,"column":11}],"participants":[{"id":"phase#1:actor#1","phase":"phase#1","lane":"actor#1","steps":["ask#1"]},{"id":"phase#2:actor#2","phase":"phase#2","lane":"actor#2","steps":["ask#2"]},{"id":"phase#2:main","phase":"phase#2","lane":"main","steps":["hole#ee171321"]}],"handoffs":[{"from":"phase#2:actor#2","to":"phase#2:main","types":["string"]}],"phases":[{"id":"phase#1","name":"plan","line":1,"column":1},{"id":"phase#2","name":"build","line":4,"column":1},{"id":"hole#ee171321","name":"decide","line":7,"column":17}],"phaseEdges":[{"from":"phase#1","to":"phase#2"},{"from":"phase#2","to":"hole#ee171321"}],"exits":["hole#ee171321"],"sink":["hole#ee171321"],"holes":[{"siteId":"hole#ee171321","name":"decide","type":"string","phase":"phase#2"}]}"#;

    /// Every expected output printed by lanes/t14/create_handler_probe.ts (2026-12-21), which
    /// runs the original CreateWorkflow handler on the same inputs (path source, cwd "work").
    #[test]
    fn the_outputs_equal_the_original_byte_for_byte() {
        let (phases, causality, flow, handoff) = zc_dwf::ANALYZE_PROBE_GRAPHS[0];
        let phases_answer = format!(
            r#"{{"causality":{causality},"declaredArtifacts":[],"diagnostics":[],"flow":{flow},"handoff":{handoff},"modelReferences":[],"ok":true}}"#
        );
        let answers = [
            zc_dwf::ANALYZE_PROBE_ANSWERS[0],
            zc_dwf::ANALYZE_PROBE_ANSWERS[1],
            (phases, phases_answer.as_str()),
        ];
        let _guard = zc_dwf::install_scripted_workflow_script_analyzer(Some(&answers));
        let run = |script: &str, port: bool| -> String {
            let mut context = context();
            if port {
                context.dynamic_workflow_run_port = Some(Arc::new(SubmitPort));
            }
            create_workflow_handler(&path_input(script), &context)
                .expect("ok")
                .to_string()
        };
        let type_error = format!(
            r#"{{"diagnostics":[{{"code":2322,"column":7,"line":1,"message":"Type 'string' is not assignable to type 'number'."}}],"ok":false,"response":"The workflow script has errors:\nflow.ts:L1:C7 Type 'string' is not assignable to type 'number'.\n\n{NOT_EXECUTED_FLOW_TS}"}}"#
        );
        assert_eq!(run(answers[0].0, false), type_error);
        assert_eq!(run(answers[0].0, true), type_error);
        let unbound = format!(
            r#"{{"diagnostics":[{{"code":9011,"line":1,"column":20,"message":"This host cannot choose models; remove `model` from the personas (the subagents then run on the run's subagent model)."}}],"ok":false,"response":"The workflow script has errors:\nflow.ts:L1:C20 This host cannot choose models; remove `model` from the personas (the subagents then run on the run's subagent model).\n\n{NOT_EXECUTED_FLOW_TS}","causalityGraph":{{"steps":[],"lanes":[],"participants":[],"handoffs":[]}}}}"#
        );
        assert_eq!(run(answers[1].0, false), unbound);
        assert_eq!(run(answers[1].0, true), unbound);
        assert_eq!(
            run(phases, false),
            format!(
                r#"{{"diagnostics":[],"ok":true,"response":"The workflow script compiled cleanly.\n\nNOTE: The workflow was NOT executed {} workflow execution is not available in this session, so the script was only typechecked.","causalityGraph":{PHASES_GRAPH}}}"#,
                '\u{2014}'
            )
        );
        assert_eq!(
            run(phases, true),
            format!(
                r#"{{"diagnostics":[],"ok":true,"response":"The workflow script compiled cleanly and the run started in the background with ID: run-1. It is still running {} you will be notified with the final output when it completes. Do not wait for it or poll it with TaskOutput; continue with other work unless the user asked you to wait. The script file is flow.ts; to revise it later, edit that file and pass `path` to AmendWorkflow.","status":"backgrounded","backgroundTaskId":"run-1","causalityGraph":{PHASES_GRAPH}}}"#,
                '\u{2014}'
            )
        );
        assert_eq!(
            prepare_create_workflow_approval(&path_input(answers[0].0)),
            ToolApprovalGate::Proceed
        );
        assert_eq!(
            prepare_create_workflow_approval(&path_input(answers[1].0)),
            ToolApprovalGate::Proceed
        );
        let ToolApprovalGate::Ask {
            display: Some(display),
        } = prepare_create_workflow_approval(&path_input(phases))
        else {
            panic!("asks with a display");
        };
        assert_eq!(
            serde_json::to_string(&display).expect("encodes"),
            format!(
                r#"{{"kind":"create_workflow","ok":true,"errorCount":0,"diagnostics":[],"causalityGraph":{PHASES_GRAPH}}}"#
            )
        );
    }

    #[test]
    fn the_entry_declares_the_tool() {
        let entry = create_workflow_tool_entry();
        assert_eq!(entry.metadata.name, "CreateWorkflow");
        assert!(entry.prepare_approval.is_some());
    }
}
