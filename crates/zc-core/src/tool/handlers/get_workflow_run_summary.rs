//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/get-workflow-run-summary.ts`
//! (187 lines): the one-paragraph `summary` of GetWorkflowRun, built from the output's facts.
//! Two required sentences (status and steps), then optional ones dropped from the end until the
//! paragraph fits `GET_WORKFLOW_RUN_SUMMARY_MAX_CHARS`; a still-too-long paragraph is cut with
//! an ellipsis.
//!
//! Differences: `WorkflowRunSummaryFacts` (`Omit<GetWorkflowRunOutput, "summary">`) is the
//! output struct itself, whose `summary` is not read. Lengths and the cut are UTF-16 units
//! (`zc_json::utf16`).

use zc_contracts::tools::get_workflow_run::{
    GET_WORKFLOW_RUN_SUMMARY_MAX_CHARS, GetWorkflowRunOutput,
};
use zc_contracts::tools::list_workflow_runs::{WorkflowRunLifecycleStatus, WorkflowRunStopReason};

use crate::tool::handlers::list_workflow_runs::wire;
use crate::tool::handlers::workflow_run_introspection::{
    format_relative_age, format_workflow_run_count, format_workflow_run_duration,
};

/// `WorkflowRunSummaryFacts`.
pub type WorkflowRunSummaryFacts = GetWorkflowRunOutput;

const SUMMARY_ELLIPSIS: &str = "\u{2026}";

fn is_terminal(status: WorkflowRunLifecycleStatus) -> bool {
    matches!(
        status,
        WorkflowRunLifecycleStatus::Completed
            | WorkflowRunLifecycleStatus::Errored
            | WorkflowRunLifecycleStatus::Stopped
    )
}

fn plural(count: f64) -> &'static str {
    if count == 1.0 { "" } else { "s" }
}

fn number(value: f64) -> String {
    zc_json::number::to_js_string(value)
}

/// `buildWorkflowRunSummary(run)`.
pub fn build_workflow_run_summary(run: &WorkflowRunSummaryFacts) -> String {
    let now = run.generated_at;
    let terminal = is_terminal(run.status);

    let required = [
        format!(
            "{}{}.",
            status_clause(run, now, terminal),
            phase_clause(run)
        ),
        format!("{}.", steps_clause(run, terminal)),
    ];
    let optional: Vec<String> = [
        failure_clause(run),
        questions_clause(run),
        holes_clause(run),
        progress_clause(run, now, terminal),
        deliverable_clause(run),
        ownership_clause(run),
    ]
    .into_iter()
    .flatten()
    .collect();

    let mut sentences: Vec<String> = required.iter().cloned().chain(optional).collect();
    while sentences.len() > required.len()
        && zc_json::utf16::len(&sentences.join(" ")) > GET_WORKFLOW_RUN_SUMMARY_MAX_CHARS
    {
        sentences.pop();
    }
    let text = sentences.join(" ");
    if zc_json::utf16::len(&text) <= GET_WORKFLOW_RUN_SUMMARY_MAX_CHARS {
        return text;
    }
    let keep = GET_WORKFLOW_RUN_SUMMARY_MAX_CHARS - zc_json::utf16::len(SUMMARY_ELLIPSIS);
    format!(
        "{}{SUMMARY_ELLIPSIS}",
        zc_json::utf16::slice(&text, 0, keep as i64)
    )
}

/// `statusClause(run, now, terminal)`.
fn status_clause(run: &WorkflowRunSummaryFacts, now: f64, terminal: bool) -> String {
    let elapsed = format_workflow_run_duration(run.updated_at - run.created_at);
    if !terminal {
        return if run.status == WorkflowRunLifecycleStatus::Pending {
            "Pending, not dispatched yet".to_string()
        } else {
            format!(
                "Running for {}",
                format_workflow_run_duration(now - run.created_at)
            )
        };
    }
    if run.status == WorkflowRunLifecycleStatus::Completed {
        return format!("Completed in {elapsed}");
    }
    if run.status == WorkflowRunLifecycleStatus::Errored {
        return format!("Errored after {elapsed}");
    }
    let reason = match &run.stop_reason {
        None => "stopped".to_string(),
        Some(reason) => wire(reason),
    };
    let ended = match format_relative_age(now, Some(run.updated_at)) {
        None => String::new(),
        Some(age) => format!(" {age}"),
    };
    format!("Stopped ({reason}){ended} after {elapsed}")
}

