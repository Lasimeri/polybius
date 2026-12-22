//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/fill-workflow-hole-resolve.ts` (331
//! lines): FillWorkflowHole's input side. `validateInput` demands exactly one body source;
//! `resolveInput` checks the run is waiting at the hole, reads a `path` body, refuses a fill
//! file resubmitted unchanged after a rejection, stamps the trusted `hole` facts the
//! confirmation shows, and records the approval preview of the effective script.
//!
//! Differences:
//! - The rejected-fill memory and the one-slot preview are process statics behind a `Mutex`
//!   (the original's module-level `Map` and `let`).
//! - The preview splices through `fill_workflow_hole_splice.rs` (the site walk through the
//!   script walker host surface of zc-dwf); with no walker installed no preview is recorded and
//!   the approval asks without a display.
//! - A port whose `getTask` throws makes the original's `resolveInput` reject with that error
//!   (measured, lanes/t14/fill_resolve_probe.ts). `try_resolve_fill_workflow_hole_input` returns
//!   it as `Err`; the entry's resolver answers it as `ToolInputResolutionResult::Rejected`, and
//!   `execute` rejects with `Error: port down` (lanes/t7/fill_resolve_execute_probe.ts).
//! - The resolved input is the parsed object without `hole`, then the body fields and the
//!   trusted `hole`, in the original's spread order.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde_json::{Map, Value};
use zc_contracts::interfaces::dynamic_workflow_run_hole_port::{
    DynamicWorkflowRunHole, DynamicWorkflowRunHoleState,
};
use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunLifecycleStatus, DynamicWorkflowRunPort, DynamicWorkflowRunSnapshot,
    DynamicWorkflowRunStopReason,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::tools::fill_workflow_hole::{
    FILL_WORKFLOW_HOLE_SOURCE_ERROR, FillWorkflowHoleHole, FillWorkflowHoleInput,
    fill_workflow_hole_input_schema,
};

use crate::runtime::types::RuntimeError;
use crate::tool::handlers::list_workflow_runs::wire;
use crate::tool::handlers::workflow_path_source::resolve_workflow_script_file_path;
use crate::tool::handlers::workflow_run_introspection::workflow_run_not_found_failure;
use crate::tool::handlers::workflow_script_models::ScriptModelBindings;
use crate::tool::handlers::workflow_script_path::describe_workflow_script_path;
use crate::tool::types::{
    ToolHandlerFailure, ToolInputResolutionContext, ToolInputResolutionResult,
    ToolInputValidationResult,
};

/// `FILL_WORKFLOW_HOLE_ERROR_CODE`.
pub mod fill_workflow_hole_error_code {
    pub const FILL_UNAVAILABLE: i64 = 31;
    pub const HOLE_NOT_WAITING: i64 = 32;
    pub const FILL_UNCHANGED: i64 = 33;
    pub const FILL_FILE: i64 = 34;
    pub const IDS_UNSTABLE: i64 = 35;
    pub const BODY_UNAVAILABLE: i64 = 36;
}

use fill_workflow_hole_error_code as code;

const FILL_WORKFLOW_HOLE_INPUT_FAILURE_CODE: i64 = 400;

fn parse_input(input: &Value) -> Option<(Map<String, Value>, FillWorkflowHoleInput)> {
    let parsed = zc_schema::zod3::parse(&fill_workflow_hole_input_schema(), input).ok()?;
    let model = serde_json::from_value(parsed.clone()).ok()?;
    match parsed {
        Value::Object(map) => Some((map, model)),
        _ => None,
    }
}

/// `validateFillWorkflowHoleSource(input)`.
pub fn validate_fill_workflow_hole_source(input: &Value) -> ToolInputValidationResult {
    let Some((_, parsed)) = parse_input(input) else {
        return ToolInputValidationResult::Valid;
    };
    if parsed.script.is_some() != parsed.path.is_some() {
        return ToolInputValidationResult::Valid;
    }
    ToolInputValidationResult::Invalid(ToolHandlerFailure {
        result: false,
        error_code: FILL_WORKFLOW_HOLE_INPUT_FAILURE_CODE,
        message: FILL_WORKFLOW_HOLE_SOURCE_ERROR.to_string(),
    })
}

fn rejected_fills() -> &'static Mutex<HashMap<String, String>> {
    static REJECTED: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    REJECTED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `rejectionKey(sessionId, runId, holeId)`.
