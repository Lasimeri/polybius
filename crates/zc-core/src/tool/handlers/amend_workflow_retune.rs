//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/amend-workflow-retune.ts` (263 lines).
//!
//! The in-place concurrency retune of AmendWorkflow: a concurrency-only amend of a live run goes
//! to `port.retuneConcurrency` instead of starting a new run; when the port refuses (the run
//! settled or is not executed here) the call falls back to an ordinary amend or fails.
//!
//! Differences: a port without `retuneConcurrency` / `defaultConcurrency` / `getTask` (absent
//! optional members in the original) is a port whose call answers `Err`; such an answer reads
//! as absent. Results that the original returns as `{result: true, input}` are `Value` inputs.

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunOptionalMethod, DynamicWorkflowRunPort,
};
use zc_contracts::interfaces::dynamic_workflow_run_retune_port::{
    DynamicWorkflowRunRetuneRefusalReason, DynamicWorkflowRunRetuneRequest,
    DynamicWorkflowRunRetuneResult,
};
use zc_contracts::tools::amend_workflow::{
    AmendWorkflowInput, AmendWorkflowPredecessor, amend_workflow_input_schema,
    is_amend_workflow_owned_predecessor,
};
use zc_contracts::tools::contract::True;
use zc_contracts::tools::create_workflow::{CreateWorkflowOutput, CreateWorkflowRetuned};
use zc_contracts::tools::list_workflow_runs::WorkflowRunLifecycleStatus;
use zc_json::Maybe;

use crate::tool::handlers::amend_workflow_source::{
    ResolveAmendScriptOptions, amend_workflow_error_code, describe_predecessor,
    resolve_amend_max_concurrency, resolve_amend_script,
};
use crate::tool::handlers::create_workflow_source::normalize_workflow_max_concurrency;
use crate::tool::handlers::workflow_run_introspection::workflow_run_not_found_failure;
use crate::tool::types::{ToolExecutionContext, ToolHandlerFailure};

/// `isConcurrencyOnlyAmend(model)`.
pub fn is_concurrency_only_amend(model: &AmendWorkflowInput) -> bool {
    !model.max_concurrency.is_absent()
        && model.script.is_none()
        && model.path.is_none()
        && model.subagent_model.is_absent()
        && model.name.is_none()
}

fn is_live(status: WorkflowRunLifecycleStatus) -> bool {
    matches!(
        status,
        WorkflowRunLifecycleStatus::Pending | WorkflowRunLifecycleStatus::Running
    )
}

fn implements(port: &dyn DynamicWorkflowRunPort, method: DynamicWorkflowRunOptionalMethod) -> bool {
    port.implements(method)
}

fn default_concurrency(port: &dyn DynamicWorkflowRunPort) -> Option<i64> {
    if !implements(port, DynamicWorkflowRunOptionalMethod::DefaultConcurrency) {
        return None;
    }
    port.default_concurrency().ok()
}

/// The options of `resolveConcurrencyRetuneRoute`.
pub struct ConcurrencyRetuneRouteOptions<'a> {
    pub model: &'a AmendWorkflowInput,
    pub port: &'a dyn DynamicWorkflowRunPort,
    pub predecessor: &'a AmendWorkflowPredecessor,
    pub inherited: Option<i64>,
}

/// `resolveConcurrencyRetuneRoute(options)`: `None` when the call is not a live retune (the
/// ordinary amend continues); `Some(Ok(input))` the retune input; `Some(Err)` an unchanged bound.
pub fn resolve_concurrency_retune_route(
    options: &ConcurrencyRetuneRouteOptions<'_>,
) -> Option<Result<Value, ToolHandlerFailure>> {
    let model = options.model;
    if !is_concurrency_only_amend(model) {
        return None;
    }
    if !is_live(options.predecessor.status) {
        return None;
    }
    if !implements(
        options.port,
        DynamicWorkflowRunOptionalMethod::RetuneConcurrency,
    ) {
        return None;
    }

    let requested = model.max_concurrency.value_ref().copied();
    let default = default_concurrency(options.port);
    if let Some(unchanged) =
        refuse_unchanged_bound(&model.run_id, requested, options.inherited, default)
    {
        return Some(Err(unchanged));
    }
    Some(Ok(json!({
        "run_id": model.run_id,
        "max_concurrency": requested,
        "predecessor": serde_json::to_value(options.predecessor).unwrap_or(Value::Null),
    })))
}

/// `refuseUnchangedBound(runId, requested, inherited, defaultConcurrency)`.
fn refuse_unchanged_bound(
    run_id: &str,
    requested: Option<i64>,
    inherited: Option<i64>,
    default_concurrency: Option<i64>,
) -> Option<ToolHandlerFailure> {
    let current = inherited.or(default_concurrency)?;
    let next = match requested {
        None => default_concurrency?,
        Some(requested) => normalize_workflow_max_concurrency(requested as f64) as i64,
    };
    if current != next {
        return None;
    }
    Some(retune_unchanged_failure(
        run_id,
        Some(current),
        default_concurrency,
    ))
}

