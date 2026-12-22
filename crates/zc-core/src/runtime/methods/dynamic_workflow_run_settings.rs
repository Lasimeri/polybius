//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-run-settings.ts`
//! (397 lines): the GUI "configure" command revises a run with the same script and new settings.
//!
//! It is the second caller of `port.amend` and `port.retuneConcurrency`, built like the
//! AmendWorkflow tool: the same three-state normalisation (`resolve_amend_subagent_model_choice`
//! / `resolve_amend_max_concurrency`), the same routing, the same compile, the same background
//! tracker (a synthetic AmendWorkflow descriptor). It goes through no model turn and opens no
//! confirmation window; the arguments are the predecessor's (`inheritArgs`); a queued controlOnly
//! settings turn records the change in the session. A change of the concurrency alone on a run
//! still in flight takes effect in place (same runId, no stop, no successor).
//!
//! Every step before `port.amend` / `port.retuneConcurrency` that fails has no side effect.
//!
//! Mapping: `typeof port.x === "function"` is `port.implements(DynamicWorkflowRunOptionalMethod::X)`.
//! The settings turn takes zc_shared's `workflow_row_meta` types (the command queue binds them,
//! see dynamic_workflow_run_settings_turn.rs); `boundWorkflowLaunchMeta` is the contracts
//! function, so the meta crosses between the two mirrors of one wire shape through serde.
//! A port error of `getTask`, `getScript` or `retuneConcurrency` is the original's rejection
//! (`Err`).

use serde_json::{Map, Value, json};
use zc_contracts::events::session_events::{
    WorkflowLaunchMeta as ContractsWorkflowLaunchMeta, bound_workflow_launch_meta,
};
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunAmendRefusalReason, DynamicWorkflowRunAmendRequest,
    DynamicWorkflowRunAmendResult, DynamicWorkflowRunLifecycleStatus,
    DynamicWorkflowRunOptionalMethod, DynamicWorkflowRunSnapshot,
};
use zc_contracts::interfaces::dynamic_workflow_run_retune_port::{
    DynamicWorkflowRunRetuneRefusalReason, DynamicWorkflowRunRetuneRequest,
    DynamicWorkflowRunRetuneResult,
};
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::tools::amend_workflow::AMEND_WORKFLOW_TOOL_NAME;
use zc_contracts::tools::contract::True;
use zc_contracts::tools::create_workflow::{
    create_workflow_phase_alongside, create_workflow_phase_names,
};
use zc_contracts::tools::tool_result_metadata::ToolResultDisplayPayload;
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::Maybe;
use zc_rt::CancelToken;
use zc_shared::zcode_protocol_v4::workflow_row_meta::{
    WorkflowLaunchMeta, WorkflowSettingsAmendMaxConcurrency, WorkflowSettingsAmendMeta,
    WorkflowSettingsAmendSubagentModel,
};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::methods::dynamic_workflow_activation::{
    ActivateDynamicWorkflowToolsInput, DynamicWorkflowActivationSource,
    activate_dynamic_workflow_tools,
};
use crate::runtime::methods::dynamic_workflow_run_settings_turn::{
    RunSettings, SettingsMessageTextInput, SettingsTurn, build_settings_message_text,
    enqueue_settings_turn, run_settings_of_snapshot,
};
use crate::runtime::methods::dynamic_workflow_run_start::bounded_compile_diagnostics;
use crate::runtime::types::RuntimeError;
use crate::tool::handlers::amend_workflow_resolve::{
    AmendSubagentModelChoice, resolve_amend_subagent_model_choice,
};
use crate::tool::handlers::amend_workflow_source::{
    resolve_amend_max_concurrency, resolve_kept_script_file,
};
use crate::tool::handlers::model_reference::parse_workflow_subagent_model;
use crate::tool::handlers::workflow_analysis_display::{
    bound_graph_of_analysis, display_of_analysis,
};
use crate::tool::handlers::workflow_drafts::{
    WriteWorkflowDraftInput, resolve_workflow_draft_name, write_workflow_draft,
};
use crate::tool::handlers::workflow_script_analysis::analyze_script;
use crate::tool::handlers::workflow_script_models::{ScriptModelBindings, bind_script_models};
use crate::tool::types::ExecutableToolCall;

