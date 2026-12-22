//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/fill-workflow-hole.ts` (374 lines).
//!
//! FillWorkflowHole: supplies the body of a hole a running dynamic-workflow run is parked at.
//! An inline body is first written to a fill file (a workflow draft) so a rejection can be
//! edited in place; `port.fillHole` compiles the effective script, journals and resumes the
//! branch. A compile failure answers the diagnostics anchored to the fill file or the run's
//! draft; success answers the phases added and where the effective script now lives.
//!
//! Differences:
//! - A port without `fillHole` is a port whose `implements(FillHole)` is false.
//! - The analyzer is reached through `analyze_script` (ruling R-T14-1). After a successful fill
//!   an absent analyzer (`WorkflowHostUnavailable`) leaves `causalityGraph` out; in
//!   `prepareApproval` it asks without a display.
//! - The output is the contract struct `CreateWorkflowOutput` with its keys serialized in the
//!   original's object order (`fill`, `diagnostics`, `ok`, `response`, `causalityGraph`).
//! - A failed `getTask` while naming the fill file reads as no snapshot (the original's
//!   `.catch(() => undefined)`). A failed input `parse` or `fillHole` call is a `CoreError`.

use std::sync::Arc;

use serde_json::Value;
use zc_contracts::interfaces::dynamic_workflow_run_hole_port::{
    DynamicWorkflowRunFillHoleDiagnostic, FillWorkflowHoleResult,
};
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunFillHoleRequest, DynamicWorkflowRunOptionalMethod, DynamicWorkflowRunPort,
};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolAskAllowAlways, ToolAskOptions, ToolCancellationCleanup,
    ToolCancellationPolicy, ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource,
    ToolPermissionSpec, ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::create_workflow::{
    CreateWorkflowDiagnostic, CreateWorkflowFill, CreateWorkflowOutput,
};
use zc_contracts::tools::fill_workflow_hole::{
    FILL_WORKFLOW_HOLE_TOOL_NAME, FillWorkflowHoleInput, fill_workflow_hole_input_json_schema,
    fill_workflow_hole_input_schema, fill_workflow_hole_output_json_schema,
    fill_workflow_hole_output_schema,
};
use zc_contracts::tools::saved_workflow::SAVED_WORKFLOW_FILE_EXTENSION;

use crate::tool::handlers::create_workflow::resolve_trace_context;
use crate::tool::handlers::fill_workflow_hole_description::fill_workflow_hole_tool_description;
use crate::tool::handlers::fill_workflow_hole_resolve::{
    fill_workflow_hole_error_code as code, remember_rejected_fill,
    resolve_fill_workflow_hole_input, take_fill_preview, validate_fill_workflow_hole_source,
};
use crate::tool::handlers::list_workflow_runs::{
    failed, port_failure, to_ordered_value, to_value, wire,
};
use crate::tool::handlers::workflow_analysis_display::{
    bound_graph_of_analysis, display_of_analysis,
};
use crate::tool::handlers::workflow_draft_read_state::{
    AuthoredWorkflowDraft, WorkflowDraftAuthoringTool, record_authored_workflow_draft,
};
use crate::tool::handlers::workflow_drafts::{
    WriteWorkflowDraftInput, workflow_draft_slug, write_workflow_draft,
};
use crate::tool::handlers::workflow_run_introspection::workflow_run_not_found_failure;
use crate::tool::handlers::workflow_script_analysis::analyze_script;
use crate::tool::handlers::workflow_script_models::all_script_models_bound;
use crate::tool::handlers::workflow_script_path::describe_workflow_script_path;
use crate::tool::handlers::workflow_skill_gate::require_dynamic_workflow_skill;
use crate::tool::types::{
    ToolApprovalGate, ToolEntry, ToolError, ToolExecutionContext, ToolHandlerFailure,
    ToolInputResolutionResult, ToolMetadata,
};