/// The answer of `runConcurrencyRetune`.
pub enum ConcurrencyRetuneAnswer {
    Output(Box<CreateWorkflowOutput>),
    Failure(ToolHandlerFailure),
}

/// `runConcurrencyRetune(parsed, context)`: `None` when the port cannot retune or refused with
/// `not_live` (the handler falls back to an amend).
pub fn run_concurrency_retune(
    parsed: &AmendWorkflowInput,
    context: &ToolExecutionContext,
) -> Option<ConcurrencyRetuneAnswer> {
    let port = context.dynamic_workflow_run_port.as_deref()?;
    if !implements(port, DynamicWorkflowRunOptionalMethod::RetuneConcurrency) {
        return None;
    }
    let answer = port
        .retune_concurrency(&DynamicWorkflowRunRetuneRequest {
            run_id: parsed.run_id.clone(),
            max_concurrency: parsed.max_concurrency.value_ref().copied(),
        })
        .ok()?;
    match answer {
        DynamicWorkflowRunRetuneResult::Retuned {
            max_concurrency,
            previous,
            default_concurrency,
        } => Some(ConcurrencyRetuneAnswer::Output(Box::new(
            CreateWorkflowOutput {
                diagnostics: Vec::new(),
                ok: true,
                response: retune_response(&parsed.run_id, max_concurrency, default_concurrency),
                causality_graph: None,
                status: None,
                background_task_id: None,
                retuned: Some(CreateWorkflowRetuned {
                    run_id: parsed.run_id.clone(),
                    max_concurrency,
                    previous,
                    default_concurrency,
                }),
                fill: None,
            },
        ))),
        DynamicWorkflowRunRetuneResult::Refused {
            reason: DynamicWorkflowRunRetuneRefusalReason::Unchanged,
            current,
        } => Some(ConcurrencyRetuneAnswer::Failure(retune_unchanged_failure(
            &parsed.run_id,
            current,
            default_concurrency(port),
        ))),
        DynamicWorkflowRunRetuneResult::Refused { .. } => None,
    }
}

/// `resolveRetuneFallbackAmend(parsed, context)`: the run settled (or is not executed here)
/// between resolveInput and the handler; an owned predecessor becomes an ordinary amend input.
pub fn resolve_retune_fallback_amend(
    parsed: &AmendWorkflowInput,
    context: &ToolExecutionContext,
) -> Result<Value, ToolHandlerFailure> {
    let port = context.dynamic_workflow_run_port.as_deref();
    let snapshot = port.and_then(|port| port.get_task(&parsed.run_id).ok().flatten());
    let Some(snapshot) = snapshot else {
        return Err(predecessor_not_found_failure(&parsed.run_id));
    };
    let predecessor = describe_predecessor(&snapshot, Some(&context.session_id));
    let predecessor_value = serde_json::to_value(&predecessor).unwrap_or(Value::Null);
    if !is_amend_workflow_owned_predecessor(Some(&predecessor_value)) {
        return Err(if is_live(predecessor.status) {
            not_retunable_failure(&parsed.run_id)
        } else {
            run_settled_failure(&parsed.run_id)
        });
    }
    let script = resolve_amend_script(&ResolveAmendScriptOptions {
        model: parsed,
        cwd: &context.working_directory,
        port,
        predecessor_script_path: snapshot.script_path.as_deref(),
    })?;
    let mut input = Map::new();
    input.insert("run_id".to_string(), Value::String(parsed.run_id.clone()));
    input.insert("script".to_string(), Value::String(script.fields.script));
    if let Some(path) = script.fields.path {
        input.insert("path".to_string(), Value::String(path));
    }
    if let Some(offset) = script.fields.script_line_offset {
        input.insert("script_line_offset".to_string(), Value::from(offset));
    }
    let requested = match parsed.max_concurrency {
        Maybe::Absent => Maybe::Absent,
        Maybe::Null => Maybe::Null,
        Maybe::Value(value) => Maybe::Value(value as f64),
    };
    if let Some(limit) = resolve_amend_max_concurrency(requested, None) {
        input.insert("max_concurrency".to_string(), Value::from(limit as i64));
    }
    let mut predecessor = predecessor;
    if script.inherited {
        predecessor.script_inherited = Some(True);
    }
    input.insert(
        "predecessor".to_string(),
        serde_json::to_value(&predecessor).unwrap_or(Value::Null),
    );
    zc_schema::zod3::parse(&amend_workflow_input_schema(), &Value::Object(input)).map_err(|error| {
        ToolHandlerFailure {
            result: false,
            error_code: amend_workflow_error_code::AMEND_UNAVAILABLE,
            message: error.to_string(),
        }
    })
}

/// `predecessorNotFoundFailure(runId)`.
fn predecessor_not_found_failure(run_id: &str) -> ToolHandlerFailure {
    let base = workflow_run_not_found_failure(run_id);
    ToolHandlerFailure {
        message: format!(
            "{} Nothing was stopped or created: `run_id` pointed at a run that does not exist \u{2014} pass an existing run's ID (see ListWorkflowRuns), or start a fresh run with CreateWorkflow.",
            base.message
        ),
        ..base
    }
}

