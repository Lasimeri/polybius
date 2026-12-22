//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/amend-workflow-source.ts` (266 lines).
//!
//! The source side of AmendWorkflow: the local failure codes, the at-most-one-source rule, the
//! three-state concurrency bound, the predecessor fact block, the script resolution of the three
//! sources and the "file not edited" pre-check.
//!
//! Differences: a port without `getScript` (the original's `typeof port.getScript !==
//! "function"`) is a port whose `implements(GetScript)` is false; a `get_script` call that fails
//! reads as "no stored script" (the original lets the rejection through).

use serde_json::Value;
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunOptionalMethod, DynamicWorkflowRunPort, DynamicWorkflowRunSnapshot,
};
use zc_contracts::tools::amend_workflow::{
    AMEND_WORKFLOW_SOURCE_ERROR, AmendWorkflowInput, AmendWorkflowPredecessor,
    amend_workflow_input_schema,
};
use zc_contracts::tools::list_workflow_runs::WorkflowRunLifecycleStatus;
use zc_json::Maybe;

use crate::tool::handlers::create_workflow_source::normalize_workflow_max_concurrency;
use crate::tool::handlers::workflow_path_source::{
    ReadWorkflowScriptFileOptions, WorkflowScriptFileResult, read_workflow_script_file,
};
use crate::tool::types::ToolHandlerFailure;

/// `AMEND_WORKFLOW_ERROR_CODE`: log values only (the discriminant is the message prefix).
pub mod amend_workflow_error_code {
    pub const AMEND_UNAVAILABLE: i64 = 21;
    pub const MISSING_BOUNDARIES: i64 = 22;
    pub const SUBAGENT_MODEL: i64 = 23;
    pub const SCRIPT_UNCHANGED: i64 = 24;
    pub const SCRIPT_FILE: i64 = 25;
    pub const SCRIPT_UNAVAILABLE: i64 = 26;
    pub const RETUNE_UNCHANGED: i64 = 27;
    pub const RUN_SETTLED: i64 = 28;
    pub const NOT_RETUNABLE: i64 = 29;
}

/// The input-level violation (both sources given), the same 400 as CreateWorkflow.
const AMEND_WORKFLOW_INPUT_FAILURE_CODE: i64 = 400;

/// `validateAmendWorkflowSource(input)`: at most one revised script (both omitted keeps the
/// predecessor's script).
pub fn validate_amend_workflow_source(input: &Value) -> Result<(), ToolHandlerFailure> {
    let Ok(parsed) = zc_schema::zod3::parse(&amend_workflow_input_schema(), input) else {
        return Ok(());
    };
    let given = |key: &str| parsed.get(key).is_some_and(|value| !value.is_null());
    if given("script") && given("path") {
        return Err(ToolHandlerFailure {
            result: false,
            error_code: AMEND_WORKFLOW_INPUT_FAILURE_CODE,
            message: AMEND_WORKFLOW_SOURCE_ERROR.to_string(),
        });
    }
    Ok(())
}

/// Why no script can be kept: the record has none, or the host cannot read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptUnavailableCause {
    Record,
    Host,
}

/// `scriptUnavailableFailure(runId, cause)`.
pub fn script_unavailable_failure(
    run_id: &str,
    cause: ScriptUnavailableCause,
) -> ToolHandlerFailure {
    let why = match cause {
        ScriptUnavailableCause::Record => {
            format!("run {run_id} has no stored script to keep (it predates script persistence)")
        }
        ScriptUnavailableCause::Host => {
            format!("this host cannot read run {run_id}'s stored script")
        }
    };
    ToolHandlerFailure {
        result: false,
        error_code: amend_workflow_error_code::SCRIPT_UNAVAILABLE,
        message: format!(
            "workflow_amend_script_unavailable: {why}, so the script cannot be omitted here \u{2014} pass the whole script as `script`, or its file as `path`. Nothing was stopped or created."
        ),
    }
}

/// `resolveAmendMaxConcurrency(requested, inherited)`: a number floors to at least 1, `null`
/// clears, omitted keeps the predecessor's bound. `None` is the absent key.
pub fn resolve_amend_max_concurrency(requested: Maybe<f64>, inherited: Option<f64>) -> Option<f64> {
    let resolved = match requested {
        Maybe::Null => return None,
        Maybe::Value(value) => Some(value),
        Maybe::Absent => inherited,
    };
    resolved.map(normalize_workflow_max_concurrency)
}

