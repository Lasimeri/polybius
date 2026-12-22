//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/save-workflow.ts` (320 lines).
//!
//! SaveWorkflow: typechecks a dynamic-workflow script and, once the user confirms, writes it
//! with its metadata block as a reusable saved definition (project or global scope).
//! `resolveInput` gates on the skill, reads a `script_path` source, and pins the target path,
//! the overwrite flag and any shadowing so the confirmation shows them; the handler analyses
//! again and writes.
//!
//! Differences:
//! - The analyzer is reached through `analyze_script` (ruling R-T14-1). The original's analyzer
//!   is in-process and cannot be absent, so SaveWorkflow has no failure for that; when no
//!   analyzer is installed (`WorkflowHostUnavailable`) the handler fails with a `CoreError`
//!   "workflow execution is not available here" (the create and amend families' wording), and
//!   `prepareApproval` proceeds (as AmendWorkflow's).
//! - The output's keys are serialized in the original's object order (`to_ordered_value`); the
//!   resolved input is the parsed input object with `script`, `path`, `overwrite` and
//!   `shadowing` set in the original's spread order.
//! - A failed input `parse`, a failed write and the unresolved-script throw are `CoreError`s.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolAskAllowAlways, ToolAskOptions, ToolCancellationCleanup,
    ToolCancellationPolicy, ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource,
    ToolPermissionSpec, ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::create_workflow::CreateWorkflowDiagnostic;
use zc_contracts::tools::save_workflow::{
    SAVE_WORKFLOW_SENTINEL_IN_SCRIPT_ERROR, SAVE_WORKFLOW_SOURCE_ERROR, SAVE_WORKFLOW_TOOL_NAME,
    SaveWorkflowInput, SaveWorkflowOutput, save_workflow_input_json_schema,
    save_workflow_input_schema, save_workflow_output_json_schema, save_workflow_output_schema,
};
use zc_contracts::tools::saved_workflow::{
    SAVED_WORKFLOW_MAX_NAME_CHARS, SavedWorkflowMeta, SavedWorkflowScope,
    is_valid_saved_workflow_name,
};

use crate::tool::handlers::list_workflow_runs::{failed, to_ordered_value};
use crate::tool::handlers::save_workflow_description::save_workflow_tool_description;
use crate::tool::handlers::saved_workflows::{
    FindSavedWorkflowShadowingOptions, SAVED_WORKFLOW_SENTINEL, SaveSavedWorkflowOptions,
    SavedWorkflowLookupOptions, find_saved_workflow_shadowing, save_saved_workflow,
    saved_workflow_exists, saved_workflow_path, saved_workflow_root,
};
use crate::tool::handlers::workflow_path_source::{
    ReadWorkflowScriptFileOptions, WorkflowScriptFileResult, read_workflow_script_file,
};
use crate::tool::handlers::workflow_script_analysis::analyze_script;
use crate::tool::handlers::workflow_skill_gate::require_dynamic_workflow_skill;
use crate::tool::types::{
    ToolApprovalGate, ToolEntry, ToolError, ToolExecutionContext, ToolHandlerFailure,
    ToolInputResolutionResult, ToolInputValidationResult, ToolMetadata,
};

const SAVE_WORKFLOW_TIMEOUT_MS: i64 = 15_000;
const SAVE_WORKFLOW_MODEL_BYTES: i64 = 24_000;
const SAVE_WORKFLOW_FAILURE_CODE: i64 = 400;

const DIAGNOSTICS_NOT_SAVED_NOTE: &str =
    "NOTE: Nothing was saved \u{2014} fix the errors above and call the tool again.";

/// The original's object order of the output.
const OUTPUT_KEY_ORDER: [&str; 7] = [
    "name",
    "scope",
    "path",
    "diagnostics",
    "ok",
    "overwritten",
    "response",
];

fn parse_input(input: &Value) -> Option<(Map<String, Value>, SaveWorkflowInput)> {
    let parsed = zc_schema::zod3::parse(&save_workflow_input_schema(), input).ok()?;
    let model = serde_json::from_value(parsed.clone()).ok()?;
    match parsed {
        Value::Object(map) => Some((map, model)),
        _ => None,
    }
}

/// `toMeta(parsed)`.
fn to_meta(parsed: &SaveWorkflowInput) -> SavedWorkflowMeta {
    SavedWorkflowMeta {
        description: parsed.description.clone(),
        when_to_use: parsed.when_to_use.clone(),
        args: parsed.args.clone(),
    }
}