/// `describeBoundInForce(bound, defaultConcurrency)`.
fn describe_bound_in_force(bound: Option<i64>, default_concurrency: Option<i64>) -> String {
    match bound {
        Some(bound) if Some(bound) != default_concurrency => {
            if bound == 1 {
                "already runs at most 1 subagent at once".to_string()
            } else {
                format!("already runs at most {bound} subagents at once")
            }
        }
        _ => match default_concurrency {
            None => "already runs at the default parallelism".to_string(),
            Some(default) => format!(
                "already runs at the default parallelism (at most {default} subagents at once)"
            ),
        },
    }
}

/// `retuneUnchangedFailure(runId, current, defaultConcurrency)`.
pub fn retune_unchanged_failure(
    run_id: &str,
    current: Option<i64>,
    default_concurrency: Option<i64>,
) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: amend_workflow_error_code::RETUNE_UNCHANGED,
        message: format!(
            "workflow_retune_unchanged: run {run_id} {}, so there is nothing to change. Nothing was stopped, created or changed \u{2014} pass a different `max_concurrency`, or a revised script if you meant to amend the run.",
            describe_bound_in_force(current, default_concurrency)
        ),
    }
}

/// `runSettledFailure(runId)`.
pub fn run_settled_failure(run_id: &str) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: amend_workflow_error_code::RUN_SETTLED,
        message: format!(
            "workflow_run_settled: run {run_id} settled before the new parallelism limit could take hold, so there is nothing running to retune. Nothing was stopped, created or changed \u{2014} call AmendWorkflow again if you want a new run of it under that limit."
        ),
    }
}

/// `notRetunableFailure(runId)`.
pub fn not_retunable_failure(run_id: &str) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: amend_workflow_error_code::NOT_RETUNABLE,
        message: format!(
            "workflow_run_not_retunable: run {run_id} is not being executed by this agent, so its parallelism cannot be changed in place. Nothing was stopped, created or changed \u{2014} call AmendWorkflow again if you want a new run of it under that limit."
        ),
    }
}

/// `retuneResponse(runId, answer)`.
fn retune_response(run_id: &str, max_concurrency: i64, default_concurrency: i64) -> String {
    let count = if max_concurrency == 1 {
        "at most 1 subagent runs at once".to_string()
    } else {
        format!("at most {max_concurrency} subagents run at once")
    };
    let bound = if max_concurrency == default_concurrency {
        format!("{count} (the default)")
    } else {
        count
    };
    format!(
        "Applied to the running run {run_id}; {bound}. Run {run_id} keeps running under it: nothing was stopped and no new run was started."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every expected value printed by lanes/t14/amend_probe.ts (2026-12-21), which runs the
    /// original retune functions (`retuneResponse` observed through `runConcurrencyRetune`).
    #[test]
    fn the_bound_in_force_reads_like_the_original() {
        let failure = |value: ToolHandlerFailure| serde_json::to_string(&value).expect("encodes");
        assert_eq!(
            failure(retune_unchanged_failure("r", Some(4), Some(4))),
            "{\"result\":false,\"errorCode\":27,\"message\":\"workflow_retune_unchanged: run r already runs at the default parallelism (at most 4 subagents at once), so there is nothing to change. Nothing was stopped, created or changed \u{2014} pass a different `max_concurrency`, or a revised script if you meant to amend the run.\"}"
        );
        assert_eq!(
            failure(retune_unchanged_failure("r", Some(1), Some(4))),
            "{\"result\":false,\"errorCode\":27,\"message\":\"workflow_retune_unchanged: run r already runs at most 1 subagent at once, so there is nothing to change. Nothing was stopped, created or changed \u{2014} pass a different `max_concurrency`, or a revised script if you meant to amend the run.\"}"
        );
        assert_eq!(
            failure(retune_unchanged_failure("r", Some(3), Some(4))),
            "{\"result\":false,\"errorCode\":27,\"message\":\"workflow_retune_unchanged: run r already runs at most 3 subagents at once, so there is nothing to change. Nothing was stopped, created or changed \u{2014} pass a different `max_concurrency`, or a revised script if you meant to amend the run.\"}"
        );
        assert_eq!(
            failure(run_settled_failure("r")),
            "{\"result\":false,\"errorCode\":28,\"message\":\"workflow_run_settled: run r settled before the new parallelism limit could take hold, so there is nothing running to retune. Nothing was stopped, created or changed \u{2014} call AmendWorkflow again if you want a new run of it under that limit.\"}"
        );
        assert_eq!(
            failure(not_retunable_failure("r")),
            "{\"result\":false,\"errorCode\":29,\"message\":\"workflow_run_not_retunable: run r is not being executed by this agent, so its parallelism cannot be changed in place. Nothing was stopped, created or changed \u{2014} call AmendWorkflow again if you want a new run of it under that limit.\"}"
        );
        assert_eq!(
            retune_response("r", 2, 4),
            "Applied to the running run r; at most 2 subagents run at once. Run r keeps running under it: nothing was stopped and no new run was started."
        );
    }
}
