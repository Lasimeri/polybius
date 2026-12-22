//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/get-workflow-run-format-roster.ts`
//! (284 lines): the situation blocks of GetWorkflowRun's model content: `<health>`,
//! `<phases>`, `<subagents>` and `<log_tail>`, as aligned columns.
//!
//! Differences: column widths are UTF-16 units (`String.length`, `zc_json::utf16::len`). The
//! `/ ago$/u` strip is a `zc_regex` pattern.

use std::collections::HashMap;
use std::sync::OnceLock;

use zc_contracts::tools::get_workflow_run::GetWorkflowRunOutput;
use zc_contracts::tools::get_workflow_run_roster::{
    GetWorkflowRunPhase, GetWorkflowRunSubagent, GetWorkflowRunSubagentAsk,
};
use zc_regex::JsRegex;

use crate::tool::handlers::workflow_run_introspection::{
    escape_workflow_run_text, format_relative_age, format_workflow_run_count,
    format_workflow_run_duration,
};

const COLUMN_GAP: &str = "  ";
const MAX_COLUMN_WIDTH: usize = 24;
const TASK_LINE_INDENT: &str = "  ";

fn plural(count: i64) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// `age.replace(/ ago$/u, "")`.
pub(crate) fn strip_ago(age: &str) -> String {
    static AGO: OnceLock<JsRegex> = OnceLock::new();
    AGO.get_or_init(|| JsRegex::new(" ago$", "u").expect("pattern"))
        .replace(age, "")
        .to_string()
}

/// `padColumn(value, width)`.
fn pad_column(value: &str, width: usize) -> String {
    let length = zc_json::utf16::len(value);
    if length >= width {
        value.to_string()
    } else {
        format!("{value}{}", " ".repeat(width - length))
    }
}

/// `columnWidth(values)`.
fn column_width<S: AsRef<str>>(values: &[S]) -> usize {
    MAX_COLUMN_WIDTH.min(
        values
            .iter()
            .map(|value| zc_json::utf16::len(value.as_ref()))
            .max()
            .unwrap_or(0),
    )
}