fn save_failure(message: String) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: SAVE_WORKFLOW_FAILURE_CODE,
        message,
    }
}

/// `validateSaveWorkflowInput(input)`.
fn validate_save_workflow_input(input: &Value) -> ToolInputValidationResult {
    let Some((_, parsed)) = parse_input(input) else {
        return ToolInputValidationResult::Valid;
    };

    if !is_valid_saved_workflow_name(&parsed.name) {
        return ToolInputValidationResult::Invalid(save_failure(format!(
            "'{}' is not a usable workflow name: names may only contain letters, digits, '.', '-' and '_', and must be 1-{SAVED_WORKFLOW_MAX_NAME_CHARS} characters.",
            parsed.name
        )));
    }

    if parsed.script.is_some() == parsed.script_path.is_some() {
        return ToolInputValidationResult::Invalid(save_failure(
            SAVE_WORKFLOW_SOURCE_ERROR.to_string(),
        ));
    }

    if parsed.script.as_deref().is_some_and(|script| {
        script
            .trim_start_matches(zc_json::number::is_js_whitespace)
            .starts_with(SAVED_WORKFLOW_SENTINEL)
    }) {
        return ToolInputValidationResult::Invalid(save_failure(
            SAVE_WORKFLOW_SENTINEL_IN_SCRIPT_ERROR.to_string(),
        ));
    }

    ToolInputValidationResult::Valid
}

/// `resolveSaveWorkflowInput(input, cwd)`.
fn resolve_save_workflow_input(input: &Value, cwd: &str) -> ToolInputResolutionResult {
    let Some((mut resolved, parsed)) = parse_input(input) else {
        return ToolInputResolutionResult::Resolved {
            input: input.clone(),
        };
    };

    let mut script = parsed.script.clone();
    if let Some(script_path) = &parsed.script_path {
        match read_workflow_script_file(&ReadWorkflowScriptFileOptions {
            cwd,
            input_path: script_path,
            parse_frontmatter: None,
        }) {
            WorkflowScriptFileResult::Failed { message } => {
                return ToolInputResolutionResult::Failed(save_failure(message));
            }
            WorkflowScriptFileResult::Ok { file } => script = Some(file.script),
        }
    }

    let scope = parsed.scope;
    let name = parsed.name.as_str();
    let shadowing = find_saved_workflow_shadowing(&FindSavedWorkflowShadowingOptions {
        cwd,
        name,
        scope,
        home_dir: None,
    });
    if let Some(script) = script {
        resolved.insert("script".to_string(), Value::String(script));
    }
    resolved.insert(
        "path".to_string(),
        Value::String(saved_workflow_path(
            &saved_workflow_root(cwd, scope, None),
            name,
        )),
    );
    resolved.insert(
        "overwrite".to_string(),
        Value::Bool(saved_workflow_exists(&SavedWorkflowLookupOptions {
            cwd,
            name,
            scope: Some(scope),
            home_dir: None,
        })),
    );
    if let Some(shadowing) = shadowing {
        match serde_json::to_value(shadowing) {
            Ok(shadowing) => {
                resolved.insert("shadowing".to_string(), shadowing);
            }
            Err(error) => {
                return ToolInputResolutionResult::Failed(save_failure(error.to_string()));
            }
        }
    }
    ToolInputResolutionResult::Resolved {
        input: Value::Object(resolved),
    }
}

/// `saveWorkflowHandler(input, context)`.
fn save_workflow_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed: SaveWorkflowInput = zc_schema::zod3::parse(&save_workflow_input_schema(), input)
        .map_err(|error| failed(&error.to_string()))
        .and_then(|value| {
            serde_json::from_value(value).map_err(|error| failed(&error.to_string()))
        })?;
    let cwd = if context.working_directory.is_empty() {
        "."
    } else {
        context.working_directory.as_str()
    };
    save_workflow_output(&parsed, cwd, None)
}