fn rejection_key(session_id: Option<&str>, run_id: &str, hole_id: &str) -> String {
    format!("{}\u{0}{run_id}\u{0}{hole_id}", session_id.unwrap_or(""))
}

/// `rememberRejectedFill(sessionId, runId, holeId, body)`.
pub fn remember_rejected_fill(session_id: Option<&str>, run_id: &str, hole_id: &str, body: &str) {
    rejected_fills()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(rejection_key(session_id, run_id, hole_id), body.to_string());
}

/// `resetFillWorkflowHoleRejectionsForTests()`.
pub fn reset_fill_workflow_hole_rejections_for_tests() {
    rejected_fills()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    *preview_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
}

/// `FillPreview`.
#[derive(Debug, Clone, PartialEq)]
pub struct FillPreview {
    pub effective_script: String,
    pub model_bindings: ScriptModelBindings,
}

/// The one preview slot: `{ runId, holeId, body } & FillPreview`.
struct StoredPreview {
    run_id: String,
    hole_id: String,
    body: String,
    preview: FillPreview,
}

fn preview_slot() -> &'static Mutex<Option<StoredPreview>> {
    static PREVIEW: OnceLock<Mutex<Option<StoredPreview>>> = OnceLock::new();
    PREVIEW.get_or_init(|| Mutex::new(None))
}

/// `takeFillPreview(runId, holeId, body)`: the preview of exactly this fill, if recorded.
pub fn take_fill_preview(run_id: &str, hole_id: &str, body: &str) -> Option<FillPreview> {
    let slot = preview_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let stored = slot.as_ref()?;
    if stored.run_id != run_id || stored.hole_id != hole_id || stored.body != body {
        return None;
    }
    Some(stored.preview.clone())
}

/// `resolveFillWorkflowHoleInput(input, context)`.
///
/// The original's promise rejects when `getTask` throws: the port's error becomes
/// [`ToolInputResolutionResult::Rejected`] with the thrown value (a cancellation as the
/// runtime's cancellation, a failure as an `Error` with the port's class name and message), and
/// the call runner lets it out of `execute` as the original's executor does.
pub fn resolve_fill_workflow_hole_input(
    input: &Value,
    context: &ToolInputResolutionContext,
) -> ToolInputResolutionResult {
    match try_resolve_fill_workflow_hole_input(input, context) {
        Ok(resolution) => resolution,
        Err(error) => ToolInputResolutionResult::Rejected(match error {
            PortError::Cancelled(reason) => RuntimeError::Cancelled(reason),
            PortError::Unsupported { method } => {
                RuntimeError::new(format!("{method} is not supported"))
            }
            PortError::Failed { name, message } => RuntimeError::named(name, message),
        }),
    }
}

/// `resolveFillWorkflowHoleInput(input, context)` with its rejection: `Err` carries the error
/// a throwing `getTask` raised (the original rejects with that same error).
pub fn try_resolve_fill_workflow_hole_input(
    input: &Value,
    context: &ToolInputResolutionContext,
) -> Result<ToolInputResolutionResult, PortError> {
    let Some((mut model_map, model)) = parse_input(input) else {
        return Ok(ToolInputResolutionResult::Resolved {
            input: input.clone(),
        });
    };
    let cwd = context.working_directory.as_deref().unwrap_or(".");
    // A `hole` the model forged is dropped: only this function writes it.
    model_map.shift_remove("hole");

    let Some(port) = context.dynamic_workflow_run_port.as_deref() else {
        return Ok(match resolve_fill_body(&model, cwd) {
            Err(failure) => ToolInputResolutionResult::Failed(failure),
            Ok(body) => ToolInputResolutionResult::Resolved {
                input: Value::Object(with_body(model_map, &body, None)),
            },
        });
    };

    let Some(snapshot) = port.get_task(&model.run_id)? else {
        return Ok(ToolInputResolutionResult::Failed(run_not_found_failure(
            &model.run_id,
        )));
    };
    let waiting = match find_waiting_hole(&snapshot, &model.run_id, &model.hole_id) {
        Err(failure) => return Ok(ToolInputResolutionResult::Failed(failure)),
        Ok(waiting) => waiting,
    };

    let body = match resolve_fill_body(&model, cwd) {
        Err(failure) => return Ok(ToolInputResolutionResult::Failed(failure)),
        Ok(body) => body,
    };
    if let Some(path) = &model.path {
        let rejected = rejected_fills()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&rejection_key(
                context.session_id.as_deref(),
                &model.run_id,
                &model.hole_id,
            ))
            .cloned();
        if rejected.as_deref() == Some(body.script.as_str()) {
            return Ok(ToolInputResolutionResult::Failed(unchanged_fill_failure(
                body.described.as_deref().unwrap_or(path),
                &model.run_id,
                &model.hole_id,
            )));
        }
    }

    let hole = waiting.map(|entry| describe_hole(&snapshot, &entry, context.session_id.as_deref()));
    remember_fill_preview(port, &model.run_id, &model.hole_id, &body.script, &snapshot);
    Ok(ToolInputResolutionResult::Resolved {
        input: Value::Object(with_body(model_map, &body, hole.as_ref())),
    })
}