/// `AmendWorkflowRunSettingsInput`: both settings keep the tool's three states: absent = keep,
/// `null` = back to the default, a value = set.
#[derive(Debug, Clone, Default)]
pub struct AmendWorkflowRunSettingsInput {
    /// `runId`.
    pub run_id: String,
    /// `subagentModel?: string | null`.
    pub subagent_model: Maybe<String>,
    /// `maxConcurrency?: number | null`.
    pub max_concurrency: Maybe<f64>,
    /// `traceContext?`.
    pub trace_context: Option<TraceContext>,
}

/// `AmendWorkflowRunSettingsRejection` (word for word shared's
/// `workflowRunSettingsRejectionReasonSchema`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmendWorkflowRunSettingsRejection {
    /// `"not_found"`
    NotFound,
    /// `"not_configurable"`
    NotConfigurable,
    /// `"unchanged"`
    Unchanged,
    /// `"script_missing"`
    ScriptMissing,
    /// `"model_unavailable"`
    ModelUnavailable,
    /// `"compile_failed"`
    CompileFailed,
    /// `"missing_boundaries"`
    MissingBoundaries,
    /// `"start_failed"`
    StartFailed,
}

impl AmendWorkflowRunSettingsRejection {
    /// The original's string.
    pub fn as_str(self) -> &'static str {
        match self {
            AmendWorkflowRunSettingsRejection::NotFound => "not_found",
            AmendWorkflowRunSettingsRejection::NotConfigurable => "not_configurable",
            AmendWorkflowRunSettingsRejection::Unchanged => "unchanged",
            AmendWorkflowRunSettingsRejection::ScriptMissing => "script_missing",
            AmendWorkflowRunSettingsRejection::ModelUnavailable => "model_unavailable",
            AmendWorkflowRunSettingsRejection::CompileFailed => "compile_failed",
            AmendWorkflowRunSettingsRejection::MissingBoundaries => "missing_boundaries",
            AmendWorkflowRunSettingsRejection::StartFailed => "start_failed",
        }
    }
}

/// `AmendWorkflowRunSettingsResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AmendWorkflowRunSettingsResult {
    /// `{ ok: true, runId, toolCallId, supersededRunId? }`
    Amended {
        run_id: String,
        tool_call_id: String,
        superseded_run_id: Option<String>,
    },
    /// `{ ok: false, reason, message? }`
    Rejected {
        reason: AmendWorkflowRunSettingsRejection,
        message: Option<String>,
    },
}

impl AmendWorkflowRunSettingsResult {
    fn rejected(reason: AmendWorkflowRunSettingsRejection) -> Self {
        AmendWorkflowRunSettingsResult::Rejected {
            reason,
            message: None,
        }
    }

    fn rejected_with(reason: AmendWorkflowRunSettingsRejection, message: String) -> Self {
        AmendWorkflowRunSettingsResult::Rejected {
            reason,
            message: Some(message),
        }
    }

    /// The original's JSON shape.
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        match self {
            AmendWorkflowRunSettingsResult::Amended {
                run_id,
                tool_call_id,
                superseded_run_id,
            } => {
                out.insert("ok".into(), Value::Bool(true));
                out.insert("runId".into(), Value::String(run_id.clone()));
                out.insert("toolCallId".into(), Value::String(tool_call_id.clone()));
                if let Some(superseded) = superseded_run_id {
                    out.insert("supersededRunId".into(), Value::String(superseded.clone()));
                }
            }
            AmendWorkflowRunSettingsResult::Rejected { reason, message } => {
                out.insert("ok".into(), Value::Bool(false));
                out.insert("reason".into(), Value::String(reason.as_str().into()));
                if let Some(message) = message {
                    out.insert("message".into(), Value::String(message.clone()));
                }
            }
        }
        Value::Object(out)
    }
}

/// `boundWorkflowLaunchMeta` over the settings turn's meta type (see the header).
fn bound_meta(meta: WorkflowLaunchMeta) -> Result<WorkflowLaunchMeta, RuntimeError> {
    let wire = |error: serde_json::Error| RuntimeError::new(error.to_string());
    let contracts: ContractsWorkflowLaunchMeta =
        serde_json::from_value(serde_json::to_value(&meta).map_err(wire)?).map_err(wire)?;
    let bounded = bound_workflow_launch_meta(&contracts);
    serde_json::from_value(serde_json::to_value(&bounded).map_err(wire)?).map_err(wire)
}