/// `describePredecessor(snapshot, sessionId)`.
pub fn describe_predecessor(
    snapshot: &DynamicWorkflowRunSnapshot,
    session_id: Option<&str>,
) -> AmendWorkflowPredecessor {
    // The two status unions have the same members; they cross by their wire string.
    let status = snapshot
        .run_status
        .as_ref()
        .and_then(|status| serde_json::to_value(status).ok())
        .and_then(|status| serde_json::from_value(status).ok())
        .unwrap_or(WorkflowRunLifecycleStatus::Running);
    AmendWorkflowPredecessor {
        name: snapshot.name.clone(),
        status,
        stop_reason: snapshot
            .stop_reason
            .as_ref()
            .and_then(|reason| serde_json::to_value(reason).ok())
            .and_then(|reason| serde_json::from_value(reason).ok()),
        owned_by_this_session: session_id.is_some()
            && snapshot.parent_session_id.is_some()
            && snapshot.parent_session_id.as_deref() == session_id,
        script_inherited: None,
        introduces_providers: None,
    }
}

/// The normalized script fields (the same shape for the three sources).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmendScriptFields {
    pub script: String,
    pub path: Option<String>,
    pub script_line_offset: Option<i64>,
}

/// `AmendScriptResolution` (success arm).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmendScriptResolved {
    pub fields: AmendScriptFields,
    pub described: Option<String>,
    pub inherited: bool,
}

/// The options of `resolveAmendScript`.
pub struct ResolveAmendScriptOptions<'a> {
    pub model: &'a AmendWorkflowInput,
    pub cwd: &'a str,
    pub port: Option<&'a dyn DynamicWorkflowRunPort>,
    /// The predecessor snapshot's script file (absolute), to re-home a kept script.
    pub predecessor_script_path: Option<&'a str>,
}

fn stored_script(port: &dyn DynamicWorkflowRunPort, run_id: &str) -> Option<String> {
    port.get_script(run_id).ok().flatten()
}

/// `resolveAmendScript(options)`: `path` reads the file (its metadata block stripped, its
/// declarations ignored), `script` is taken as is, both omitted reads the predecessor's stored
/// script through the port and re-homes it.
pub fn resolve_amend_script(
    options: &ResolveAmendScriptOptions<'_>,
) -> Result<AmendScriptResolved, ToolHandlerFailure> {
    let model = options.model;
    if let Some(path) = model.path.as_deref() {
        let read = read_workflow_script_file(&ReadWorkflowScriptFileOptions {
            cwd: options.cwd,
            input_path: path,
            parse_frontmatter: None,
        });
        return match read {
            WorkflowScriptFileResult::Failed { message } => Err(ToolHandlerFailure {
                result: false,
                error_code: amend_workflow_error_code::SCRIPT_FILE,
                message: format!(
                    "workflow_script_file_unreadable: {message} Nothing was stopped or created."
                ),
            }),
            WorkflowScriptFileResult::Ok { file } => Ok(AmendScriptResolved {
                inherited: false,
                described: Some(file.described.clone()),
                fields: AmendScriptFields {
                    script: file.script.clone(),
                    path: Some(file.path.clone()),
                    script_line_offset: (file.body_line_offset != 0)
                        .then_some(file.body_line_offset),
                },
            }),
        };
    }
    if let Some(script) = model.script.as_deref() {
        return Ok(AmendScriptResolved {
            inherited: false,
            described: None,
            fields: AmendScriptFields {
                script: script.to_string(),
                path: None,
                script_line_offset: None,
            },
        });
    }
    let Some(port) = options
        .port
        .filter(|port| port.implements(DynamicWorkflowRunOptionalMethod::GetScript))
    else {
        return Err(script_unavailable_failure(
            &model.run_id,
            ScriptUnavailableCause::Host,
        ));
    };
    let Some(stored) = stored_script(port, &model.run_id).filter(|stored| !stored.is_empty())
    else {
        return Err(script_unavailable_failure(
            &model.run_id,
            ScriptUnavailableCause::Record,
        ));
    };
    let kept = resolve_kept_script_file(options.cwd, options.predecessor_script_path, &stored);
    Ok(AmendScriptResolved {
        inherited: true,
        described: kept.as_ref().map(|kept| kept.described.clone()),
        fields: AmendScriptFields {
            script: stored,
            path: kept.as_ref().map(|kept| kept.path.clone()),
            script_line_offset: kept
                .as_ref()
                .map(|kept| kept.line_offset)
                .filter(|offset| *offset != 0),
        },
    })
}