/// `joinCells(cells)`: empty cells dropped, joined by the gap, trailing whitespace cut.
fn join_cells(cells: &[String]) -> String {
    cells
        .iter()
        .filter(|cell| !cell.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(COLUMN_GAP)
        .trim_end_matches(zc_json::number::is_js_whitespace)
        .to_string()
}

/// `formatWorkflowRunHealthBlock(run, terminal)`.
pub fn format_workflow_run_health_block(run: &GetWorkflowRunOutput, terminal: bool) -> String {
    let now = run.generated_at;
    let health = &run.health;
    let mut cells: Vec<String> = Vec::new();

    if let Some(last_progress) = format_relative_age(now, health.last_progress_at) {
        cells.push(format!("last_progress={last_progress}"));
    }

    if let Some(concurrency) = &health.concurrency {
        let since_age = format_relative_age(now, concurrency.since);
        let why = [
            concurrency
                .reason
                .as_deref()
                .map(escape_workflow_run_text)
                .unwrap_or_default(),
            since_age
                .map(|age| format!("since {age}"))
                .unwrap_or_default(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        cells.push(format!(
            "concurrency={}/{}{}",
            concurrency.effective,
            concurrency.cap,
            if why.is_empty() {
                String::new()
            } else {
                format!(" ({why})")
            }
        ));
    }

    if !terminal {
        let stalled = match format_relative_age(now, health.stalled_since) {
            None => "no".to_string(),
            Some(age) => format!("since {age}"),
        };
        cells.push(format!("stalled={stalled}"));
    }

    cells.push(format!(
        "consecutive_failures={}",
        health.consecutive_failures
    ));
    cells.push(format!("cached_steps={}", health.cached_steps));

    let leftover = if terminal {
        health.leftover_running
    } else {
        None
    };
    let note = match leftover {
        None | Some(0) => String::new(),
        Some(leftover) => format!(
            "\nThe {leftover} \"running\" step{} below {} of the exited process, not live work.",
            plural(leftover),
            if leftover == 1 {
                "is a leftover"
            } else {
                "are leftovers"
            }
        ),
    };
    format!("<health>{}{note}</health>", join_cells(&cells))
}

/// `formatWorkflowRunPhasesBlock(run, terminal)`.
pub fn format_workflow_run_phases_block(
    run: &GetWorkflowRunOutput,
    terminal: bool,
) -> Option<String> {
    let phases = run.phases.as_ref().filter(|phases| !phases.is_empty())?;

    let names: Vec<String> = phases
        .iter()
        .map(|phase| escape_workflow_run_text(&phase.name))
        .collect();
    let name_width = column_width(&names);
    let states: Vec<&str> = phases.iter().map(|phase| phase.state.as_str()).collect();
    let state_width = column_width(&states);

    let lines: Vec<String> = phases
        .iter()
        .enumerate()
        .map(|(index, phase)| {
            join_cells(&[
                format!("{}. {}", index + 1, pad_column(&names[index], name_width)),
                pad_column(phase.state.as_str(), state_width),
                phase_rounds_cell(phase),
                phase_counts_cell(phase, terminal),
                phase_duration_cell(phase, run.generated_at, terminal),
            ])
        })
        .collect();
    Some(format!("<phases>\n{}\n</phases>", lines.join("\n")))
}

fn phase_rounds_cell(phase: &GetWorkflowRunPhase) -> String {
    if phase.rounds == 0 {
        return String::new();
    }
    format!("{} round{}", phase.rounds, plural(phase.rounds))
}

fn phase_counts_cell(phase: &GetWorkflowRunPhase, terminal: bool) -> String {
    if phase.nodes_running > 0 {
        return format!(
            "{} settled, {} {}",
            phase.nodes_settled,
            phase.nodes_running,
            if terminal { "unfinished" } else { "running" }
        );
    }
    if phase.nodes_settled == 0 {
        return String::new();
    }
    format!(
        "{} step{} settled",
        phase.nodes_settled,
        plural(phase.nodes_settled)
    )
}

fn phase_duration_cell(phase: &GetWorkflowRunPhase, now: f64, terminal: bool) -> String {
    let Some(entered_at) = phase.entered_at else {
        return String::new();
    };
    if let Some(exited_at) = phase.exited_at {
        return format_workflow_run_duration(exited_at - entered_at);
    }
    if terminal {
        String::new()
    } else {
        format!("{} so far", format_workflow_run_duration(now - entered_at))
    }
}

/// `formatWorkflowRunSubagentsBlock(run)`.
pub fn format_workflow_run_subagents_block(run: &GetWorkflowRunOutput) -> String {
    if run.subagents.is_empty() {
        return "<subagents>No subagents created yet.</subagents>".to_string();
    }

    let mut asked_at_by_qid: HashMap<&str, f64> = HashMap::new();
    for question in run.pending_questions.iter().flatten() {
        asked_at_by_qid.insert(&question.qid, question.asked_at);
    }

    let names: Vec<String> = run
        .subagents
        .iter()
        .map(|subagent| {
            subagent
                .name
                .as_deref()
                .map(escape_workflow_run_text)
                .unwrap_or_default()
        })
        .collect();
    let addresses: Vec<String> = run
        .subagents
        .iter()
        .map(|subagent| {
            format!(
                "{}@{}",
                escape_workflow_run_text(&subagent.site_id),
                subagent.ordinal
            )
        })
        .collect();
    let name_width = column_width(&names);
    let address_width = column_width(&addresses);
    let states: Vec<&str> = run
        .subagents
        .iter()
        .map(|subagent| subagent.state.as_str())
        .collect();
    let state_width = column_width(&states);

    let mut lines: Vec<String> = Vec::new();
    for (index, subagent) in run.subagents.iter().enumerate() {
        lines.push(join_cells(&[
            pad_column(&names[index], name_width),
            pad_column(&addresses[index], address_width),
            pad_column(subagent.state.as_str(), state_width),
            match &subagent.phase_name {
                None => String::new(),
                Some(phase) => format!("phase {}", escape_workflow_run_text(phase)),
            },
            subagent_activity_cell(subagent, run.generated_at, &asked_at_by_qid),
            if subagent.tokens > 0 {
                format!(
                    "{} tokens",
                    format_workflow_run_count(subagent.tokens as f64)
                )
            } else {
                String::new()
            },
        ]));
        if let Some(head) = subagent
            .current_ask
            .as_ref()
            .and_then(|ask| ask.instructions_head.as_deref())
            .filter(|head| !head.is_empty())
        {
            lines.push(format!(
                "{TASK_LINE_INDENT}task: {}",
                escape_workflow_run_text(head)
            ));
        }
    }
    let truncated = if run.subagents_truncated.is_some() {
        format!(
            "\nOnly the first {} subagents are listed; this run has more.",
            run.subagents.len()
        )
    } else {
        String::new()
    };
    format!("<subagents>\n{}{truncated}\n</subagents>", lines.join("\n"))
}

fn subagent_activity_cell(
    subagent: &GetWorkflowRunSubagent,
    now: f64,
    asked_at_by_qid: &HashMap<&str, f64>,
) -> String {
    let state = subagent.state.as_str();
    if state == "parked"
        && let Some(parked_on) = &subagent.parked_on
    {
        let waited = format_relative_age(now, asked_at_by_qid.get(parked_on.as_str()).copied());
        let for_how = match waited {
            None => String::new(),
            Some(waited) => format!(" for {}", strip_ago(&waited)),
        };
        return format!(
            "on question {}{for_how}",
            escape_workflow_run_text(parked_on)
        );
    }
    if state == "waiting" {
        return wait_cell(subagent, now);
    }
    if state == "unfinished"
        && let Some(ask) = &subagent.current_ask
    {
        return format!("{} was in flight at the stop", ask_address(ask));
    }
    if let Some(ask) = &subagent.current_ask {
        return executing_cell(ask, now);
    }
    settled_cell(subagent)
}

fn ask_address(ask: &GetWorkflowRunSubagentAsk) -> String {
    let step = match ask.actor_seq {
        None => String::new(),
        Some(seq) => format!(" (step {})", seq + 1),
    };
    format!(
        "{}@{}{step}",
        escape_workflow_run_text(&ask.site_id),
        ask.ordinal
    )
}

fn executing_cell(ask: &GetWorkflowRunSubagentAsk, now: f64) -> String {
    let mut parts = vec![ask_address(ask)];
    if let Some(on_step) = format_relative_age(now, ask.started_at) {
        parts.push(format!("{} on this step", strip_ago(&on_step)));
    }
    if let Some(turn) = ask.turn {
        parts.push(format!("turn {turn}"));
    }
    if let Some(tool_calls) = ask.tool_calls {
        parts.push(format!("{tool_calls} tool call{}", plural(tool_calls)));
    }
    if let Some(last_tool) = &ask.last_tool {
        let target = match &last_tool.target {
            None => String::new(),
            Some(target) => format!(" {}", escape_workflow_run_text(target)),
        };
        let age = match format_relative_age(now, last_tool.at) {
            None => String::new(),
            Some(age) => format!(" {age}"),
        };
        parts.push(format!(
            "last {}{target}{age}",
            escape_workflow_run_text(&last_tool.name)
        ));
    }
    parts.join(", ")
}

fn wait_cell(subagent: &GetWorkflowRunSubagent, now: f64) -> String {
    let Some(wait) = &subagent.wait else {
        return String::new();
    };
    let for_how = match format_relative_age(now, wait.since) {
        None => String::new(),
        Some(waited) => format!(" for {}", strip_ago(&waited)),
    };
    if wait.cause.as_str() == "slot" {
        return format!("waiting for a slot{for_how}");
    }
    let after = match &wait.reason {
        None => String::new(),
        Some(reason) => format!(" after {}", escape_workflow_run_text(reason)),
    };
    let retry = match wait.retry_after_ms {
        None => String::new(),
        Some(ms) => format!(", retry in {}", format_workflow_run_duration(ms)),
    };
    format!("backoff{after}{for_how}{retry}")
}

fn settled_cell(subagent: &GetWorkflowRunSubagent) -> String {
    if subagent.steps_settled == 0 && subagent.steps_failed == 0 {
        return String::new();
    }
    let failed = if subagent.steps_failed > 0 {
        format!(", {} failed", subagent.steps_failed)
    } else {
        String::new()
    };
    format!(
        "{} step{}{failed}",
        subagent.steps_settled,
        plural(subagent.steps_settled)
    )
}

/// `formatWorkflowRunLogTailBlock(run)`.
pub fn format_workflow_run_log_tail_block(run: &GetWorkflowRunOutput) -> String {
    if run.log_tail.is_empty() {
        return "<log_tail>No log() narration recorded yet.</log_tail>".to_string();
    }
    let lines: Vec<String> = run
        .log_tail
        .iter()
        .map(|entry| {
            join_cells(&[
                format!("[{}]", zc_json::number::to_js_string(entry.sequence)),
                format_relative_age(run.generated_at, entry.at).unwrap_or_default(),
                escape_workflow_run_text(&entry.message),
            ])
        })
        .collect();
    format!("<log_tail>\n{}\n</log_tail>", lines.join("\n"))
}