fn to_u64(value: Option<i64>) -> Option<u64> {
    value.map(|value| value.max(0) as u64)
}

/// `amendWorkflowRunSettings(input)`.
pub fn amend_workflow_run_settings(
    runtime: &AgentRuntime,
    input: AmendWorkflowRunSettingsInput,
) -> Result<AmendWorkflowRunSettingsResult, RuntimeError> {
    let (root_trace_context, port, session_id, model_catalog_port, cwd, executor, logger) = {
        let guard = runtime.lock();
        (
            guard.root_trace_context.clone(),
            guard.dynamic_workflow_run_port.clone(),
            guard.session_id.clone(),
            guard.model_catalog_port.clone(),
            guard.working_directory.clone(),
            guard.executor.clone(),
            guard.logger.clone(),
        )
    };
    let trace_context = input.trace_context.clone().unwrap_or(root_trace_context);
    let Some(port) = port.filter(|port| port.implements(DynamicWorkflowRunOptionalMethod::Amend))
    else {
        // The capability is registered only with amend and getScript; missing here is a wiring
        // fault, not user input.
        return Ok(AmendWorkflowRunSettingsResult::rejected_with(
            AmendWorkflowRunSettingsRejection::StartFailed,
            "dynamic workflow amend unavailable".to_string(),
        ));
    };

    // (1) The run exists and belongs to this session.
    let snapshot = port.get_task(&input.run_id)?;
    let Some(snapshot) = snapshot
        .filter(|snapshot| snapshot.parent_session_id.as_deref() == Some(session_id.as_str()))
    else {
        return Ok(AmendWorkflowRunSettingsResult::rejected(
            AmendWorkflowRunSettingsRejection::NotFound,
        ));
    };
    // (2) A completed run replays every ask from the cache; a superseded one lives on in its
    // successor.
    if snapshot.run_status == Some(DynamicWorkflowRunLifecycleStatus::Completed)
        || snapshot.superseded_by.is_some()
    {
        return Ok(AmendWorkflowRunSettingsResult::rejected(
            AmendWorkflowRunSettingsRejection::NotConfigurable,
        ));
    }
    // (3)(4) The three-state normalisation of both settings, the tool's code.
    let current = run_settings_of_snapshot(&snapshot);
    let model = resolve_amend_subagent_model_choice(
        input.subagent_model.as_ref(),
        current.subagent_model.as_deref(),
        model_catalog_port.as_deref(),
    );
    let canonical = match model {
        AmendSubagentModelChoice::Ok { canonical } => canonical,
        AmendSubagentModelChoice::Failed { message, .. } => {
            // Without a catalog the sentence is written for the model; the GUI wants the code.
            return Ok(AmendWorkflowRunSettingsResult::Rejected {
                reason: AmendWorkflowRunSettingsRejection::ModelUnavailable,
                message: model_catalog_port.as_ref().map(|_| message),
            });
        }
    };
    let default_concurrency =
        if port.implements(DynamicWorkflowRunOptionalMethod::DefaultConcurrency) {
            Some(port.default_concurrency()?)
        } else {
            None
        };
    let bound = resolve_amend_max_concurrency(
        input.max_concurrency,
        current.max_concurrency.map(|value| value as f64),
    );
    // A bound equal to the default concurrency is "no bound of its own".
    let next_bound = bound
        .filter(|bound| Some(*bound) != default_concurrency.map(|value| value as f64))
        .map(|bound| bound as i64);
    let next = RunSettings {
        subagent_model: canonical,
        max_concurrency: next_bound,
    };
    // (5) Nothing changed: no new run.
    let model_changed = next.subagent_model != current.subagent_model;
    let bound_changed = next.max_concurrency != current.max_concurrency;
    if !model_changed && !bound_changed {
        return Ok(AmendWorkflowRunSettingsResult::rejected(
            AmendWorkflowRunSettingsRejection::Unchanged,
        ));
    }

    // (6) The fork: only the concurrency changed and the run is in flight: in place.
    if bound_changed
        && !model_changed
        && port.implements(DynamicWorkflowRunOptionalMethod::RetuneConcurrency)
    {
        // The popover's `null` goes to the port as is: only the port knows the default.
        let answer = port.retune_concurrency(&DynamicWorkflowRunRetuneRequest {
            run_id: input.run_id.clone(),
            max_concurrency: input.max_concurrency.value_ref().map(|value| *value as i64),
        })?;
        match answer {
            DynamicWorkflowRunRetuneResult::Retuned {
                max_concurrency,
                previous,
                default_concurrency,
            } => {
                let answer = RetunedAnswer {
                    max_concurrency,
                    previous,
                    default_concurrency,
                };
                activate_dynamic_workflow_tools(
                    runtime,
                    ActivateDynamicWorkflowToolsInput {
                        source: DynamicWorkflowActivationSource::RunControl,
                        trace_context: Some(trace_context.clone()),
                    },
                );
                return Ok(retuned_settings(
                    runtime,
                    answer,
                    display_name_of_snapshot(&snapshot),
                    &input.run_id,
                    &trace_context,
                ));
            }
            DynamicWorkflowRunRetuneResult::Refused {
                reason: DynamicWorkflowRunRetuneRefusalReason::Unchanged,
                ..
            } => {
                return Ok(AmendWorkflowRunSettingsResult::rejected(
                    AmendWorkflowRunSettingsRejection::Unchanged,
                ));
            }
            DynamicWorkflowRunRetuneResult::Refused { .. } => {}
        }
    }

    // (7) The kept script, read after the fork.
    let script = if port.implements(DynamicWorkflowRunOptionalMethod::GetScript) {
        port.get_script(&input.run_id)?
    } else {
        None
    };
    let Some(script) = script.filter(|script| !script.is_empty()) else {
        return Ok(AmendWorkflowRunSettingsResult::rejected(
            AmendWorkflowRunSettingsRejection::ScriptMissing,
        ));
    };

    // (8) Compile. An absent analyzer host is the original's throw.
    let analysis = analyze_script(&script).map_err(|error| RuntimeError::new(error.to_string()))?;
    if !analysis.ok || !analysis.diagnostics.is_empty() {
        return Ok(AmendWorkflowRunSettingsResult::rejected_with(
            AmendWorkflowRunSettingsRejection::CompileFailed,
            bounded_compile_diagnostics(
                &format!("The stored script of run {} has errors:", input.run_id),
                &analysis.diagnostics,
            ),
        ));
    }
    // (8b) The models the script names: the run's own bindings, resolved again.
    let inherited: Option<ScriptModelBindings> = snapshot.model_bindings.as_ref().map(|bindings| {
        bindings
            .iter()
            .map(|(name, canonical)| (name.clone(), canonical.clone()))
            .collect()
    });
    let models = bind_script_models(&analysis, model_catalog_port.as_deref(), inherited.as_ref())
        .map_err(|error| RuntimeError::from(*error))?;
    if !models.unbound.is_empty() {
        let unbound: Vec<zc_dwf::CompileDiagnostic> = models
            .unbound
            .iter()
            .map(|diagnostic| zc_dwf::CompileDiagnostic {
                code: diagnostic.code,
                column: diagnostic.column,
                line: diagnostic.line,
                message: diagnostic.message.clone(),
            })
            .collect();
        return Ok(AmendWorkflowRunSettingsResult::rejected_with(
            AmendWorkflowRunSettingsRejection::ModelUnavailable,
            bounded_compile_diagnostics(
                &format!(
                    "The models named in the script of run {} cannot be used now:",
                    input.run_id
                ),
                &unbound,
            ),
        ));
    }
    let model_selections = models.selections;

    // Up to here: no side effect.

    let graph = bound_graph_of_analysis(&analysis);
    let phases = graph.as_ref().and_then(|graph| graph.phases.as_deref());
    let kept_file = resolve_kept_script_file(&cwd, snapshot.script_path.as_deref(), &script);
    let script_path = match kept_file {
        Some(kept) => Some(kept.path),
        None => write_workflow_draft(&WriteWorkflowDraftInput {
            cwd: Some(&cwd),
            name: &resolve_workflow_draft_name(snapshot.name.as_deref(), phases),
            source: &script,
        })
        .map(|draft| draft.path),
    };

    // (8) The amend. The `settings-` prefix.
    let tool_call_id = format!("settings-{}", zc_libs::ids::uuid_v4());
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
    let subagent_model = parse_workflow_subagent_model(next.subagent_model.as_deref())
        .map_err(|error| RuntimeError::from(*error))?;
    let model_bindings = model_selections.map(|selections| {
        let mut record = JsRecord::new();
        for (name, selection) in selections {
            record.insert(name, selection);
        }
        record
    });
    let amended = port.amend(
        &DynamicWorkflowRunAmendRequest {
            script_text: script.clone(),
            cwd: cwd.clone(),
            predecessor_run_id: input.run_id.clone(),
            name: None,
            parent_session_id: Some(session_id.clone()),
            tool_call_id: Some(tool_call_id.clone()),
            phase_names,
            max_concurrency: next.max_concurrency.map(|value| value as f64),
            subagent_model,
            model_bindings,
            script_path,
            phase_alongside,
            // The predecessor's own script reads the predecessor's launch arguments.
            inherit_args: Some(True),
            trace: trace_context.clone(),
        },
        &CancelToken::new(),
    );
    let (new_run_id, superseded_run_id) = match amended {
        Err(error) => {
            return Ok(AmendWorkflowRunSettingsResult::rejected_with(
                AmendWorkflowRunSettingsRejection::StartFailed,
                error.to_string(),
            ));
        }
        Ok(DynamicWorkflowRunAmendResult::Refused { reason }) => {
            return Ok(AmendWorkflowRunSettingsResult::rejected(match reason {
                DynamicWorkflowRunAmendRefusalReason::RunNotFound => {
                    AmendWorkflowRunSettingsRejection::NotFound
                }
                DynamicWorkflowRunAmendRefusalReason::MissingBoundaries => {
                    AmendWorkflowRunSettingsRejection::MissingBoundaries
                }
            }));
        }
        Ok(DynamicWorkflowRunAmendResult::Amended {
            run_id,
            superseded_run_id,
        }) => (run_id, superseded_run_id),
    };

    // Only the run's own name: an unnamed run carries no name.
    let name = display_name_of_snapshot(&snapshot);
    let amend = WorkflowSettingsAmendMeta {
        predecessor_run_id: Some(input.run_id.clone()),
        subagent_model: model_changed.then(|| WorkflowSettingsAmendSubagentModel {
            from: current.subagent_model.clone(),
            to: next.subagent_model.clone(),
        }),
        max_concurrency: bound_changed.then(|| WorkflowSettingsAmendMaxConcurrency {
            from: to_u64(current.max_concurrency),
            to: to_u64(next.max_concurrency),
        }),
        // The wire key `ceiling` holds the default concurrency D.
        ceiling: to_u64(default_concurrency),
    };

    // (9)(10) Failures from here are only logged: the new run is in flight.
    let bookkeeping = (|| -> Result<(), RuntimeError> {
        let mut tool_input = Map::new();
        tool_input.insert("run_id".into(), Value::String(input.run_id.clone()));
        if let Some(name) = &name {
            tool_input.insert("name".into(), Value::String(name.clone()));
        }
        let tool_call = ExecutableToolCall {
            model_call_wrapper: None,
            id: tool_call_id.clone(),
            name: AMEND_WORKFLOW_TOOL_NAME.to_string(),
            input: Value::Object(tool_input),
        };
        let mut output = Map::new();
        output.insert("backgroundTaskId".into(), Value::String(new_run_id.clone()));
        output.insert("status".into(), Value::String("backgrounded".into()));
        let executor = executor.clone().ok_or_else(|| {
            RuntimeError::new(
                "Cannot read properties of undefined (reading 'trackExternalBackgroundTask')",
            )
        })?;
        executor.track_external_background_task(&tool_call, &output, &trace_context, None)?;
        activate_dynamic_workflow_tools(
            runtime,
            ActivateDynamicWorkflowToolsInput {
                source: DynamicWorkflowActivationSource::RunControl,
                trace_context: Some(trace_context.clone()),
            },
        );
        let display = display_of_analysis(&analysis, None)
            .filter(|display| matches!(display, ToolResultDisplayPayload::CreateWorkflow(_)));
        let mut meta = json!({
            "runId": new_run_id,
            "toolCallId": tool_call_id,
            "amend": amend,
        });
        if let Some(name) = &name {
            meta["name"] = json!(name);
        }
        if let Some(display) = display {
            meta["display"] = serde_json::to_value(display)
                .map_err(|error| RuntimeError::new(error.to_string()))?;
        }
        let meta: WorkflowLaunchMeta =
            serde_json::from_value(meta).map_err(|error| RuntimeError::new(error.to_string()))?;
        enqueue_settings_turn(
            runtime,
            SettingsTurn {
                text: build_settings_message_text(&SettingsMessageTextInput {
                    name: name.clone(),
                    previous: input.run_id.clone(),
                    run_id: new_run_id.clone(),
                    superseded: superseded_run_id.is_some(),
                    amend: amend.clone(),
                }),
                meta: bound_meta(meta)?,
                // The session is surely persisted by now; an honest value is enough.
                title_input: name.clone().unwrap_or_else(|| input.run_id.clone()),
                trace_context: trace_context.clone(),
            },
        );
        Ok(())
    })();
    if let Err(error) = bookkeeping
        && let Some(logger) = &logger
    {
        logger.error(
            "Workflow settings amended but post-amend bookkeeping failed",
            Some(&error),
            Some(&trace_log_context(
                &trace_context,
                json!({
                    "event": "dynamic_workflow.settings.post_amend_failed",
                    "module": "core.runtime",
                    "runId": new_run_id,
                    "toolCallId": tool_call_id,
                }),
            )),
        );
    }

    Ok(AmendWorkflowRunSettingsResult::Amended {
        run_id: new_run_id,
        tool_call_id,
        superseded_run_id,
    })
}

