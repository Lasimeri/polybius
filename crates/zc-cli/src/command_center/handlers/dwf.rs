//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/dwf.ts` (176 lines): `/dwf`,
//! the dynamic workflow runs of this session.

use zc_contracts::interfaces::dynamic_workflow_run_port::{
    DynamicWorkflowRunLifecycleStatus as RunStatus, DynamicWorkflowRunResumeErrorReason as Reason,
    DynamicWorkflowRunResumeResult, DynamicWorkflowRunSessionSummary as Run,
};
use zc_libs::tz::Tz;
use zc_tui::types::TuiSubmitPromptResult;

use crate::command_center::types::{CommandCenterApp, CommandCenterDeps};
use crate::command_center::utils::{split_args, wire_name};
use crate::workflow_mode::{WORKFLOW_DISABLED_NOTICE, is_workflow_mode_enabled};

const DWF_USAGE: &str = "Usage: /dwf [list|cancel [runId]|resume <runId>]";
/// The number of runs `/dwf list` asks for: what one screen shows. The service has a limit of its
/// own.
const DWF_LIST_LIMIT: i64 = 20;
/// The largest time a JavaScript `Date` holds.
const MAX_DATE_MS: i64 = 8_640_000_000_000_000;

/// A run that can still be stopped: created and not started, or running.
fn in_flight(run: &Run) -> bool {
    matches!(run.status, RunStatus::Pending | RunStatus::Running)
}

/// `handleDwfCommand(args, deps)`.
pub fn handle_dwf_command(
    args: &str,
    deps: &CommandCenterDeps,
) -> Result<TuiSubmitPromptResult, String> {
    let app = (deps.get_app)()?;
    let mut words = split_args(args).into_iter();
    let action = words.next().unwrap_or_else(|| "list".to_string());
    let run_id = words.next();
    let response = match action.as_str() {
        "list" => match &app.list_dynamic_workflow_runs {
            None => unavailable(),
            Some(list) => format_run_list(&list(Some(DWF_LIST_LIMIT))?),
        },
        "cancel" => cancel(run_id, &app)?,
        // To resume starts the engine, so it is refused here when workflows are disabled; the
        // list and the cancellation start nothing.
        "resume" if !is_workflow_mode_enabled(deps.workflow_mode) => {
            WORKFLOW_DISABLED_NOTICE.to_string()
        }
        "resume" => match (run_id, &app.resume_workflow_run) {
            (None, _) => DWF_USAGE.to_string(),
            (Some(_), None) => unavailable(),
            (Some(run_id), Some(resume)) => match resume(run_id.clone())? {
                DynamicWorkflowRunResumeResult::Resumed { run_id, .. } => {
                    format!("Resumed dynamic workflow run {run_id}.")
                }
                DynamicWorkflowRunResumeResult::Refused { reason, message } => format!(
                    "Cannot resume {run_id}: {} ({}){}",
                    describe_resume_rejection(reason),
                    wire_name(&reason),
                    message.map_or_else(String::new, |message| format!("\n{message}"))
                ),
            },
        },
        _ => DWF_USAGE.to_string(),
    };
    Ok(deps.respond(response))
}

