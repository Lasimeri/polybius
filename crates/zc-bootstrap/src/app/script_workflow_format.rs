//! Port of `apps/zcode-cli/packages/bootstrap/src/app/script-workflow-format.ts` (127 lines): the
//! counters of a script workflow run and the texts that answer the user about a script and its runs.
//!
//! Differences from the TypeScript:
//! - The failure of a run is a JSON value here. The original also takes a live `Error` object (it
//!   writes its message) and a value that JSON cannot write (it writes `String(value)`): neither
//!   can be in a record of the port, so WHOEVER MAKES THE RECORD TURNS AN ERROR INTO ITS TEXT.
//! - The input objects of the original are parameters.
//! - The sums of [`merge_script_workflow_stats`] stop at the ends of an `i64`, where the floats of
//!   the original go on.
//!
//! The texts carry the name, the script path and the failure of a run, because they are the answer
//! to the user; they belong in no log line.
//!
//! Both callers are still skeletons: `script_workflow_runtime` and `script_workflow_prepare`.

use serde_json::Value;
use zc_contracts::workflow::script::{
    ScriptWorkflowActivityRecord, ScriptWorkflowActivityType, ScriptWorkflowRunRecord,
    ScriptWorkflowRunStats, ScriptWorkflowRunStatsTokens, WorkflowScriptMeta,
};
use zc_json::{Maybe, stringify, utf16};

/// The middle dot U+00B7 between the parts of a line (original lines 69, 92, 103, 104 and 116).
const SEPARATOR: &str = " \u{b7} ";

/// The counters of a run that has done nothing yet.
pub fn empty_script_workflow_stats() -> ScriptWorkflowRunStats {
    ScriptWorkflowRunStats {
        agent_calls: 0,
        cached_agent_calls: 0,
        failed_agent_calls: 0,
        tool_calls: 0,
        tokens: ScriptWorkflowRunStatsTokens {
            cache_read: 0,
            cache_write: 0,
            input: 0,
            output: 0,
            reasoning: 0,
            total: 0,
        },
    }
}

/// The sum of two sets of counters, member by member.
pub fn merge_script_workflow_stats(
    left: &ScriptWorkflowRunStats,
    right: &ScriptWorkflowRunStats,
) -> ScriptWorkflowRunStats {
    let (old, new) = (&left.tokens, &right.tokens);
    ScriptWorkflowRunStats {
        agent_calls: left.agent_calls.saturating_add(right.agent_calls),
        cached_agent_calls: left
            .cached_agent_calls
            .saturating_add(right.cached_agent_calls),
        failed_agent_calls: left
            .failed_agent_calls
            .saturating_add(right.failed_agent_calls),
        tool_calls: left.tool_calls.saturating_add(right.tool_calls),
        tokens: ScriptWorkflowRunStatsTokens {
            cache_read: old.cache_read.saturating_add(new.cache_read),
            cache_write: old.cache_write.saturating_add(new.cache_write),
            input: old.input.saturating_add(new.input),
            output: old.output.saturating_add(new.output),
            reasoning: old.reasoning.saturating_add(new.reasoning),
            total: old.total.saturating_add(new.total),
        },
    }
}

/// The answer to `validateWorkflowScript` for a valid script.
pub fn format_script_workflow_validation(
    meta: &WorkflowScriptMeta,
    script_hash: &str,
    script_path: &str,
) -> String {
    let titles: Vec<&str> = meta
        .phases
        .iter()
        .map(|phase| phase.title.as_str())
        .collect();
    let phases = if titles.is_empty() {
        "none".to_string()
    } else {
        titles.join(", ")
    };
    [
        format!("Workflow script is valid: {}", meta.name),
        format!("Description: {}", meta.description),
        format!("Script: {script_path}"),
        format!("Hash: {}", utf16::slice(script_hash, 0, 12)),
        format!("Phases: {phases}"),
    ]
    .join("\n")
}

/// One run with its counters, its activities and its failure.
pub fn format_script_workflow_run(
    run: &ScriptWorkflowRunRecord,
    activities: &[ScriptWorkflowActivityRecord],
) -> String {
    let empty = empty_script_workflow_stats();
    let script = run.script_path.as_deref().unwrap_or("(inline)");
    let mut lines = vec![
        format!("workflow {}{SEPARATOR}{}", run.status.as_str(), run.name),
        format!("runId: {}", run.id),
        format!("script: {script}"),
        format_stats(run.stats.as_ref().unwrap_or(&empty)),
    ];
    if !activities.is_empty() {
        lines.push(String::new());
        lines.push(format_activities(activities));
    }
    if let Maybe::Value(failure) = &run.failure
        && is_truthy(failure)
    {
        lines.push(String::new());
        lines.push(format!("failure: {}", format_unknown(failure)));
    }
    lines.join("\n")
}

