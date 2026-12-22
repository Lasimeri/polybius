//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/amend-workflow.ts` (416 lines).
//!
//! AmendWorkflow: revises an existing run with a new script or new settings. A concurrency-only
//! amend of a live run retunes it in place; otherwise the revision is typechecked, confirmed at
//! the gate, and handed to `port.amend`, which stops a running predecessor, imports its
//! finished work as cache and starts the revision in the background.
//!
//! Differences:
//! - The analyzer is reached through `analyze_script` (ruling R-T14-1). When no analyzer is
//!   installed (`WorkflowHostUnavailable`) the handler answers the tool's existing
//!   `workflow_amend_unavailable` failure ("workflow execution is not available here"), and
//!   `prepareApproval` proceeds without a window.
//! - The output is the contract struct `CreateWorkflowOutput` (key order of the struct; see
//!   create_workflow.rs); a failure is the serialized `ToolHandlerFailure`.
//! - A port without `amend` is a port whose `implements(Amend)` is false. A failed `getTask`
//!   during the unbound-model check reads as no inherited bindings. A failed input `parse` or
//!   port call is a `CoreError` (as in create_workflow.rs).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, create_core_error};
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunAmendRequest, DynamicWorkflowRunAmendResult, DynamicWorkflowRunOptionalMethod,
};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::amend_workflow::{
    AMEND_WORKFLOW_TOOL_NAME, AmendWorkflowInput, amend_workflow_input_json_schema,
    amend_workflow_input_schema,
};
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolAskAllowAlways, ToolAskOptions, ToolCancellationCleanup,
    ToolCancellationPolicy, ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource,
    ToolPermissionSpec, ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::create_workflow::{
    CreateWorkflowDiagnostic, CreateWorkflowOutput, CreateWorkflowStatus,
    create_workflow_output_json_schema, create_workflow_output_schema,
    create_workflow_phase_alongside, create_workflow_phase_names,
};

use crate::tool::handlers::amend_workflow_description::amend_workflow_tool_description;
use crate::tool::handlers::amend_workflow_resolve::{
    amend_workflow_error_code, predecessor_not_found_failure, resolve_amend_workflow_input,
    script_unavailable_failure, validate_amend_workflow_source,
};
use crate::tool::handlers::amend_workflow_retune::{
    ConcurrencyRetuneAnswer, is_concurrency_only_amend, resolve_retune_fallback_amend,
    run_concurrency_retune,
};
use crate::tool::handlers::amend_workflow_source::ScriptUnavailableCause;
use crate::tool::handlers::create_workflow::{
    DIAGNOSTICS_NOT_EXECUTED_NOTE, EXECUTION_UNAVAILABLE_NOTE, describe_workflow_concurrency_limit,
    resolve_trace_context,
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
    ScriptModelBindings, all_script_models_bound, describe_script_model_bindings,
    read_script_model_bindings, script_model_selections, unresolved_script_model_diagnostics,
};
use crate::tool::handlers::workflow_script_notes::{
    WorkflowScriptLocation, WorkflowScriptLocationKind, format_workflow_diagnostic_lines,
    workflow_amended_script_sentence, workflow_script_file_note,
};
use crate::tool::handlers::workflow_script_path::describe_workflow_script_path;
use crate::tool::handlers::workflow_settings_adjustment::{
    WorkflowRunSettingsDescription, apply_workflow_settings_adjustments,
    describe_workflow_run_settings, read_applied_workflow_settings,
    with_workflow_adjustable_settings,
};
use crate::tool::handlers::workflow_skill_gate::{
    amend_workflow_needs_skill, require_dynamic_workflow_skill,
};
use crate::tool::types::{
    ToolApprovalGate, ToolEntry, ToolError, ToolExecutionContext, ToolHandlerFailure,
    ToolInputResolutionResult, ToolInputValidationResult, ToolMetadata,
};

const AMEND_WORKFLOW_TIMEOUT_MS: i64 = 15_000;
const AMEND_WORKFLOW_MODEL_BYTES: i64 = 24_000;

fn failed(type_: CoreErrorType, message: &str) -> ToolError {
    Box::new(create_core_error(type_, message, None))
}

/// Serialized in the original's object literal key order (an output's `causalityGraph` last; a
/// failure's keys keep their own order).
fn to_value<T: serde::Serialize>(value: T) -> Result<Value, ToolError> {
    crate::tool::handlers::create_workflow::to_create_workflow_output_value(&value)
}