/// `{ ...model, ...body.fields, ...(hole ? { hole } : {}) }`.
fn with_body(
    mut map: Map<String, Value>,
    body: &FillBody,
    hole: Option<&FillWorkflowHoleHole>,
) -> Map<String, Value> {
    map.insert("script".to_string(), Value::String(body.script.clone()));
    if let Some(path) = &body.path {
        map.insert("path".to_string(), Value::String(path.clone()));
    }
    if let Some(hole) = hole
        && let Ok(hole) = serde_json::to_value(hole)
    {
        map.insert("hole".to_string(), hole);
    }
    map
}

/// `runNotFoundFailure(runId)`.
fn run_not_found_failure(run_id: &str) -> ToolHandlerFailure {
    let base = workflow_run_not_found_failure(run_id);
    ToolHandlerFailure {
        message: format!(
            "{} Nothing was filled: `run_id` pointed at a run that does not exist \u{2014} take it from the hole notification or from ListWorkflowRuns.",
            base.message
        ),
        ..base
    }
}

/// `findWaitingHole(snapshot, runId, holeId)`: `Ok(None)` when the snapshot carries no holes.
fn find_waiting_hole(
    snapshot: &DynamicWorkflowRunSnapshot,
    run_id: &str,
    hole_id: &str,
) -> Result<Option<DynamicWorkflowRunHole>, ToolHandlerFailure> {
    match snapshot.run_status {
        Some(DynamicWorkflowRunLifecycleStatus::Stopped) => {
            let reason = snapshot
                .stop_reason
                .as_ref()
                .map(wire)
                .unwrap_or_else(|| "unknown reason".to_string());
            return Err(not_waiting_failure(&format!(
                "run {run_id} is stopped ({reason}), so nothing is waiting at {hole_id}. Continue it with ResumeWorkflowRun first; the hole will ask again once the script reaches it."
            )));
        }
        Some(
            status @ (DynamicWorkflowRunLifecycleStatus::Completed
            | DynamicWorkflowRunLifecycleStatus::Errored),
        ) => {
            return Err(not_waiting_failure(&format!(
                "run {run_id} has already {}, so nothing is waiting at {hole_id}.",
                wire(&status)
            )));
        }
        _ => {}
    }
    let Some(holes) = &snapshot.holes else {
        return Ok(None);
    };
    let Some(entry) = holes.iter().find(|hole| hole.site_id == hole_id) else {
        return Err(not_waiting_failure(&format!(
            "run {run_id} is not waiting at {hole_id}: no hole with that id has been reached (unknown id, or the script has not got there yet). GetWorkflowRun lists the holes it is waiting at."
        )));
    };
    if entry.state != DynamicWorkflowRunHoleState::Waiting {
        return Err(not_waiting_failure(&format!(
            "hole {hole_id} (\"{}\") of run {run_id} is already filled; the branch has resumed with that body. To change what it does, edit the run's draft and use AmendWorkflow.",
            entry.name
        )));
    }
    Ok(Some(entry.clone()))
}

/// `notWaitingFailure(detail)`.
fn not_waiting_failure(detail: &str) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: code::HOLE_NOT_WAITING,
        message: format!("hole_not_waiting: {detail} Nothing was filled."),
    }
}

/// `unchangedFillFailure(described, runId, holeId)`.
fn unchanged_fill_failure(described: &str, run_id: &str, hole_id: &str) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: code::FILL_UNCHANGED,
        message: format!(
            "fill_unchanged: {described} is byte-for-byte the body that was just rejected for hole {hole_id} of run {run_id}, so resubmitting it would fail the same way. Edit the file first (the diagnostics name the lines), then call FillWorkflowHole again with the same `path`. Nothing was filled."
        ),
    }
}