/// `phaseClause(run)`.
fn phase_clause(run: &WorkflowRunSummaryFacts) -> String {
    let Some(phases) = run.phases.as_ref().filter(|phases| !phases.is_empty()) else {
        return String::new();
    };
    let index = phases.iter().position(|phase| {
        let state = phase.state.as_str();
        state == "current" || state == "unfinished"
    });
    match index {
        None => format!(
            ", across {} phase{}",
            phases.len(),
            plural(phases.len() as f64)
        ),
        Some(index) => format!(
            ", in phase {} of {} ({})",
            index + 1,
            phases.len(),
            phases[index].name
        ),
    }
}

/// `stepsClause(run, terminal)`.
fn steps_clause(run: &WorkflowRunSummaryFacts, terminal: bool) -> String {
    let usage = &run.usage;
    let settled = usage.nodes_completed + usage.nodes_failed;
    let leftover = run.health.leftover_running;
    if terminal && let Some(leftover) = leftover.filter(|leftover| *leftover > 0) {
        return format!(
            "{} of {} dispatched steps settled; {leftover} {} still running when the owning process exited and will be re-dispatched on resume",
            number(settled),
            number(usage.nodes_observed),
            if leftover == 1 { "was" } else { "were" }
        );
    }
    if terminal {
        let failed = if usage.nodes_failed > 0.0 {
            format!(", {} failed", number(usage.nodes_failed))
        } else {
            String::new()
        };
        return format!(
            "{} step{} settled{failed}, {} tokens",
            number(settled),
            plural(settled),
            format_workflow_run_count(usage.spent_tokens)
        );
    }
    let running = if usage.nodes_running > 0.0 {
        format!(
            ", {} running{}",
            number(usage.nodes_running),
            running_breakdown(run)
        )
    } else {
        String::new()
    };
    format!(
        "{} of {} dispatched steps settled{running}",
        number(settled),
        number(usage.nodes_observed)
    )
}

/// `runningBreakdown(run)`: executing, waiting, parked, in that order.
fn running_breakdown(run: &WorkflowRunSummaryFacts) -> String {
    let mut counts = [("executing", 0), ("waiting", 0), ("parked", 0)];
    for subagent in &run.subagents {
        let state = subagent.state.as_str();
        if let Some(slot) = counts.iter_mut().find(|(key, _)| *key == state) {
            slot.1 += 1;
        }
    }
    let parts: Vec<String> = counts
        .iter()
        .filter(|(_, count)| *count > 0)
        .map(|(key, count)| format!("{count} {key}"))
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(", "))
    }
}

/// `questionsClause(run)`.
fn questions_clause(run: &WorkflowRunSummaryFacts) -> Option<String> {
    if !run.health.pending_questions_known {
        return Some("Pending questions are unknown from this session.".to_string());
    }
    let count = run.pending_questions.as_ref().map_or(0, Vec::len);
    if count == 0 {
        return None;
    }
    Some(format!(
        "{count} question{} awaiting your answer.",
        plural(count as f64)
    ))
}

/// `holesClause(run)`.
fn holes_clause(run: &WorkflowRunSummaryFacts) -> Option<String> {
    let count = run
        .holes
        .iter()
        .flatten()
        .filter(|hole| wire(&hole.state) == "waiting")
        .count();
    if count == 0 {
        return None;
    }
    Some(format!(
        "{count} hole{} awaiting your code.",
        plural(count as f64)
    ))
}

/// `progressClause(run, now, terminal)`.
fn progress_clause(run: &WorkflowRunSummaryFacts, now: f64, terminal: bool) -> Option<String> {
    if terminal {
        return None;
    }
    let age = format_relative_age(now, run.health.last_progress_at)?;
    Some(if run.health.stalled_since.is_none() {
        format!("Last progress {age}.")
    } else {
        format!("Stalled, last progress {age}.")
    })
}

/// `failureClause(run)`.
fn failure_clause(run: &WorkflowRunSummaryFacts) -> Option<String> {
    let error = run.error.as_ref()?;
    if run.status != WorkflowRunLifecycleStatus::Errored
        && run.stop_reason != Some(WorkflowRunStopReason::Provider)
    {
        return None;
    }
    Some(format!("Failure: {}.", error.code))
}

/// `deliverableClause(run)`.
fn deliverable_clause(run: &WorkflowRunSummaryFacts) -> Option<String> {
    if run.status != WorkflowRunLifecycleStatus::Completed {
        return None;
    }
    let primary = run
        .artifacts
        .iter()
        .flatten()
        .find(|artifact| artifact.primary.is_some())?;
    Some(format!(
        "Deliverable: {} ({}, primary).",
        primary.title.as_deref().unwrap_or(&primary.id),
        wire(&primary.kind)
    ))
}

/// `ownershipClause(run)`.
fn ownership_clause(run: &WorkflowRunSummaryFacts) -> Option<String> {
    if run.owned_by_this_session {
        None
    } else {
        Some("Owned by another session.".to_string())
    }
}
