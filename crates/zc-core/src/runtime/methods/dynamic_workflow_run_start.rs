//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-run-start.ts` (325
//! lines): the hub starts a saved workflow directly.
//!
//! It is the second caller of `port.submit`, built like the CreateWorkflow tool path: the same
//! saved normalisation (`resolve_saved_workflow` + `validate_workflow_args`), the same background
//! tracker (`track_external_background_task` fed a synthetic CreateWorkflow descriptor). It does
//! not go through `ToolExecutor.execute` (the user's click in the hub is the consent) and puts
//! the user's real action into the session with one controlOnly launch turn.
//!
//! The order is fixed: failures of steps 1 and 2 happen before any persistence (no run, no
//! message, no event, no task); failures after the submit are only logged and never rolled back
//! (the run is in flight and can be cancelled from the side panel); the answer is still ok.
//!
//! Mapping: the `async` function is a blocking one returning `Result`; a rejection of the
//! original (an awaited call that throws before the submit) is an `Err`. `resolveSavedWorkflow`
//! is called without `homeDir` (the original passes none either).

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{WorkflowLaunchMeta, bound_workflow_launch_meta};
use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSubmitRequest;
use zc_contracts::interfaces::session_store_port::SyntheticUserMessageSource;
use zc_contracts::interfaces::shared::{JsRecord, create_message_id};
use zc_contracts::tools::create_workflow::{
    CREATE_WORKFLOW_TOOL_NAME, create_workflow_phase_alongside, create_workflow_phase_names,
};
use zc_contracts::tools::saved_workflow::SavedWorkflowScope;
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;
use zc_contracts::tracing::tracer::TraceContext;
use zc_dwf::CompileDiagnostic;
use zc_rt::CancelToken;

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::methods::context::ensure_context_initialized;
use crate::runtime::methods::control_only_turn::{
    EmitControlOnlyUserTurnOptions, PersistWorkflowLaunchUserMessageOptions,
    emit_control_only_user_turn, persist_workflow_launch_user_message,
};
use crate::runtime::methods::dynamic_workflow_activation::{
    ActivateDynamicWorkflowToolsInput, DynamicWorkflowActivationSource,
    activate_dynamic_workflow_tools,
};
use crate::runtime::methods::events::ensure_session_persisted;
use crate::runtime::methods::runtime_command_queue::has_active_or_queued_turn_work;
use crate::runtime::types::RuntimeError;
use crate::tool::handlers::saved_workflows::args::{
    WorkflowArgsValidation, validate_workflow_args,
};
use crate::tool::handlers::saved_workflows::store::{
    ResolveSavedWorkflowOptions, SavedWorkflowResolveFailure, SavedWorkflowResolveResult,
    resolve_saved_workflow,
};
use crate::tool::handlers::workflow_analysis_display::{
    bound_graph_of_analysis, display_of_analysis,
};
use crate::tool::handlers::workflow_drafts::{WriteWorkflowDraftInput, write_workflow_draft};
use crate::tool::handlers::workflow_script_analysis::analyze_script;
use crate::tool::handlers::workflow_script_models::bind_script_models;
use crate::tool::types::ExecutableToolCall;

/// The `reason` of a failed [`StartSavedWorkflowRunResult`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartSavedWorkflowRunFailure {
    /// `"invalid_name"`
    InvalidName,
    /// `"not_found"`
    NotFound,
    /// `"invalid_args"`
    InvalidArgs,
    /// `"compile_failed"`
    CompileFailed,
    /// `"session_busy"`
    SessionBusy,
    /// `"start_failed"`
    StartFailed,
}

impl StartSavedWorkflowRunFailure {
    /// The original's string.
    pub fn as_str(self) -> &'static str {
        match self {
            StartSavedWorkflowRunFailure::InvalidName => "invalid_name",
            StartSavedWorkflowRunFailure::NotFound => "not_found",
            StartSavedWorkflowRunFailure::InvalidArgs => "invalid_args",
            StartSavedWorkflowRunFailure::CompileFailed => "compile_failed",
            StartSavedWorkflowRunFailure::SessionBusy => "session_busy",
            StartSavedWorkflowRunFailure::StartFailed => "start_failed",
        }
    }
}