pub use crate::tool::handlers::fill_workflow_hole_resolve::fill_workflow_hole_error_code;

const FILL_WORKFLOW_HOLE_TIMEOUT_MS: i64 = 15_000;
const FILL_WORKFLOW_HOLE_MODEL_BYTES: i64 = 24_000;

/// The original's object order of the output.
const OUTPUT_KEY_ORDER: [&str; 5] = ["fill", "diagnostics", "ok", "response", "causalityGraph"];

/// `fillUnavailableFailure()`.
fn fill_unavailable_failure() -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: code::FILL_UNAVAILABLE,
        message: "workflow_fill_unavailable: this session cannot fill workflow holes \u{2014} workflow execution is not available here. This is a capability gap, not a bad hole id.".to_string(),
    }
}

/// `fillRefusalFor(reason, message, runId)`.
fn fill_refusal_for(reason: &str, message: &str, run_id: &str) -> ToolHandlerFailure {
    match reason {
        "run_not_found" => workflow_run_not_found_failure(run_id),
        "hole_not_waiting" => ToolHandlerFailure {
            result: false,
            error_code: code::HOLE_NOT_WAITING,
            message: format!("hole_not_waiting: {message}"),
        },
        "fill_ids_unstable" => ToolHandlerFailure {
            result: false,
            error_code: code::IDS_UNSTABLE,
            message: format!(
                "fill_ids_unstable: {message} This is a host fault, not a problem with your body: the hole is still waiting. Report it to the user rather than rewriting the body."
            ),
        },
        _ => ToolHandlerFailure {
            result: false,
            error_code: code::HOLE_NOT_WAITING,
            message: format!("workflow_fill_refused: {message} (reason: {reason})"),
        },
    }
}

/// `FillFileLocation`.
enum FillFileKind {
    Draft,
    Path,
}

struct FillFileLocation {
    kind: FillFileKind,
    described: String,
}

/// `path.basename(p, ext)`.
fn basename_without(path: &str, extension: &str) -> String {
    let base = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    match base.strip_suffix(extension) {
        Some(stem) if !stem.is_empty() => stem.to_string(),
        _ => base.to_string(),
    }
}

/// `writeFillFile(parsed, body, port, cwd)`.
fn write_fill_file(
    parsed: &FillWorkflowHoleInput,
    body: &str,
    port: &dyn DynamicWorkflowRunPort,
    cwd: Option<&str>,
) -> Option<String> {
    let draft_path = parsed
        .hole
        .as_ref()
        .and_then(|hole| hole.draft_path.as_deref());
    let run_slug = match draft_path {
        Some(draft_path) => basename_without(draft_path, SAVED_WORKFLOW_FILE_EXTENSION),
        None => {
            let snapshot = port.get_task(&parsed.run_id).ok().flatten();
            let label = snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.name.clone().or(snapshot.description.clone()))
                .unwrap_or_else(|| "workflow".to_string());
            workflow_draft_slug(&label)
        }
    };
    let hole_slug = workflow_draft_slug(
        parsed
            .hole
            .as_ref()
            .map_or(parsed.hole_id.as_str(), |hole| hole.name.as_str()),
    );
    write_workflow_draft(&WriteWorkflowDraftInput {
        cwd,
        name: &format!("{run_slug}.{hole_slug}"),
        source: body,
    })
    .map(|written| written.path)
}

/// `formatFillDiagnosticLines(diagnostics, fillFile, draftFile)`.
fn format_fill_diagnostic_lines(
    diagnostics: &[DynamicWorkflowRunFillHoleDiagnostic],
    fill_file: Option<&str>,
    draft_file: Option<&str>,
) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| {
            let anchor = if diagnostic.in_fill {
                fill_file
            } else {
                draft_file
            };
            let place = format!("L{}:C{}", diagnostic.line, diagnostic.column);
            match anchor {
                None => format!("{place} {}", diagnostic.message),
                Some(anchor) => format!("{anchor}:{place} {}", diagnostic.message),
            }
        })
        .collect()
}