/// `handleCancel(runId, app, deps)`: without a run id the choice is made for the user only when
/// exactly one run is in flight; a wrong guess would throw away paid work.
fn cancel(run_id: Option<String>, app: &CommandCenterApp) -> Result<String, String> {
    let Some(cancel_task) = &app.cancel_background_task else {
        return Ok(unavailable());
    };
    let target = match run_id {
        Some(run_id) => run_id,
        None => {
            let Some(list) = &app.list_dynamic_workflow_runs else {
                return Ok(DWF_USAGE.to_string());
            };
            let runs = list(Some(DWF_LIST_LIMIT))?;
            let candidates: Vec<&Run> = runs.iter().filter(|run| in_flight(run)).collect();
            match candidates[..] {
                [] => return Ok("No in-flight dynamic workflow runs to cancel.".to_string()),
                [only] => only.run_id.clone(),
                _ => {
                    let mut lines = vec![
                        "Multiple in-flight dynamic workflow runs; pass the run id to cancel one:"
                            .to_string(),
                    ];
                    lines.extend(
                        candidates
                            .iter()
                            .map(|run| format!("- {}", format_run_line(run))),
                    );
                    lines.push(String::new());
                    lines.push("Usage: /dwf cancel <runId>".to_string());
                    return Ok(lines.join("\n"));
                }
            }
        }
    };
    // A run is registered as a background task under its own id.
    let result = cancel_task(target.clone())?;
    if result.cancelled {
        return Ok(format!("Cancelled dynamic workflow run {target}."));
    }
    let reason = match result.reason.as_deref() {
        Some(reason) if !reason.is_empty() => format!(": {reason}"),
        _ => ".".to_string(),
    };
    Ok(format!(
        "Could not cancel {target} ({}){reason}",
        wire_name(&result.status)
    ))
}

fn format_run_list(runs: &[Run]) -> String {
    if runs.is_empty() {
        return "No dynamic workflow runs in this session.".to_string();
    }
    let mut lines = vec![format!("Dynamic workflow runs ({}):", runs.len())];
    lines.extend(runs.iter().map(|run| format!("- {}", format_run_line(run))));
    lines.push(String::new());
    lines.push("Use /dwf cancel <runId> or /dwf resume <runId>.".to_string());
    lines.join("\n")
}

/// `formatRunLine(run)`: the id, the label, the state, whether it can be resumed, the time and
/// the failure. An older service sends no label and no time: the line loses the column. Whether a
/// run is resumable is the service's word, not worked out here.
fn format_run_line(run: &Run) -> String {
    let mut columns = vec![run.run_id.clone()];
    if let Some(label) = run.label.as_ref().filter(|label| **label != run.run_id) {
        columns.push(label.clone());
    }
    let status = wire_name(&run.status);
    columns.push(match &run.stop_reason {
        None => status.clone(),
        Some(reason) => format!("{status}/{}", wire_name(reason)),
    });
    if run.resumable {
        columns.push("resumable".to_string());
    }
    if let Some(updated_at) = run.updated_at {
        columns.push(format!(
            "updated {}",
            format_updated_at(updated_at, &Tz::local())
        ));
    }
    format!("{}{}", columns.join(" · "), format_failure(run, &status))
}

/// `formatUpdatedAt(updatedAt)`: the time in `zone`, for the command the zone of this machine.
pub(crate) fn format_updated_at(updated_at: i64, zone: &Tz) -> String {
    if updated_at.abs() > MAX_DATE_MS {
        return updated_at.to_string();
    }
    let local = zone.civil_at(updated_at);
    format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        local.year, local.month, local.day, local.hour, local.minute
    )
}

fn format_failure(run: &Run, status: &str) -> String {
    let present = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let message = present(&run.failure_message);
    if present(&run.failure_code).is_none() && message.is_none() {
        return String::new();
    }
    let code = run.failure_code.as_deref().unwrap_or(status);
    match message {
        Some(message) => format!(" ({code}: {message})"),
        None => format!(" ({code})"),
    }
}

fn describe_resume_rejection(reason: Reason) -> &'static str {
    match reason {
        Reason::NotFound => "no such run in this session's journal",
        Reason::NotResumable => {
            "only a stopped run can be resumed (an errored run needs a corrected script via AmendWorkflow)"
        }
        Reason::Superseded => {
            "the run was stopped and superseded by an amended run; that successor is the live one"
        }
        Reason::AlreadyRunning => "the run is already in flight",
        Reason::ScriptMissing => "the recorded run has no script to re-run",
        Reason::ScriptMismatch => "the recorded script no longer matches its hash",
        Reason::CompileFailed => {
            "the recorded script no longer compiles against the current workflow facade; rewrite it and use AmendWorkflow"
        }
    }
}

fn unavailable() -> String {
    "Dynamic workflow runs are not available in this client.".to_string()
}