/// The in-place ending: the same runId, no `supersededRunId`, no second background task. The
/// settings turn is still recorded, with no `predecessorRunId` (absent = in place) and no
/// `display` (this path does not compile).
fn retuned_settings(
    runtime: &AgentRuntime,
    answer: RetunedAnswer,
    name: Option<String>,
    run_id: &str,
    trace_context: &TraceContext,
) -> AmendWorkflowRunSettingsResult {
    let tool_call_id = format!("settings-{}", zc_libs::ids::uuid_v4());
    let RetunedAnswer {
        max_concurrency,
        previous,
        default_concurrency,
    } = answer;
    let amend = WorkflowSettingsAmendMeta {
        predecessor_run_id: None,
        subagent_model: None,
        max_concurrency: Some(WorkflowSettingsAmendMaxConcurrency {
            from: to_u64((previous != default_concurrency).then_some(previous)),
            to: to_u64((max_concurrency != default_concurrency).then_some(max_concurrency)),
        }),
        ceiling: to_u64(Some(default_concurrency)),
    };
    let queued = (|| -> Result<(), RuntimeError> {
        let mut meta = json!({ "runId": run_id, "toolCallId": tool_call_id, "amend": amend });
        if let Some(name) = &name {
            meta["name"] = json!(name);
        }
        let meta: WorkflowLaunchMeta =
            serde_json::from_value(meta).map_err(|error| RuntimeError::new(error.to_string()))?;
        enqueue_settings_turn(
            runtime,
            SettingsTurn {
                text: build_settings_message_text(&SettingsMessageTextInput {
                    name: name.clone(),
                    previous: run_id.to_string(),
                    run_id: run_id.to_string(),
                    superseded: false,
                    amend: amend.clone(),
                }),
                meta: bound_meta(meta)?,
                title_input: name.clone().unwrap_or_else(|| run_id.to_string()),
                trace_context: trace_context.clone(),
            },
        );
        Ok(())
    })();
    if let Err(error) = queued {
        // Log and go: the bound has already taken effect.
        let logger = runtime.lock().logger.clone();
        if let Some(logger) = logger {
            logger.error(
                "Workflow run retuned but the settings turn could not be queued",
                Some(&error),
                Some(&trace_log_context(
                    trace_context,
                    json!({
                        "event": "dynamic_workflow.settings.post_retune_failed",
                        "module": "core.runtime",
                        "runId": run_id,
                        "toolCallId": tool_call_id,
                    }),
                )),
            );
        }
    }
    AmendWorkflowRunSettingsResult::Amended {
        run_id: run_id.to_string(),
        tool_call_id,
        superseded_run_id: None,
    }
}