/// `fillBlock(parsed)`.
fn fill_block(parsed: &FillWorkflowHoleInput) -> CreateWorkflowFill {
    let hole = parsed.hole.as_ref();
    CreateWorkflowFill {
        site_id: parsed.hole_id.clone(),
        name: hole.map_or_else(|| parsed.hole_id.clone(), |hole| hole.name.clone()),
        draft_path: hole.and_then(|hole| hole.draft_path.clone()),
        line: hole.and_then(|hole| hole.line),
    }
}

/// `compileFailureResponse(parsed, diagnostics, fillFile, cwd)`.
fn compile_failure_response(
    parsed: &FillWorkflowHoleInput,
    diagnostics: &[DynamicWorkflowRunFillHoleDiagnostic],
    fill_file: Option<&FillFileLocation>,
    cwd: &str,
) -> String {
    let lead = match fill_file {
        None => "The fill could not be saved to a file; fix the body below and resubmit it inline."
            .to_string(),
        Some(FillFileLocation {
            kind: FillFileKind::Draft,
            described,
        }) => format!(
            "The fill is saved at {described}. Edit that file in place and resubmit with `path`; do not paste it inline again."
        ),
        Some(FillFileLocation {
            kind: FillFileKind::Path,
            described,
        }) => format!(
            "The fill file is {described}. Edit that file in place and resubmit with `path`."
        ),
    };
    let draft_file = parsed
        .hole
        .as_ref()
        .and_then(|hole| hole.draft_path.as_deref())
        .map(|draft| describe_workflow_script_path(draft, Some(cwd)));
    let outside_fill = diagnostics.iter().any(|diagnostic| !diagnostic.in_fill);
    let mut lines = vec![lead, "The effective script does not compile:".to_string()];
    lines.extend(format_fill_diagnostic_lines(
        diagnostics,
        fill_file.map(|file| file.described.as_str()),
        draft_file.as_deref(),
    ));
    if outside_fill {
        let draft = match &draft_file {
            None => String::new(),
            Some(draft) => format!(" ({draft} as the run launched it)"),
        };
        lines.push(format!(
            "The lines outside the fill are in the run's recorded script{draft}: this tool cannot change them, and editing the draft on disk does not change what the fill is compiled into. Fix them with AmendWorkflow (pass the corrected script, or its `path`); the revised run will reach the hole and ask again."
        ));
    }
    lines.push(String::new());
    lines.push(format!(
        "NOTE: Nothing was spliced or journaled \u{2014} hole {} of run {} is still waiting for its body.",
        parsed.hole_id, parsed.run_id
    ));
    lines.join("\n")
}

fn output(value: &CreateWorkflowOutput) -> Result<Value, ToolError> {
    to_ordered_value(value, &OUTPUT_KEY_ORDER)
}

fn empty_output(fill: CreateWorkflowFill, ok: bool, response: String) -> CreateWorkflowOutput {
    CreateWorkflowOutput {
        diagnostics: Vec::new(),
        ok,
        response,
        causality_graph: None,
        status: None,
        background_task_id: None,
        retuned: None,
        fill: Some(fill),
    }
}