/// `describeHole(snapshot, entry, sessionId)`.
fn describe_hole(
    snapshot: &DynamicWorkflowRunSnapshot,
    entry: &DynamicWorkflowRunHole,
    session_id: Option<&str>,
) -> FillWorkflowHoleHole {
    let owned = session_id.is_some()
        && snapshot.parent_session_id.is_some()
        && snapshot.parent_session_id.as_deref() == session_id
        && snapshot.stop_reason != Some(DynamicWorkflowRunStopReason::User);
    FillWorkflowHoleHole {
        name: entry.name.clone(),
        type_: entry.type_.clone(),
        draft_path: snapshot.script_path.clone(),
        line: entry.line,
        owned_by_this_session: owned,
    }
}

/// `FillBodyResolution` (the success side).
struct FillBody {
    script: String,
    path: Option<String>,
    described: Option<String>,
}

/// `resolveFillBody(model, cwd)`.
fn resolve_fill_body(
    model: &FillWorkflowHoleInput,
    cwd: &str,
) -> Result<FillBody, ToolHandlerFailure> {
    if let Some(path) = &model.path {
        let absolute = resolve_workflow_script_file_path(cwd, path);
        let described = describe_workflow_script_path(&absolute, Some(cwd));
        return match std::fs::read(&absolute) {
            Ok(bytes) => {
                let script = String::from_utf8_lossy(&bytes).into_owned();
                if script.is_empty() {
                    return Err(fill_file_failure(&format!("{described} is empty")));
                }
                Ok(FillBody {
                    script,
                    path: Some(absolute),
                    described: Some(described),
                })
            }
            Err(error) => Err(fill_file_failure(&format!(
                "{described} could not be read: {}",
                node_read_error_message(&error, &absolute)
            ))),
        };
    }
    if let Some(script) = &model.script {
        return Ok(FillBody {
            script: script.clone(),
            path: None,
            described: None,
        });
    }
    Err(ToolHandlerFailure {
        result: false,
        error_code: code::BODY_UNAVAILABLE,
        message: format!("workflow_fill_body_unavailable: {FILL_WORKFLOW_HOLE_SOURCE_ERROR}"),
    })
}

/// The message of the error Node's `readFile` throws (`ENOENT: no such file or directory, open
/// '<path>'`), for the kinds a fill file meets.
fn node_read_error_message(error: &std::io::Error, path: &str) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => {
            format!("ENOENT: no such file or directory, open '{path}'")
        }
        std::io::ErrorKind::PermissionDenied => {
            format!("EACCES: permission denied, open '{path}'")
        }
        std::io::ErrorKind::IsADirectory => {
            "EISDIR: illegal operation on a directory, read".to_string()
        }
        _ => error.to_string(),
    }
}

/// `fillFileFailure(detail)`.
fn fill_file_failure(detail: &str) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: code::FILL_FILE,
        message: format!(
            "workflow_fill_file_unreadable: {detail}. Pass `path` for the fill file a previous result named, or submit the body inline as `script`. Nothing was filled."
        ),
    }
}

/// `rememberFillPreview(port, runId, holeId, body, snapshot)`: clears the slot, then records
/// the effective script of this fill when the stored script is known and the splice succeeds.
fn remember_fill_preview(
    port: &dyn DynamicWorkflowRunPort,
    run_id: &str,
    hole_id: &str,
    body: &str,
    snapshot: &DynamicWorkflowRunSnapshot,
) {
    *preview_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    {
        use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunOptionalMethod;
        if !port.implements(DynamicWorkflowRunOptionalMethod::GetScript) {
            return;
        }
        let Ok(Some(stored)) = port.get_script(run_id) else {
            return;
        };
        if stored.is_empty() {
            return;
        }
        let Some(effective_script) =
            crate::tool::handlers::fill_workflow_hole_splice::splice_hole_body_preview(
                &stored, hole_id, body,
            )
        else {
            return;
        };
        *preview_slot()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(StoredPreview {
            run_id: run_id.to_string(),
            hole_id: hole_id.to_string(),
            body: body.to_string(),
            preview: FillPreview {
                effective_script,
                model_bindings: snapshot
                    .model_bindings
                    .iter()
                    .flat_map(|bindings| bindings.iter())
                    .map(|(name, canonical)| (name.clone(), canonical.clone()))
                    .collect(),
            },
        });
    }
}