/// `StartSavedWorkflowRunResult`: on success the run's two keys (`runId` = backgroundTaskId =
/// the workId of cancelBackgroundWork; `toolCallId` links the tool card to the detail page); on
/// failure the `reason` discriminant and a readable `message`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartSavedWorkflowRunResult {
    /// `{ ok: true, runId, toolCallId }`
    Started {
        run_id: String,
        tool_call_id: String,
    },
    /// `{ ok: false, reason, message? }`
    Failed {
        reason: StartSavedWorkflowRunFailure,
        message: Option<String>,
    },
}

impl StartSavedWorkflowRunResult {
    fn failed(reason: StartSavedWorkflowRunFailure, message: String) -> Self {
        StartSavedWorkflowRunResult::Failed {
            reason,
            message: Some(message),
        }
    }

    /// The original's JSON shape.
    pub fn to_json(&self) -> Value {
        match self {
            StartSavedWorkflowRunResult::Started {
                run_id,
                tool_call_id,
            } => json!({ "ok": true, "runId": run_id, "toolCallId": tool_call_id }),
            StartSavedWorkflowRunResult::Failed { reason, message } => {
                let mut out = Map::new();
                out.insert("ok".into(), Value::Bool(false));
                out.insert("reason".into(), Value::String(reason.as_str().into()));
                if let Some(message) = message {
                    out.insert("message".into(), Value::String(message.clone()));
                }
                Value::Object(out)
            }
        }
    }
}

/// The input of [`start_saved_workflow_run`].
#[derive(Debug, Clone, Default)]
pub struct StartSavedWorkflowRunInput {
    /// `name`.
    pub name: String,
    /// `scope?`.
    pub scope: Option<SavedWorkflowScope>,
    /// `args?`.
    pub args: Option<Map<String, Value>>,
    /// `traceContext?`.
    pub trace_context: Option<TraceContext>,
}

/// The bound of the joined diagnostics (about 2 KB): they travel in the ACK's `message`.
const COMPILE_DIAGNOSTICS_MAX_CHARS: usize = 2_000;

fn scope_str(scope: SavedWorkflowScope) -> &'static str {
    match scope {
        SavedWorkflowScope::Project => "project",
        SavedWorkflowScope::Global => "global",
    }
}