/// `fillWorkflowHoleHandler(input, context)`.
fn fill_workflow_hole_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed: FillWorkflowHoleInput =
        zc_schema::zod3::parse(&fill_workflow_hole_input_schema(), input)
            .map_err(|error| failed(&error.to_string()))
            .and_then(|value| {
                serde_json::from_value(value).map_err(|error| failed(&error.to_string()))
            })?;
    let Some(port) = context.dynamic_workflow_run_port.as_deref() else {
        return to_value(fill_unavailable_failure());
    };
    if !port.implements(DynamicWorkflowRunOptionalMethod::FillHole) {
        return to_value(fill_unavailable_failure());
    }
    let Some(body) = parsed.script.clone() else {
        return to_value(ToolHandlerFailure {
            result: false,
            error_code: code::BODY_UNAVAILABLE,
            message: "workflow_fill_body_unavailable: the call reached the handler without a resolved body. Pass `script` or `path`. Nothing was filled.".to_string(),
        });
    };
    let cwd = context.working_directory.as_str();
    let cwd_option = Some(cwd);

    let fill_file = match &parsed.path {
        None => {
            let written = write_fill_file(&parsed, &body, port, cwd_option);
            written.map(|written| {
                record_authored_workflow_draft(
                    context,
                    &AuthoredWorkflowDraft {
                        path: &written,
                        source: &body,
                        tool_name: WorkflowDraftAuthoringTool::FillWorkflowHole,
                    },
                );
                FillFileLocation {
                    kind: FillFileKind::Draft,
                    described: describe_workflow_script_path(&written, Some(cwd)),
                }
            })
        }
        Some(path) => Some(FillFileLocation {
            kind: FillFileKind::Path,
            described: describe_workflow_script_path(path, Some(cwd)),
        }),
    };

    let result = port
        .fill_hole(&DynamicWorkflowRunFillHoleRequest {
            run_id: parsed.run_id.clone(),
            hole_id: parsed.hole_id.clone(),
            body: body.clone(),
            parent_session_id: Some(context.session_id.clone()),
            tool_call_id: Some(context.tool_call_id.clone()),
            trace: resolve_trace_context(context),
        })
        .map_err(port_failure)?;

    match result {
        FillWorkflowHoleResult::Refused {
            reason,
            message,
            diagnostics,
        } => {
            let reason = wire(&reason);
            if reason != "compile_failed" {
                return to_value(fill_refusal_for(&reason, &message, &parsed.run_id));
            }
            remember_rejected_fill(
                Some(context.session_id.as_str()),
                &parsed.run_id,
                &parsed.hole_id,
                &body,
            );
            let diagnostics = diagnostics.unwrap_or_default();
            let mut answer = empty_output(
                fill_block(&parsed),
                false,
                compile_failure_response(&parsed, &diagnostics, fill_file.as_ref(), cwd),
            );
            answer.diagnostics = diagnostics
                .iter()
                .map(|diagnostic| CreateWorkflowDiagnostic {
                    code: diagnostic.code,
                    column: diagnostic.column,
                    line: diagnostic.line,
                    message: diagnostic.message.clone(),
                })
                .collect();
            output(&answer)
        }
        FillWorkflowHoleResult::Filled {
            phases_added,
            script_path,
            script_text,
        } => {
            let causality_graph = analyze_script(&script_text)
                .ok()
                .and_then(|analysis| bound_graph_of_analysis(&analysis));
            let hole_name = parsed
                .hole
                .as_ref()
                .map_or(parsed.hole_id.as_str(), |hole| hole.name.as_str());
            let phases = if phases_added.is_empty() {
                "It added no phases.".to_string()
            } else {
                format!(
                    "It added the phase{} {}.",
                    if phases_added.len() == 1 { "" } else { "s" },
                    phases_added.join(", ")
                )
            };
            let draft = match &script_path {
                None => "The run has no draft file, so a later revision must pass the whole script to AmendWorkflow.".to_string(),
                Some(script_path) => format!(
                    "The run's draft {} now holds the effective script: edit that file and pass `path` to AmendWorkflow for any later revision.",
                    describe_workflow_script_path(script_path, Some(cwd))
                ),
            };
            let mut answer = empty_output(
                fill_block(&parsed),
                true,
                format!(
                    "The fill joined run {} at hole \"{hole_name}\" ({}); the branch parked there has resumed and the run keeps going in the background. {phases} {draft} Do not wait for the run or poll it with TaskOutput; you will be notified when it completes.",
                    parsed.run_id, parsed.hole_id
                ),
            );
            answer.causality_graph = causality_graph;
            output(&answer)
        }
    }
}