/// The handler's body for `cwd`; `home_dir` `None` is the real home directory.
fn save_workflow_output(
    parsed: &SaveWorkflowInput,
    cwd: &str,
    home_dir: Option<&str>,
) -> Result<Value, ToolError> {
    let scope = parsed.scope;
    let path = parsed.path.clone().unwrap_or_else(|| {
        saved_workflow_path(&saved_workflow_root(cwd, scope, None), &parsed.name)
    });
    let Some(script) = parsed.script.as_deref() else {
        return Err(failed(
            "SaveWorkflow handler received input without a resolved script",
        ));
    };

    let analysis =
        analyze_script(script).map_err(|_| failed("workflow execution is not available here"))?;
    let diagnostics: Vec<CreateWorkflowDiagnostic> = analysis
        .diagnostics
        .iter()
        .map(|diagnostic| CreateWorkflowDiagnostic {
            code: diagnostic.code,
            column: diagnostic.column,
            line: diagnostic.line,
            message: diagnostic.message.clone(),
        })
        .collect();
    let ok = analysis.ok;
    if !ok {
        let mut lines = vec!["The workflow script has errors:".to_string()];
        lines.extend(diagnostics.iter().map(|diagnostic| {
            format!(
                "L{}:C{} {}",
                diagnostic.line, diagnostic.column, diagnostic.message
            )
        }));
        lines.push(String::new());
        lines.push(DIAGNOSTICS_NOT_SAVED_NOTE.to_string());
        return to_ordered_value(
            &SaveWorkflowOutput {
                diagnostics,
                ok,
                response: lines.join("\n"),
                name: parsed.name.clone(),
                scope,
                path,
                overwritten: None,
            },
            &OUTPUT_KEY_ORDER,
        );
    }

    let meta = to_meta(parsed);
    let written = save_saved_workflow(&SaveSavedWorkflowOptions {
        cwd,
        name: &parsed.name,
        meta: &meta,
        script,
        scope: Some(scope),
        home_dir,
    })
    .map_err(|message| failed(&message))?;

    let is_global = written.scope == SavedWorkflowScope::Global;
    let name = &parsed.name;
    let first = match (written.overwritten, is_global) {
        (true, true) => format!(
            "Replaced the saved global workflow '{name}' at {}.",
            written.path
        ),
        (true, false) => format!("Replaced the saved workflow '{name}' at {}.", written.path),
        (false, true) => format!("Saved global workflow '{name}' to {}.", written.path),
        (false, false) => format!("Saved the workflow '{name}' to {}.", written.path),
    };
    to_ordered_value(
        &SaveWorkflowOutput {
            diagnostics,
            ok,
            response: [
                first,
                format!("Run it with CreateWorkflow using `saved: {{ name: \"{name}\" }}`."),
            ]
            .join(" "),
            name: name.clone(),
            scope: written.scope,
            path: written.path,
            overwritten: Some(written.overwritten),
        },
        &OUTPUT_KEY_ORDER,
    )
}

/// `prepareSaveWorkflowApproval(input)`.
fn prepare_save_workflow_approval(input: &Value) -> ToolApprovalGate {
    let Some(script) = parse_input(input).and_then(|(_, parsed)| parsed.script) else {
        return ToolApprovalGate::Proceed;
    };
    match analyze_script(&script) {
        Ok(analysis) if analysis.ok => ToolApprovalGate::Ask { display: None },
        _ => ToolApprovalGate::Proceed,
    }
}