/// `startSavedWorkflowRun(input)`.
pub fn start_saved_workflow_run(
    runtime: &AgentRuntime,
    input: StartSavedWorkflowRunInput,
) -> Result<StartSavedWorkflowRunResult, RuntimeError> {
    let trace_context = input
        .trace_context
        .clone()
        .unwrap_or_else(|| runtime.lock().root_trace_context.clone());

    // (0) A busy session refuses: this method is meant for a fresh empty session.
    if has_active_or_queued_turn_work(runtime) {
        return Ok(StartSavedWorkflowRunResult::Failed {
            reason: StartSavedWorkflowRunFailure::SessionBusy,
            message: None,
        });
    }

    let (cwd, model_catalog_port, port, session_id, now, logger, executor) = {
        let guard = runtime.lock();
        (
            guard.working_directory.clone(),
            guard.model_catalog_port.clone(),
            guard.dynamic_workflow_run_port.clone(),
            guard.session_id.clone(),
            guard.now.clone(),
            guard.logger.clone(),
            guard.executor.clone(),
        )
    };

    // (1) Resolve and validate the arguments: the same normalisation as create-workflow-source.
    let found = match resolve_saved_workflow(&ResolveSavedWorkflowOptions {
        cwd: &cwd,
        name: &input.name,
        scope: input.scope,
        home_dir: None,
    }) {
        SavedWorkflowResolveResult::Ok(found) => found,
        SavedWorkflowResolveResult::Failed(failure) => {
            return Ok(match failure {
                SavedWorkflowResolveFailure::InvalidName { detail } => {
                    StartSavedWorkflowRunResult::failed(
                        StartSavedWorkflowRunFailure::InvalidName,
                        format!("'{}' is not a usable workflow name: {detail}", input.name),
                    )
                }
                SavedWorkflowResolveFailure::NotFound => StartSavedWorkflowRunResult::failed(
                    StartSavedWorkflowRunFailure::NotFound,
                    match input.scope {
                        None => format!(
                            "No saved workflow named '{}' in this project or globally.",
                            input.name
                        ),
                        Some(scope) => {
                            format!("No {} workflow named '{}'.", scope_str(scope), input.name)
                        }
                    },
                ),
                // parse_error / read_error: the file exists but is broken. For the GUI the next
                // step is the same as not found; the message says it is the file.
                SavedWorkflowResolveFailure::ParseError { path, detail }
                | SavedWorkflowResolveFailure::ReadError { path, detail } => {
                    StartSavedWorkflowRunResult::failed(
                        StartSavedWorkflowRunFailure::NotFound,
                        format!(
                            "The saved workflow '{}' at {path} could not be read: {detail}",
                            input.name
                        ),
                    )
                }
            });
        }
    };

    let args = match validate_workflow_args(found.meta.args.as_ref(), input.args.as_ref()) {
        WorkflowArgsValidation::Ok { args } => args,
        WorkflowArgsValidation::Failed { errors } => {
            let mut lines = vec![format!(
                "The arguments for saved workflow '{}' are not valid:",
                found.name
            )];
            lines.extend(errors.iter().map(|error| format!("- {error}")));
            return Ok(StartSavedWorkflowRunResult::failed(
                StartSavedWorkflowRunFailure::InvalidArgs,
                lines.join("\n"),
            ));
        }
    };

    // (2) Compile. Any diagnostic refuses, as CreateWorkflow refuses a script that does not
    // compile. An absent analyzer host is the original's throw.
    let analysis =
        analyze_script(&found.script).map_err(|error| RuntimeError::new(error.to_string()))?;
    let models = if analysis.ok {
        Some(
            bind_script_models(&analysis, model_catalog_port.as_deref(), None)
                .map_err(|error| RuntimeError::from(*error))?,
        )
    } else {
        None
    };
    let mut diagnostics: Vec<CompileDiagnostic> = analysis.diagnostics.clone();
    if let Some(models) = &models {
        diagnostics.extend(models.unbound.iter().map(|diagnostic| CompileDiagnostic {
            code: diagnostic.code,
            column: diagnostic.column,
            line: diagnostic.line,
            message: diagnostic.message.clone(),
        }));
    }
    if !analysis.ok || !diagnostics.is_empty() {
        return Ok(StartSavedWorkflowRunResult::failed(
            StartSavedWorkflowRunFailure::CompileFailed,
            bounded_compile_diagnostics(
                &format!("The saved workflow '{}' has errors:", found.name),
                &diagnostics,
            ),
        ));
    }
    let model_selections = models.and_then(|models| models.selections);

    // Up to here: no side effect at all.

    let Some(port) = port else {
        // The port is absent (stub / unit-test host): the GUI gets the unsupported surface.
        return Ok(StartSavedWorkflowRunResult::failed(
            StartSavedWorkflowRunFailure::StartFailed,
            "dynamic workflow port unavailable".to_string(),
        ));
    };

    // Initialise the context and persist the parent session before the submit: the actor's
    // session_task_link references the parent row.
    ensure_context_initialized(runtime, &trace_context, None)?;
    ensure_session_persisted(runtime, &found.name, &trace_context)?;
    activate_dynamic_workflow_tools(
        runtime,
        ActivateDynamicWorkflowToolsInput {
            source: DynamicWorkflowActivationSource::RunControl,
            trace_context: Some(trace_context.clone()),
        },
    );

    // (3) toolCallId: the `launch-` prefix.
    let tool_call_id = format!("launch-{}", zc_libs::ids::uuid_v4());
    let has_args = !args.is_empty();
    // One UUID v7 is the run's `run-launched.inputId` and the launch turn's inputId.
    let launch_input_id = zc_shared::uuid::uuidv7(now());
    let launch_graph = bound_graph_of_analysis(&analysis);
    let phases = launch_graph
        .as_ref()
        .and_then(|graph| graph.phases.as_deref());
    let phase_names = create_workflow_phase_names(phases);
    let phase_alongside = if phase_names.is_none() {
        None
    } else {
        create_workflow_phase_alongside(phases).map(|rows| {
            rows.into_iter()
                .map(|row| row.into_iter().map(|index| index as i64).collect())
                .collect()
        })
    };

    // (3b) The working copy, byte for byte; when it cannot be written there is no scriptPath.
    let draft = write_workflow_draft(&WriteWorkflowDraftInput {
        cwd: Some(&cwd),
        name: &found.name,
        source: &found.source,
    });

    // (4) Submit. A failed submit leaves before the launch turn, never a success with a runId.
    let model_bindings = model_selections.map(|selections| {
        let mut record = JsRecord::new();
        for (name, selection) in selections {
            record.insert(name, selection);
        }
        record
    });
    let submitted = port.submit(
        &DynamicWorkflowRunSubmitRequest {
            script_text: found.script.clone(),
            cwd: cwd.clone(),
            name: Some(found.name.clone()),
            args: if has_args { Some(args.clone()) } else { None },
            parent_session_id: Some(session_id.clone()),
            tool_call_id: Some(tool_call_id.clone()),
            launch_input_id: Some(launch_input_id.clone()),
            phase_names,
            max_concurrency: None,
            subagent_model: None,
            model_bindings,
            script_path: draft.map(|draft| draft.path),
            phase_alongside,
            trace: trace_context.clone(),
        },
        &CancelToken::new(),
    );
    let run_id = match submitted {
        Ok(submitted) => submitted.run_id,
        Err(error) => {
            return Ok(StartSavedWorkflowRunResult::failed(
                StartSavedWorkflowRunFailure::StartFailed,
                error.to_string(),
            ));
        }
    };

    let launch_text = build_launch_message_text(&found.name, found.scope, &run_id, &args);
    let display = display_of_analysis(&analysis, None)
        .filter(|display| matches!(display, ToolResultDisplayPayload::CreateWorkflow(_)));
    let meta = bound_workflow_launch_meta(&WorkflowLaunchMeta {
        run_id: run_id.clone(),
        tool_call_id: tool_call_id.clone(),
        name: Some(found.name.clone()),
        scope: Some(found.scope),
        path: Some(found.path.clone()),
        args: if has_args { Some(args.clone()) } else { None },
        description: Some(found.meta.description.clone()),
        display,
        script: Some(found.script.clone()),
        amend: None,
    });

    // Failures after (4) are only logged: the run is in flight.
    let bookkeeping = (|| -> Result<(), RuntimeError> {
        // (5) The launch turn.
        let message_id = create_message_id(None);
        let persist_meta = meta.clone();
        let persist_text = launch_text.clone();
        let persist_trace = trace_context.clone();
        let persist_id = message_id.clone();
        emit_control_only_user_turn(
            runtime,
            EmitControlOnlyUserTurnOptions {
                message_id,
                title_input: found.name.clone(),
                history_text: launch_text.clone(),
                turn_input: launch_text.clone(),
                trace_context: trace_context.clone(),
                input_id: Some(launch_input_id.clone()),
                input_source: Some(SyntheticUserMessageSource::WorkflowLaunch),
                workflow_launch: Some(meta.clone()),
                intent: None,
                persist_message: Box::new(move || {
                    persist_workflow_launch_user_message(
                        runtime,
                        PersistWorkflowLaunchUserMessageOptions {
                            message_id: persist_id,
                            text: persist_text,
                            meta: persist_meta,
                            trace_context: persist_trace,
                        },
                    )
                }),
                after_turn_boundary: None,
            },
        )?;

        // (6) Background tracking through the executor's same trackBackgroundTask.
        let mut saved = Map::new();
        saved.insert("name".into(), Value::String(found.name.clone()));
        saved.insert("scope".into(), json!(found.scope));
        if has_args {
            saved.insert("args".into(), Value::Object(args.clone()));
        }
        let tool_call = ExecutableToolCall {
            model_call_wrapper: None,
            id: tool_call_id.clone(),
            name: CREATE_WORKFLOW_TOOL_NAME.to_string(),
            input: json!({ "name": found.name, "saved": Value::Object(saved) }),
        };
        let mut output = Map::new();
        output.insert("backgroundTaskId".into(), Value::String(run_id.clone()));
        output.insert("status".into(), Value::String("backgrounded".into()));
        // `this.executor` is set by the constructor; an absent one is the original's throw.
        let executor = executor.clone().ok_or_else(|| {
            RuntimeError::new(
                "Cannot read properties of undefined (reading 'trackExternalBackgroundTask')",
            )
        })?;
        executor.track_external_background_task(&tool_call, &output, &trace_context, None)
    })();
    if let Err(error) = bookkeeping
        && let Some(logger) = &logger
    {
        logger.error(
            "Saved workflow launched but post-submit bookkeeping failed",
            Some(&error),
            Some(&trace_log_context(
                &trace_context,
                json!({
                    "event": "dynamic_workflow.launch.post_submit_failed",
                    "module": "core.runtime",
                    "runId": run_id,
                    "toolCallId": tool_call_id,
                }),
            )),
        );
    }

    Ok(StartSavedWorkflowRunResult::Started {
        run_id,
        tool_call_id,
    })
}