/// `prepareFillWorkflowHoleApproval(input)`.
fn prepare_fill_workflow_hole_approval(input: &Value) -> ToolApprovalGate {
    let ask = ToolApprovalGate::Ask { display: None };
    let Some(parsed) = zc_schema::zod3::parse(&fill_workflow_hole_input_schema(), input)
        .ok()
        .and_then(|value| serde_json::from_value::<FillWorkflowHoleInput>(value).ok())
    else {
        return ask;
    };
    let Some(script) = parsed.script.as_deref() else {
        return ask;
    };
    let Some(preview) = take_fill_preview(&parsed.run_id, &parsed.hole_id, script) else {
        return ask;
    };
    let Ok(analysis) = analyze_script(&preview.effective_script) else {
        return ask;
    };
    if !analysis.ok || !all_script_models_bound(&analysis, &preview.model_bindings) {
        return ToolApprovalGate::Proceed;
    }
    ToolApprovalGate::Ask {
        display: display_of_analysis(&analysis, Some(FILL_WORKFLOW_HOLE_TOOL_NAME)).map(Box::new),
    }
}

/// `formatFillWorkflowHoleModelContent(output)`.
fn format_fill_workflow_hole_model_content(output: &Value) -> ModelMessageContent {
    match zc_schema::zod3::parse(&fill_workflow_hole_output_schema(), output) {
        Ok(parsed) => ModelMessageContent::Text(
            parsed
                .get("response")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        Err(_) => {
            ModelMessageContent::Text("FillWorkflowHole returned an invalid result.".to_string())
        }
    }
}

/// `fillWorkflowHoleToolEntry`.
pub fn fill_workflow_hole_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Supply the body of a hole a running dynamic-workflow run is waiting at, so the parked branch resumes".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: fill_workflow_hole_input_json_schema(),
            output_schema: fill_workflow_hole_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "createWorkflow".to_string(),
                reason: "fillWorkflowHole.runConfirmation: user must confirm the body that joins the running script".to_string(),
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
                max_inline_bytes: FILL_WORKFLOW_HOLE_MODEL_BYTES,
                max_model_bytes: FILL_WORKFLOW_HOLE_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(FILL_WORKFLOW_HOLE_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: FILL_WORKFLOW_HOLE_TIMEOUT_MS,
                    max_ms: Some(FILL_WORKFLOW_HOLE_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: false,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: "FillWorkflowHole compiles the effective script synchronously and cannot be cancelled".to_string(),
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
            name: FILL_WORKFLOW_HOLE_TOOL_NAME.to_string(),
            description: Some(fill_workflow_hole_tool_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(FILL_WORKFLOW_HOLE_TIMEOUT_MS),
            max_output_bytes: Some(FILL_WORKFLOW_HOLE_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: true,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        permission_capability_group: None,
        handler: Arc::new(fill_workflow_hole_handler),
        resolve_model_contract: None,
        validate_input: Some(Arc::new(|input: &Value, _context| {
            validate_fill_workflow_hole_source(input)
        })),
        resolve_input: Some(Arc::new(|input: &Value, context| {
            if let Some(refused) = require_dynamic_workflow_skill(context, FILL_WORKFLOW_HOLE_TOOL_NAME)
            {
                return ToolInputResolutionResult::Failed(refused);
            }
            resolve_fill_workflow_hole_input(input, context)
        })),
        apply_input_adjustments: None,
        format_model_content: Some(Arc::new(format_fill_workflow_hole_model_content)),
        format_persisted_model_content: None,
        resolve_timeout_budget_ms: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: Some(Arc::new(prepare_fill_workflow_hole_approval)),
        runtime_input_schema: Some(fill_workflow_hole_input_schema()),
        runtime_output_schema: Some(fill_workflow_hole_output_schema()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_contracts::interfaces::dynamic_workflow_run_hole_port::DynamicWorkflowRunFillHoleRefusalReason;

    use super::*;
    use crate::tool::handlers::list_workflow_runs::test_port::ScriptedPort;

    fn run(answer: FillWorkflowHoleResult) -> Value {
        // `path` is given, so no fill file is written.
        let context = ScriptedPort {
            fill_hole: Some(answer),
            ..Default::default()
        }
        .context();
        let input = json!({ "run_id": "r1", "hole_id": "h1", "script": "return 1;",
                            "path": "work/fill.ts",
                            "hole": { "name": "fix", "type": "number",
                                      "draft_path": "work/.zcode/workflow-drafts/flow.dwf.ts",
                                      "line": 4, "owned_by_this_session": true } });
        fill_workflow_hole_handler(&input, &context).expect("ok")
    }

    /// lanes/t7/saved_workflows_probe.ts, lines `fwh*`.
    #[test]
    fn the_fill_answers_as_the_original() {
        let _guard = zc_dwf::install_scripted_workflow_script_analyzer(None);
        let filled = run(FillWorkflowHoleResult::Filled {
            phases_added: vec!["a".to_string(), "b".to_string()],
            script_path: None,
            script_text: "x".to_string(),
        });
        assert_eq!(
            filled.to_string(),
            "{\"fill\":{\"siteId\":\"h1\",\"name\":\"fix\",\"draftPath\":\"work/.zcode/workflow-drafts/flow.dwf.ts\",\"line\":4},\"diagnostics\":[],\"ok\":true,\"response\":\"The fill joined run r1 at hole \\\"fix\\\" (h1); the branch parked there has resumed and the run keeps going in the background. It added the phases a, b. The run has no draft file, so a later revision must pass the whole script to AmendWorkflow. Do not wait for the run or poll it with TaskOutput; you will be notified when it completes.\"}"
        );
        let refused = run(FillWorkflowHoleResult::Refused {
            reason: DynamicWorkflowRunFillHoleRefusalReason::FillIdsUnstable,
            message: "ids moved.".to_string(),
            diagnostics: None,
        });
        assert_eq!(refused["errorCode"], 35);
        assert_eq!(
            refused["message"],
            "fill_ids_unstable: ids moved. This is a host fault, not a problem with your body: the hole is still waiting. Report it to the user rather than rewriting the body."
        );
        let rejected = run(FillWorkflowHoleResult::Refused {
            reason: DynamicWorkflowRunFillHoleRefusalReason::CompileFailed,
            message: "no.".to_string(),
            diagnostics: Some(vec![
                DynamicWorkflowRunFillHoleDiagnostic {
                    line: 1,
                    column: 2,
                    message: "bad".to_string(),
                    code: 1,
                    in_fill: true,
                },
                DynamicWorkflowRunFillHoleDiagnostic {
                    line: 9,
                    column: 1,
                    message: "worse".to_string(),
                    code: 2,
                    in_fill: false,
                },
            ]),
        });
        assert_eq!(rejected["ok"], false);
        assert_eq!(
            rejected["response"],
            "The fill file is fill.ts. Edit that file in place and resubmit with `path`.\nThe effective script does not compile:\nfill.ts:L1:C2 bad\n.zcode/workflow-drafts/flow.dwf.ts:L9:C1 worse\nThe lines outside the fill are in the run's recorded script (.zcode/workflow-drafts/flow.dwf.ts as the run launched it): this tool cannot change them, and editing the draft on disk does not change what the fill is compiled into. Fix them with AmendWorkflow (pass the corrected script, or its `path`); the revised run will reach the hole and ask again.\n\nNOTE: Nothing was spliced or journaled \u{2014} hole h1 of run r1 is still waiting for its body."
        );
    }

    /// A run port whose `getTask` throws `new Error("port down")` (`Some`) or resolves
    /// `undefined` (`None`); every other method is unused.
    struct TaskPort(Option<&'static str>);

    impl zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunPort for TaskPort {
        fn implements(
            &self,
            _method: zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunOptionalMethod,
        ) -> bool {
            false
        }
        fn submit(
            &self,
            _request: &zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSubmitRequest,
            _cancel: &zc_rt::CancelToken,
        ) -> Result<
            zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSubmitResult,
            zc_contracts::interfaces::session_port::PortError,
        > {
            Err(zc_contracts::interfaces::session_port::PortError::Unsupported { method: "submit" })
        }
        fn get_task(
            &self,
            _task_id: &str,
        ) -> Result<
            Option<zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSnapshot>,
            zc_contracts::interfaces::session_port::PortError,
        > {
            match self.0 {
                Some(message) => Err(zc_contracts::interfaces::session_port::PortError::failed(
                    message,
                )),
                None => Ok(None),
            }
        }
        fn wait_for_task(
            &self,
            _task_id: &str,
            _cancel: &zc_rt::CancelToken,
        ) -> Result<
            Option<zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSnapshot>,
            zc_contracts::interfaces::session_port::PortError,
        > {
            Ok(None)
        }
        fn cancel(
            &self,
            _run_id: &str,
            _initiator: Option<
                &zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunCancelInitiator,
            >,
        ) -> Result<bool, zc_contracts::interfaces::session_port::PortError> {
            Ok(false)
        }
        fn list_events(
            &self,
            _run_id: &str,
            _options: &zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunEventPage,
        ) -> Result<
            zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunEventsResult,
            zc_contracts::interfaces::session_port::PortError,
        > {
            Err(
                zc_contracts::interfaces::session_port::PortError::Unsupported {
                    method: "listEvents",
                },
            )
        }
    }

    /// lanes/t14/fill_resolve_probe.ts: a throwing `getTask` makes the original's resolveInput
    /// reject with `Error: port down`; one resolving `undefined` answers `run_not_found` (code 2).
    #[test]
    fn a_throwing_get_task_rejects_as_the_original() {
        use crate::tool::handlers::fill_workflow_hole_resolve::try_resolve_fill_workflow_hole_input;
        use crate::tool::types::{ToolInputResolutionContext, ToolInputResolutionResult};
        let input = json!({ "run_id": "r1", "hole_id": "h1", "script": "return 1;" });
        let context = |port: TaskPort| ToolInputResolutionContext {
            working_directory: Some("work".to_string()),
            session_id: Some("s".to_string()),
            dynamic_workflow_run_port: Some(std::sync::Arc::new(port)),
            ..Default::default()
        };
        let Err(error) =
            try_resolve_fill_workflow_hole_input(&input, &context(TaskPort(Some("port down"))))
        else {
            panic!("rejects");
        };
        assert_eq!(
            error,
            zc_contracts::interfaces::session_port::PortError::failed("port down")
        );
        let Ok(ToolInputResolutionResult::Failed(failure)) =
            try_resolve_fill_workflow_hole_input(&input, &context(TaskPort(None)))
        else {
            panic!("fails");
        };
        assert_eq!(failure.error_code, 2);
        assert_eq!(
            failure.message,
            "run_not_found: no workflow run with ID r1 exists for this project. Use ListWorkflowRuns to see the runs that do. Nothing was filled: `run_id` pointed at a run that does not exist \u{2014} take it from the hole notification or from ListWorkflowRuns."
        );
    }

    #[test]
    fn exactly_one_body_source_is_accepted() {
        use crate::tool::types::ToolInputValidationResult;
        let base = json!({ "run_id": "r", "hole_id": "h" });
        assert!(matches!(
            validate_fill_workflow_hole_source(&base),
            ToolInputValidationResult::Invalid(_)
        ));
        let mut one = base;
        one["script"] = json!("x");
        assert!(matches!(
            validate_fill_workflow_hole_source(&one),
            ToolInputValidationResult::Valid
        ));
    }
}