/// `amendUnavailableFailure()`.
fn amend_unavailable_failure() -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: amend_workflow_error_code::AMEND_UNAVAILABLE,
        message: "workflow_amend_unavailable: this session cannot amend workflow runs \u{2014} workflow execution is not available here. This is a capability gap, not a status problem.".to_string(),
    }
}

/// `amendRefusalFor(reason, runId)`.
fn amend_refusal_for(reason: &str, run_id: &str) -> ToolHandlerFailure {
    match reason {
        "run_not_found" => predecessor_not_found_failure(run_id),
        "missing_boundaries" => ToolHandlerFailure {
            result: false,
            error_code: amend_workflow_error_code::MISSING_BOUNDARIES,
            message: format!(
                "workflow_amend_missing_boundaries: run {run_id}'s journal predates transcript-boundary bookkeeping (or its boundaries were never recorded), so its finished asks cannot seed an amended run \u{2014} there is no fallback. Submit this script as a fresh CreateWorkflow instead. Nothing was stopped or created."
            ),
        },
        _ => ToolHandlerFailure {
            result: false,
            error_code: amend_workflow_error_code::MISSING_BOUNDARIES,
            message: format!(
                "workflow_amend_refused: the workflow runtime refused to amend run {run_id} (reason: {reason}). Nothing was stopped or created."
            ),
        },
    }
}

fn script_inherited(input: &AmendWorkflowInput) -> bool {
    input
        .predecessor
        .as_ref()
        .is_some_and(|predecessor| predecessor.script_inherited.is_some())
}

/// `compileFailureResponse(input, diagnostics, location)`.
fn compile_failure_response(
    input: &AmendWorkflowInput,
    diagnostics: &[CreateWorkflowDiagnostic],
    location: Option<&WorkflowScriptLocation>,
) -> String {
    let inherited = script_inherited(input);
    let note = match location {
        Some(location) => workflow_script_file_note(location),
        None if inherited => {
            "NOTE: Nothing ran \u{2014} pass a rewritten `script` that compiles.".to_string()
        }
        None => DIAGNOSTICS_NOT_EXECUTED_NOTE.to_string(),
    };
    let mut lines = vec![if inherited {
        format!(
            "This amend kept run {}'s script, inherited because you omitted both `script` and `path`, and that script no longer compiles against the current workflow facade:",
            input.run_id
        )
    } else {
        "The revised workflow script has errors:".to_string()
    }];
    lines.extend(format_workflow_diagnostic_lines(diagnostics, location));
    lines.push(String::new());
    lines.push(format!("{note} Run {} was not touched.", input.run_id));
    lines.join("\n")
}

fn parse_amend_input(input: &Value) -> Result<(Value, AmendWorkflowInput), ToolError> {
    let parsed = zc_schema::zod3::parse(&amend_workflow_input_schema(), input)
        .map_err(|error| failed(CoreErrorType::ToolExecutionFailed, &error.to_string()))?;
    let model = serde_json::from_value(parsed.clone())
        .map_err(|error| failed(CoreErrorType::ToolExecutionFailed, &error.to_string()))?;
    Ok((parsed, model))
}

/// `amendWorkflowHandler(input, context)`.
fn amend_workflow_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let (parsed_value, parsed) = parse_amend_input(input)?;
    if is_concurrency_only_amend(&parsed) {
        match run_concurrency_retune(&parsed, context) {
            Some(ConcurrencyRetuneAnswer::Output(output)) => return to_value(*output),
            Some(ConcurrencyRetuneAnswer::Failure(failure)) => return to_value(failure),
            None => {}
        }
        let fallback = match resolve_retune_fallback_amend(&parsed, context) {
            Ok(fallback) => fallback,
            Err(failure) => return to_value(failure),
        };
        let (fallback_value, fallback) = parse_amend_input(&fallback)?;
        return amend_resolved_workflow(&fallback_value, &fallback, context);
    }
    amend_resolved_workflow(&parsed_value, &parsed, context)
}