/// The model-facing sentence of the launch turn (English, not localised: it enters the provider
/// transcript).
fn build_launch_message_text(
    name: &str,
    scope: SavedWorkflowScope,
    run_id: &str,
    args: &Map<String, Value>,
) -> String {
    let mut lines = vec![format!(
        "Started the saved workflow \"{name}\" ({}) from the workflows hub as run {run_id}.",
        scope_str(scope)
    )];
    if !args.is_empty() {
        lines.push(String::new());
        lines.push("Arguments:".to_string());
        lines.push("```json".to_string());
        lines.push(zc_json::stringify::to_string_pretty(
            &Value::Object(args.clone()),
            2,
        ));
        lines.push("```".to_string());
    }
    lines.push(String::new());
    lines.push(
        "Progress and results arrive as background notifications; do not start it again."
            .to_string(),
    );
    lines.join("\n")
}

/// `boundedCompileDiagnostics(heading, diagnostics)`: `L{line}:C{column} {message}` per line,
/// cut to 2,000 UTF-16 units with an ellipsis.
pub fn bounded_compile_diagnostics(heading: &str, diagnostics: &[CompileDiagnostic]) -> String {
    let mut lines = vec![heading.to_string()];
    lines.extend(diagnostics.iter().map(|diagnostic| {
        format!(
            "L{}:C{} {}",
            diagnostic.line, diagnostic.column, diagnostic.message
        )
    }));
    let body = lines.join("\n");
    let units: Vec<u16> = body.encode_utf16().collect();
    if units.len() > COMPILE_DIAGNOSTICS_MAX_CHARS {
        let mut cut = String::from_utf16_lossy(&units[..COMPILE_DIAGNOSTICS_MAX_CHARS - 1]);
        cut.push('\u{2026}');
        cut
    } else {
        body
    }
}