/// `formatSaveWorkflowModelContent(output)`.
fn format_save_workflow_model_content(output: &Value) -> ModelMessageContent {
    match zc_schema::zod3::parse(&save_workflow_output_schema(), output) {
        Ok(parsed) => ModelMessageContent::Text(
            parsed
                .get("response")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        Err(_) => ModelMessageContent::Text("SaveWorkflow returned an invalid result.".to_string()),
    }
}

/// `saveWorkflowToolEntry`.
pub fn save_workflow_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Typecheck a dynamic-workflow script and, once confirmed, save it into the project as a reusable definition".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: save_workflow_input_json_schema(),
            output_schema: save_workflow_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "saveWorkflow".to_string(),
                reason: "saveWorkflow.confirmation: user must confirm writing the workflow into the project".to_string(),
                risk_level: RiskLevel::Medium,
                side_effect_scope: ToolSideEffectScope::Workspace,
                needs_approval: true,
                pattern_sources: vec![ToolPermissionPatternSource::ToolName],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: Some(True),
                ask_options: Some(ToolAskOptions {
                    allow_always: ToolAskAllowAlways::No,
                }),
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: SAVE_WORKFLOW_MODEL_BYTES,
                max_model_bytes: SAVE_WORKFLOW_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(SAVE_WORKFLOW_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: SAVE_WORKFLOW_TIMEOUT_MS,
                    max_ms: Some(SAVE_WORKFLOW_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: false,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message:
                    "SaveWorkflow typechecks and writes synchronously and cannot be cancelled"
                        .to_string(),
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
            name: SAVE_WORKFLOW_TOOL_NAME.to_string(),
            description: Some(save_workflow_tool_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: false,
            destructive: false,
            concurrent_safe: false,
            requires_user_interaction: None,
            timeout_ms: Some(SAVE_WORKFLOW_TIMEOUT_MS),
            max_output_bytes: Some(SAVE_WORKFLOW_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Workspace,
            risk_level: RiskLevel::Medium,
            needs_approval: true,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        permission_capability_group: None,
        handler: Arc::new(save_workflow_handler),
        resolve_model_contract: None,
        validate_input: Some(Arc::new(|input: &Value, _context| {
            validate_save_workflow_input(input)
        })),
        resolve_input: Some(Arc::new(|input: &Value, context| {
            if let Some(refused) = require_dynamic_workflow_skill(context, SAVE_WORKFLOW_TOOL_NAME) {
                return ToolInputResolutionResult::Failed(refused);
            }
            resolve_save_workflow_input(input, context.working_directory.as_deref().unwrap_or("."))
        })),
        apply_input_adjustments: None,
        format_model_content: Some(Arc::new(format_save_workflow_model_content)),
        format_persisted_model_content: None,
        resolve_timeout_budget_ms: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: Some(Arc::new(prepare_save_workflow_approval)),
        runtime_input_schema: Some(save_workflow_input_schema()),
        runtime_output_schema: Some(save_workflow_output_schema()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn invalid_message(input: Value) -> String {
        match validate_save_workflow_input(&input) {
            ToolInputValidationResult::Invalid(failure) => failure.message,
            ToolInputValidationResult::Valid => "valid".to_string(),
        }
    }

    /// lanes/t7/saved_workflows_probe.ts, lines `swValidate*`.
    #[test]
    fn the_validation_answers_as_the_original() {
        let base = json!({ "name": "flow", "description": "d", "scope": "project" });
        let mut bad_name = base.clone();
        bad_name["name"] = json!("a b");
        bad_name["script"] = json!("x");
        assert_eq!(
            invalid_message(bad_name),
            "'a b' is not a usable workflow name: names may only contain letters, digits, '.', '-' and '_', and must be 1-64 characters."
        );
        assert_eq!(invalid_message(base.clone()), SAVE_WORKFLOW_SOURCE_ERROR);
        let mut sentinel = base.clone();
        sentinel["script"] = json!("  /* zcode-workflow\n*/");
        assert_eq!(
            invalid_message(sentinel),
            SAVE_WORKFLOW_SENTINEL_IN_SCRIPT_ERROR
        );
        let mut good = base;
        good["script"] = json!("x");
        assert_eq!(invalid_message(good), "valid");
    }

    #[test]
    fn a_script_with_errors_is_not_saved() {
        let _guard =
            zc_dwf::install_scripted_workflow_script_analyzer(Some(&zc_dwf::ANALYZE_PROBE_ANSWERS));
        let script = zc_dwf::ANALYZE_PROBE_ANSWERS[0].0;
        let parsed: SaveWorkflowInput = serde_json::from_value(json!({
            "name": "flow", "description": "d", "scope": "project", "script": script,
            "path": "work/.zcode/workflows/flow.ts"
        }))
        .unwrap();
        let output = save_workflow_output(&parsed, "work", Some("work")).expect("ok");
        let keys: Vec<&String> = output.as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            ["name", "scope", "path", "diagnostics", "ok", "response"]
        );
        assert_eq!(output["ok"], false);
        let response = output["response"].as_str().unwrap();
        assert!(response.starts_with("The workflow script has errors:\nL"));
        assert!(response.ends_with(&format!("\n\n{DIAGNOSTICS_NOT_SAVED_NOTE}")));
    }

    #[test]
    fn an_absent_analyzer_fails_and_proceeds() {
        let _guard = zc_dwf::install_scripted_workflow_script_analyzer(None);
        let input =
            json!({ "name": "flow", "description": "d", "scope": "project", "script": "x" });
        assert_eq!(
            prepare_save_workflow_approval(&input),
            ToolApprovalGate::Proceed
        );
        let parsed: SaveWorkflowInput = serde_json::from_value(input).unwrap();
        let error = save_workflow_output(&parsed, "work", Some("work")).expect_err("fails");
        assert_eq!(error.message, "workflow execution is not available here");
    }
}