/// `amendResolvedWorkflow(parsed, context)`.
fn amend_resolved_workflow(
    parsed_value: &Value,
    parsed: &AmendWorkflowInput,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let Some(script) = parsed.script.as_deref() else {
        return to_value(script_unavailable_failure(
            &parsed.run_id,
            ScriptUnavailableCause::Host,
        ));
    };
    let cwd = context.working_directory.as_str();

    let Ok(analysis) = analyze_script(script) else {
        return to_value(amend_unavailable_failure());
    };
    let model_bindings = read_script_model_bindings(parsed_value);
    let model_diagnostics = if analysis.ok && !all_script_models_bound(&analysis, &model_bindings) {
        let inherited: Option<ScriptModelBindings> = context
            .dynamic_workflow_run_port
            .as_deref()
            .and_then(|port| port.get_task(&parsed.run_id).ok().flatten())
            .and_then(|snapshot| snapshot.model_bindings)
            .map(|bindings| {
                bindings
                    .iter()
                    .map(|(name, canonical)| (name.clone(), canonical.clone()))
                    .collect()
            });
        unresolved_script_model_diagnostics(
            &analysis,
            &model_bindings,
            context.model_catalog_port.as_deref(),
            inherited.as_ref(),
        )
    } else {
        Vec::new()
    };
    let mut diagnostics: Vec<CreateWorkflowDiagnostic> = analysis
        .diagnostics
        .iter()
        .map(|diagnostic| CreateWorkflowDiagnostic {
            code: diagnostic.code,
            column: diagnostic.column,
            line: diagnostic.line,
            message: diagnostic.message.clone(),
        })
        .collect();
    let ok = analysis.ok && model_diagnostics.is_empty();
    diagnostics.extend(model_diagnostics);
    let causality_graph = bound_graph_of_analysis(&analysis);

    let inline_draft = if parsed.path.is_none() {
        let name = resolve_workflow_draft_name(
            parsed.name.as_deref().or(parsed
                .predecessor
                .as_ref()
                .and_then(|predecessor| predecessor.name.as_deref())),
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
    if let Some(draft) = &inline_draft
        && !script_inherited(parsed)
    {
        record_authored_workflow_draft(
            context,
            &AuthoredWorkflowDraft {
                path: &draft.path,
                source: script,
                tool_name: WorkflowDraftAuthoringTool::AmendWorkflow,
            },
        );
    }
    let script_path: Option<&str> = parsed
        .path
        .as_deref()
        .or(inline_draft.as_ref().map(|draft| draft.path.as_str()));
    let location = script_path.map(|script_path| WorkflowScriptLocation {
        kind: if parsed.path.is_none() {
            WorkflowScriptLocationKind::Draft
        } else {
            WorkflowScriptLocationKind::Path
        },
        described: describe_workflow_script_path(script_path, Some(cwd)),
        line_offset: parsed.script_line_offset.unwrap_or(0),
    });

    if !ok {
        let response = compile_failure_response(parsed, &diagnostics, location.as_ref());
        return to_value(CreateWorkflowOutput {
            diagnostics,
            ok,
            response,
            causality_graph,
            status: None,
            background_task_id: None,
            retuned: None,
            fill: None,
        });
    }

    let Some(port) = context.dynamic_workflow_run_port.as_ref() else {
        return to_value(CreateWorkflowOutput {
            diagnostics,
            ok,
            response: format!(
                "The revised workflow script compiled cleanly.\n\n{EXECUTION_UNAVAILABLE_NOTE}"
            ),
            causality_graph,
            status: None,
            background_task_id: None,
            retuned: None,
            fill: None,
        });
    };
    if !port.implements(DynamicWorkflowRunOptionalMethod::Amend) {
        return to_value(amend_unavailable_failure());
    }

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
    let subagent_model =
        parse_workflow_subagent_model(parsed.subagent_model.value_ref().map(String::as_str))?;
    let model_selections = script_model_selections(&model_bindings)?.map(|selections| {
        let mut record = JsRecord::new();
        for (name, selection) in selections {
            record.insert(name, selection);
        }
        record
    });
    let amended = port
        .amend(
            &DynamicWorkflowRunAmendRequest {
                script_text: script.to_string(),
                cwd: context.working_directory.clone(),
                predecessor_run_id: parsed.run_id.clone(),
                name: parsed.name.clone(),
                parent_session_id: Some(context.session_id.clone()),
                tool_call_id: Some(context.tool_call_id.clone()),
                phase_names,
                max_concurrency: parsed
                    .max_concurrency
                    .value_ref()
                    .map(|limit| *limit as f64),
                subagent_model,
                model_bindings: model_selections,
                script_path: script_path.map(str::to_string),
                phase_alongside,
                inherit_args: None,
                trace: resolve_trace_context(context),
            },
            &context.cancel,
        )
        .map_err(|error| match error {
            PortError::Cancelled(_) => failed(CoreErrorType::ToolCancelled, &error.to_string()),
            PortError::Unsupported { method } => failed(
                CoreErrorType::ToolExecutionFailed,
                &format!("{method} is not supported"),
            ),
            PortError::Failed { message, .. } => {
                failed(CoreErrorType::ToolExecutionFailed, &message)
            }
        })?;
    let (run_id, superseded_run_id) = match amended {
        DynamicWorkflowRunAmendResult::Amended {
            run_id,
            superseded_run_id,
        } => (run_id, superseded_run_id),
        DynamicWorkflowRunAmendResult::Refused { reason } => {
            let reason = serde_json::to_value(reason)
                .ok()
                .and_then(|reason| reason.as_str().map(str::to_string))
                .unwrap_or_default();
            return to_value(amend_refusal_for(&reason, &parsed.run_id));
        }
    };
    let superseded = match &superseded_run_id {
        None => format!(
            "Run {} had already settled; its finished work is imported as cache.",
            parsed.run_id
        ),
        Some(superseded) => format!(
            "Run {superseded} was still running: it has been stopped and superseded, and everything it finished before the stop is imported as cache. It will not send a notification of its own."
        ),
    };
    let started = if script_inherited(parsed) {
        format!(
            "The script of run {} started unchanged in the background as run {run_id}.",
            parsed.run_id
        )
    } else {
        format!("The revised script started in the background as run {run_id}.")
    };
    let default_concurrency =
        if port.implements(DynamicWorkflowRunOptionalMethod::DefaultConcurrency) {
            port.default_concurrency().ok()
        } else {
            None
        };
    let adjustments = context.input_adjustments.clone().map(Value::Object);
    let applied = read_applied_workflow_settings(adjustments.as_ref());
    let limit = parsed.max_concurrency.value_ref().copied();
    let describe_limit = || describe_workflow_concurrency_limit(limit, default_concurrency);
    let describe_model =
        || describe_workflow_subagent_model(parsed.subagent_model.value_ref().map(String::as_str));
    let describe_script_models = || describe_script_model_bindings(&model_bindings);
    let settings_sentences = describe_workflow_run_settings(WorkflowRunSettingsDescription {
        applied: &applied,
        default_concurrency,
        describe_limit: &describe_limit,
        describe_model: &describe_model,
        describe_script_models: Some(&describe_script_models),
    });
    to_value(CreateWorkflowOutput {
        diagnostics,
        ok,
        response: format!(
            "{superseded} {started} It is still running \u{2014} you will be notified with the final output when it completes. Do not wait for it or poll it with TaskOutput; continue with other work unless the user asked you to wait.{settings_sentences}{}",
            location
                .as_ref()
                .map_or(String::new(), workflow_amended_script_sentence)
        ),
        causality_graph,
        status: Some(CreateWorkflowStatus::Backgrounded),
        background_task_id: Some(run_id),
        retuned: None,
        fill: None,
    })
}

/// `prepareAmendWorkflowApproval(input)`.
fn prepare_amend_workflow_approval(input: &Value) -> ToolApprovalGate {
    let Ok(parsed) = zc_schema::zod3::parse(&amend_workflow_input_schema(), input) else {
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
        display: display_of_analysis(&analysis, Some(AMEND_WORKFLOW_TOOL_NAME)).map(Box::new),
    }
}

/// `formatAmendWorkflowModelContent(output)`.
fn format_amend_workflow_model_content(output: &Value) -> ModelMessageContent {
    match zc_schema::zod3::parse(&create_workflow_output_schema(), output) {
        Ok(parsed) => ModelMessageContent::Text(
            parsed
                .get("response")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        Err(_) => {
            ModelMessageContent::Text("AmendWorkflow returned an invalid result.".to_string())
        }
    }
}

fn has_script(resolved: &Map<String, Value>) -> bool {
    resolved
        .get("script")
        .is_some_and(|script| !script.is_null())
}

/// `amendWorkflowToolEntry`.
pub fn amend_workflow_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Revise an existing dynamic-workflow run with a new script: stop it if it is still running, import its finished work, and start the revision in the background".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: amend_workflow_input_json_schema(),
            output_schema: create_workflow_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "createWorkflow".to_string(),
                reason: "amendWorkflow.runConfirmation: user must confirm running the revised script".to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::None,
                needs_approval: true,
                pattern_sources: vec![ToolPermissionPatternSource::ToolName],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: Some(True),
                ask_options: Some(ToolAskOptions {
                    allow_always: ToolAskAllowAlways::Session,
                }),
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: AMEND_WORKFLOW_MODEL_BYTES,
                max_model_bytes: AMEND_WORKFLOW_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(AMEND_WORKFLOW_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: AMEND_WORKFLOW_TIMEOUT_MS,
                    max_ms: Some(AMEND_WORKFLOW_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: false,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message:
                    "AmendWorkflow typechecks synchronously and cannot be cancelled".to_string(),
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
            name: AMEND_WORKFLOW_TOOL_NAME.to_string(),
            description: Some(amend_workflow_tool_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(AMEND_WORKFLOW_TIMEOUT_MS),
            max_output_bytes: Some(AMEND_WORKFLOW_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: true,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        permission_capability_group: None,
        handler: Arc::new(amend_workflow_handler),
        resolve_model_contract: None,
        validate_input: Some(Arc::new(|input: &Value, _context| {
            match validate_amend_workflow_source(input) {
                Ok(()) => ToolInputValidationResult::Valid,
                Err(failure) => ToolInputValidationResult::Invalid(failure),
            }
        })),
        resolve_input: Some(Arc::new(|input: &Value, context| {
            if amend_workflow_needs_skill(input)
                && let Some(refused) = require_dynamic_workflow_skill(context, AMEND_WORKFLOW_TOOL_NAME)
            {
                return ToolInputResolutionResult::Failed(refused);
            }
            // Only a revision that will run a script gets the window's adjustable settings.
            with_workflow_adjustable_settings(
                resolve_amend_workflow_input(input, context),
                context,
                Some(&has_script),
            )
        })),
        apply_input_adjustments: Some(Arc::new(
            |input: &Value, adjustments: &Map<String, Value>, context| {
                apply_workflow_settings_adjustments(
                    input,
                    &Value::Object(adjustments.clone()),
                    context,
                    amend_workflow_error_code::SUBAGENT_MODEL,
                    &amend_workflow_input_schema(),
                )
            },
        )),
        format_model_content: Some(Arc::new(format_amend_workflow_model_content)),
        format_persisted_model_content: None,
        resolve_timeout_budget_ms: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: Some(Arc::new(prepare_amend_workflow_approval)),
        runtime_input_schema: Some(amend_workflow_input_schema()),
        runtime_output_schema: Some(create_workflow_output_schema()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> ToolExecutionContext {
        // No draft is written: the inputs use the `path` source, and the path is never read.
        ToolExecutionContext::new("call", "session", "work", "work", zc_rt::CancelToken::new())
    }

    #[test]
    fn an_absent_analyzer_answers_amend_unavailable() {
        let _guard = zc_dwf::install_scripted_workflow_script_analyzer(None);
        let input = serde_json::json!({ "run_id": "r", "path": "work/flow.ts", "script": "x" });
        let output = amend_workflow_handler(&input, &context()).expect("ok");
        assert_eq!(output["errorCode"], 21);
        assert_eq!(
            prepare_amend_workflow_approval(&input),
            ToolApprovalGate::Proceed
        );
    }

    #[test]
    fn a_revision_with_errors_leaves_the_run_untouched() {
        let _guard =
            zc_dwf::install_scripted_workflow_script_analyzer(Some(&zc_dwf::ANALYZE_PROBE_ANSWERS));
        let script = zc_dwf::ANALYZE_PROBE_ANSWERS[0].0;
        let input = serde_json::json!({ "run_id": "r", "path": "work/flow.ts", "script": script });
        let output = amend_workflow_handler(&input, &context()).expect("ok");
        // lanes/t14/amend_probe.ts, line amendTypeError (the original handler, same input).
        assert_eq!(
            output.to_string(),
            "{\"diagnostics\":[{\"code\":2322,\"column\":7,\"line\":1,\"message\":\"Type 'string' is not assignable to type 'number'.\"}],\"ok\":false,\"response\":\"The revised workflow script has errors:\\nflow.ts:L1:C7 Type 'string' is not assignable to type 'number'.\\n\\nNOTE: The workflow was NOT executed. The script file is flow.ts. Edit that file in place and resubmit with `path: \\\"flow.ts\\\"` \u{2014} do not paste the script inline again. Run r was not touched.\"}"
        );
        assert_eq!(
            prepare_amend_workflow_approval(&input),
            ToolApprovalGate::Proceed
        );
    }

    #[test]
    fn the_entry_declares_the_tool() {
        let entry = amend_workflow_tool_entry();
        assert_eq!(entry.metadata.name, "AmendWorkflow");
        assert!(entry.resolve_input.is_some());
    }
}