/// Pinned by `lanes/t5/workflow_start_settings_probe.ts` (run 2026-12-21). The working directory
/// is a relative path that does not exist; only the project scope is searched, so no file under
/// a home directory is read.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::test_runtime;
    use crate::runtime::types::AgentRuntimeConfig;

    fn start(name: &str, scope: Option<SavedWorkflowScope>) -> Value {
        let runtime = test_runtime(AgentRuntimeConfig {
            working_directory: Some("no-such-dir/probe".to_string()),
            ..AgentRuntimeConfig::default()
        });
        start_saved_workflow_run(
            &runtime,
            StartSavedWorkflowRunInput {
                name: name.to_string(),
                scope,
                ..StartSavedWorkflowRunInput::default()
            },
        )
        .expect("no rejection")
        .to_json()
    }

    #[test]
    fn an_invalid_name_and_a_missing_project_workflow_are_refused() {
        assert_eq!(
            start("Bad Name!", None),
            json!({"ok":false,"reason":"invalid_name","message":"'Bad Name!' is not a usable workflow name: workflow names may only contain letters, digits, '.', '-' and '_', and must be 1-64 characters"})
        );
        assert_eq!(
            start("absent-flow", Some(SavedWorkflowScope::Project)),
            json!({"ok":false,"reason":"not_found","message":"No project workflow named 'absent-flow'."})
        );
    }

    #[test]
    fn compile_diagnostics_are_joined_and_bounded() {
        let one = CompileDiagnostic {
            code: 1,
            line: 2,
            column: 3,
            message: "m".to_string(),
        };
        assert_eq!(bounded_compile_diagnostics("H:", &[one]), "H:\nL2:C3 m");
        let long = CompileDiagnostic {
            code: 1,
            line: 1,
            column: 1,
            message: "x".repeat(2500),
        };
        let bounded = bounded_compile_diagnostics("H:", &[long]);
        assert_eq!(bounded.encode_utf16().count(), 2000);
        assert!(bounded.ends_with("xx\u{2026}"));
    }
}