/// A kept script's file (`resolveKeptScriptFile` result).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptScriptFile {
    pub path: String,
    pub described: String,
    pub line_offset: i64,
}

/// `resolveKeptScriptFile({cwd, scriptPath, script})`: the predecessor's script file when it
/// still holds exactly the kept bytes; otherwise `None` (the caller writes a fresh draft).
pub fn resolve_kept_script_file(
    cwd: &str,
    script_path: Option<&str>,
    script: &str,
) -> Option<KeptScriptFile> {
    let script_path = script_path?;
    let WorkflowScriptFileResult::Ok { file } =
        read_workflow_script_file(&ReadWorkflowScriptFileOptions {
            cwd,
            input_path: script_path,
            parse_frontmatter: None,
        })
    else {
        return None;
    };
    if file.script != script {
        return None;
    }
    Some(KeptScriptFile {
        path: file.path.clone(),
        described: file.described.clone(),
        line_offset: file.body_line_offset,
    })
}

/// The options of `refuseUnchangedScript`.
pub struct RefuseUnchangedScriptOptions<'a> {
    pub port: &'a dyn DynamicWorkflowRunPort,
    /// The model's input (before normalization).
    pub model: &'a AmendWorkflowInput,
    pub resolved_script: &'a str,
    pub described: Option<&'a str>,
}

/// `refuseUnchangedScript(options)`: only for a model-given `path`, only when nothing else
/// changes, and only when the port can read the stored script.
pub fn refuse_unchanged_script(
    options: &RefuseUnchangedScriptOptions<'_>,
) -> Option<ToolHandlerFailure> {
    let model = options.model;
    let path = model.path.as_deref()?;
    if !model.max_concurrency.is_absent() || !model.subagent_model.is_absent() {
        return None;
    }
    if !options
        .port
        .implements(DynamicWorkflowRunOptionalMethod::GetScript)
    {
        return None;
    }
    let previous = stored_script(options.port, &model.run_id)?;
    if previous != options.resolved_script {
        return None;
    }
    Some(ToolHandlerFailure {
        result: false,
        error_code: amend_workflow_error_code::SCRIPT_UNCHANGED,
        message: format!(
            "workflow_script_unchanged: {} is byte-for-byte the script run {} was started with, so amending it would repeat that run exactly. Edit the file first, then call AmendWorkflow again with the same `path`; to change only the settings, pass them and omit `path`; to continue a stopped run under the same script, use ResumeWorkflowRun. Nothing was stopped or created.",
            options.described.unwrap_or(path),
            model.run_id
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_concurrency_bound_has_three_states() {
        assert_eq!(resolve_amend_max_concurrency(Maybe::Null, Some(3.0)), None);
        assert_eq!(
            resolve_amend_max_concurrency(Maybe::Absent, Some(3.0)),
            Some(3.0)
        );
        assert_eq!(
            resolve_amend_max_concurrency(Maybe::Value(0.4), None),
            Some(1.0)
        );
        assert_eq!(resolve_amend_max_concurrency(Maybe::Absent, None), None);
    }

    #[test]
    fn both_sources_are_refused() {
        // lanes/t14/amend_probe.ts, lines validateBoth and validateOne (and maxNull3,
        // maxAbsent3, max04, maxAbsentAbsent for the test above: `{}` reads as `None`).
        let input = serde_json::json!({ "run_id": "r", "script": "x", "path": "p" });
        let refused = validate_amend_workflow_source(&input).expect_err("refused");
        assert_eq!(refused.error_code, 400);
        assert_eq!(
            refused.message,
            "Provide at most one revised script: `path` for the script file you edited (the usual form), or `script` for the whole revised script inline. Passing both is ambiguous; omit both to keep the predecessor's script unchanged."
        );
        let input = serde_json::json!({ "run_id": "r", "script": "x" });
        assert!(validate_amend_workflow_source(&input).is_ok());
    }
}