/// The runs, a line for each.
pub fn format_script_workflow_list(runs: &[ScriptWorkflowRunRecord]) -> String {
    if runs.is_empty() {
        return "No workflow runs found.".to_string();
    }
    let empty = empty_script_workflow_stats();
    let mut lines = vec!["Workflow runs:".to_string()];
    lines.extend(runs.iter().map(|run| {
        let stats = run.stats.as_ref().unwrap_or(&empty);
        [
            format!("- {}", run.id),
            run.status.as_str().to_string(),
            run.name.clone(),
            format!("{} agents", stats.agent_calls),
            format!("{} tools", stats.tool_calls),
        ]
        .join(SEPARATOR)
    }));
    lines.join("\n")
}

/// The activities of a run, a line for each. The label goes before the phase and the phase before
/// the type, an empty one too; an empty child session is none.
fn format_activities(activities: &[ScriptWorkflowActivityRecord]) -> String {
    let mut lines = vec!["Activities:".to_string()];
    lines.extend(activities.iter().map(|activity| {
        let label = activity
            .label
            .as_deref()
            .or(activity.phase.as_deref())
            .unwrap_or_else(|| activity_type(activity.type_));
        let status = activity.status.as_str();
        match activity.child_session_id.as_deref() {
            None | Some("") => format!("- {status}{SEPARATOR}{label}"),
            Some(session) => format!("- {status}{SEPARATOR}{label}{SEPARATOR}{session}"),
        }
    }));
    lines.join("\n")
}

/// The wire string of an activity's type.
fn activity_type(type_: ScriptWorkflowActivityType) -> &'static str {
    match type_ {
        ScriptWorkflowActivityType::Agent => "agent",
        ScriptWorkflowActivityType::Workflow => "workflow",
        ScriptWorkflowActivityType::Log => "log",
        ScriptWorkflowActivityType::Phase => "phase",
    }
}

fn format_stats(stats: &ScriptWorkflowRunStats) -> String {
    [
        format!("agents: {}", stats.agent_calls),
        format!("cached: {}", stats.cached_agent_calls),
        format!("failed: {}", stats.failed_agent_calls),
        format!("tools: {}", stats.tool_calls),
        format!("tokens: {}", stats.tokens.total),
    ]
    .join(SEPARATOR)
}

/// A text as it is, every other value as its JSON.
fn format_unknown(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => stringify::to_string(other),
    }
}

/// What JavaScript takes for true: a failure that is not is not shown.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    /// A member of a row as the type the port holds it in.
    fn member<T: DeserializeOwned>(row: &Value, name: &str) -> T {
        serde_json::from_value(row[name].clone())
            .unwrap_or_else(|error| panic!("{} of {}: {error}", name, row["case"]))
    }

    /// Plays the `count` rows of one kind in the record of the original (lanes/t23,
    /// script_workflow_format_probe.ts) and names how many differ, with the first five.
    fn play(kind: &str, count: usize, answer: impl Fn(&Value) -> Value) {
        let rows: Vec<Value> =
            include_str!("../../../../lanes/t23/script_workflow_format_probe.out")
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
                .filter(|row| row["kind"] == kind)
                .collect();
        assert_eq!(rows.len(), count, "rows of the kind {kind}");
        let failures: Vec<String> = rows
            .iter()
            .filter(|row| row["answer"] != answer(row))
            .map(|row| format!("{}: {} is {}", row["case"], row["answer"], answer(row)))
            .collect();
        let first: Vec<&String> = failures.iter().take(5).collect();
        assert!(
            failures.is_empty(),
            "{} of {count} differ: {first:#?}",
            failures.len()
        );
    }

    #[test]
    fn empty_counters_are_those_of_the_original() {
        play("empty", 1, |_| json!(empty_script_workflow_stats()));
    }

    #[test]
    fn counters_add_up_as_the_original() {
        play("merge", 2, |row| {
            json!(merge_script_workflow_stats(
                &member(row, "left"),
                &member(row, "right")
            ))
        });
    }

    #[test]
    fn a_valid_script_is_described_as_the_original() {
        play("validation", 3, |row| {
            json!(format_script_workflow_validation(
                &member(row, "meta"),
                &member::<String>(row, "scriptHash"),
                &member::<String>(row, "scriptPath"),
            ))
        });
    }

    /// NOT PLAYED: a failure that is a live `Error` object (header, first difference).
    #[test]
    fn a_run_is_described_as_the_original() {
        play("run", 38, |row| {
            let activities: Vec<ScriptWorkflowActivityRecord> = member(row, "activities");
            json!(format_script_workflow_run(&member(row, "run"), &activities))
        });
    }

    #[test]
    fn the_runs_are_listed_as_the_original() {
        play("list", 3, |row| {
            let runs: Vec<ScriptWorkflowRunRecord> = member(row, "runs");
            json!(format_script_workflow_list(&runs))
        });
    }
}