/// The `ok: true` member of `DynamicWorkflowRunRetuneResult` (the original's
/// `Extract<..., { ok: true }>`).
struct RetunedAnswer {
    max_concurrency: i64,
    previous: i64,
    default_concurrency: i64,
}

/// The run's own name (absent when unnamed): never the run id as a title.
fn display_name_of_snapshot(snapshot: &DynamicWorkflowRunSnapshot) -> Option<String> {
    let trimmed = snapshot
        .name
        .as_deref()?
        .trim_matches(zc_json::number::is_js_whitespace);
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Pinned by `lanes/t5/workflow_start_settings_probe.ts` (run 2026-12-21).
#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use zc_contracts::interfaces::dynamic_workflow_run_port::{
        DynamicWorkflowRunCancelInitiator, DynamicWorkflowRunEventPage,
        DynamicWorkflowRunEventsResult, DynamicWorkflowRunPort, DynamicWorkflowRunSubmitRequest,
        DynamicWorkflowRunSubmitResult,
    };
    use zc_contracts::interfaces::session_port::PortError;

    use super::*;
    use crate::runtime::agent_runtime::test_support::{
        test_deps, test_runtime, test_runtime_with, test_session_id,
    };
    use crate::runtime::types::AgentRuntimeConfig;

    /// A port that answers one snapshot (or none) and offers `amend`.
    struct SnapshotPort {
        snapshot: Option<Value>,
    }

    impl DynamicWorkflowRunPort for SnapshotPort {
        fn implements(&self, method: DynamicWorkflowRunOptionalMethod) -> bool {
            method == DynamicWorkflowRunOptionalMethod::Amend
        }
        fn submit(
            &self,
            _request: &DynamicWorkflowRunSubmitRequest,
            _cancel: &CancelToken,
        ) -> Result<DynamicWorkflowRunSubmitResult, PortError> {
            Err(PortError::Unsupported { method: "submit" })
        }
        fn get_task(
            &self,
            _task_id: &str,
        ) -> Result<Option<DynamicWorkflowRunSnapshot>, PortError> {
            Ok(self.snapshot.clone().map(|snapshot| {
                serde_json::from_value(snapshot).expect("the fixture snapshot parses")
            }))
        }
        fn wait_for_task(
            &self,
            _task_id: &str,
            _cancel: &CancelToken,
        ) -> Result<Option<DynamicWorkflowRunSnapshot>, PortError> {
            Err(PortError::Unsupported {
                method: "waitForTask",
            })
        }
        fn cancel(
            &self,
            _run_id: &str,
            _initiator: Option<&DynamicWorkflowRunCancelInitiator>,
        ) -> Result<bool, PortError> {
            Err(PortError::Unsupported { method: "cancel" })
        }
        fn list_events(
            &self,
            _run_id: &str,
            _options: &DynamicWorkflowRunEventPage,
        ) -> Result<DynamicWorkflowRunEventsResult, PortError> {
            Err(PortError::Unsupported {
                method: "listEvents",
            })
        }
    }

    fn amend_over(snapshot: Option<Value>) -> Value {
        let mut deps = test_deps();
        deps.dynamic_workflow_run_port = Some(Arc::new(SnapshotPort { snapshot }));
        let runtime = test_runtime_with(AgentRuntimeConfig::default(), deps);
        amend_workflow_run_settings(
            &runtime,
            AmendWorkflowRunSettingsInput {
                run_id: "r1".to_string(),
                ..AmendWorkflowRunSettingsInput::default()
            },
        )
        .expect("no port error")
        .to_json()
    }

    fn snapshot(parent: &str, run_status: &str) -> Value {
        json!({
            "runId": "r1", "taskId": "r1", "startedAt": 0, "status": "running",
            "parentSessionId": parent, "runStatus": run_status,
        })
    }

    #[test]
    fn without_an_amend_port_the_settings_fail_to_start() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let result = amend_workflow_run_settings(
            &runtime,
            AmendWorkflowRunSettingsInput {
                run_id: "r1".to_string(),
                ..AmendWorkflowRunSettingsInput::default()
            },
        )
        .expect("no port error");
        assert_eq!(
            result.to_json(),
            json!({"ok":false,"reason":"start_failed","message":"dynamic workflow amend unavailable"})
        );
    }

    #[test]
    fn the_refusals_before_the_script_is_read() {
        let own = test_session_id().to_string();
        assert_eq!(amend_over(None), json!({"ok":false,"reason":"not_found"}));
        assert_eq!(
            amend_over(Some(snapshot("s-other", "pending"))),
            json!({"ok":false,"reason":"not_found"})
        );
        assert_eq!(
            amend_over(Some(snapshot(&own, "completed"))),
            json!({"ok":false,"reason":"not_configurable"})
        );
        assert_eq!(
            amend_over(Some(snapshot(&own, "pending"))),
            json!({"ok":false,"reason":"unchanged"})
        );
    }
}
