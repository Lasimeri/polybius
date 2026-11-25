//! Port of `packages/shared/src/background-task-controls.ts`: normalising background task
//! records (agent and Bash tasks) into control items.
//!
//! Differences from the TypeScript:
//! - `unknown` inputs are JSON values. Numbers read from records are `f64` (`Number(s)` of a
//!   string field is `zc_json::number::parse_js_number`).
//! - `Date.parse` is `zc_json::date::parse_date`, which reads a date-time without an offset as
//!   UTC (JavaScript reads it as local time).
//! - The `now` defaults (`Date.now()`) are explicit parameters.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::number::{is_js_whitespace, to_js_string};

/// The status of a background task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeBackgroundTaskControlStatus {
    /// `"pending"`
    Pending,
    /// `"running"`
    Running,
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"killed"`
    Killed,
    /// `"lost"`
    Lost,
}

/// The kind of a background task (`ZCodeBackgroundTaskControlItem["taskKind"]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundTaskControlKind {
    /// `"agent"`
    Agent,
    /// `"bash"`
    Bash,
}

/// One background task on the control surface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeBackgroundTaskControlItem {
    /// The id the cancel entry looks the task up by.
    pub job_id: String,
    /// The tool call that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The command (Bash) or description (agent) shown.
    pub command: String,
    /// Agent or Bash.
    pub task_kind: BackgroundTaskControlKind,
    /// Whether the task can be cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancellable: Option<bool>,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The status.
    pub status: ZCodeBackgroundTaskControlStatus,
    /// When it started (ms since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<f64>,
    /// How long it has run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<f64>,
    /// The process id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<f64>,
    /// The tail of standard output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_tail: Option<String>,
    /// The tail of standard error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
    /// The tail of the combined output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tail: Option<String>,
    /// The raw record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<Value>,
}

const ACTIVE_BACKGROUND_TASK_CONTROL_STATUSES: [ZCodeBackgroundTaskControlStatus; 1] =
    [ZCodeBackgroundTaskControlStatus::Running];

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

fn read_string_field(record: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        let trimmed = js_trim(record.get(*key)?.as_str()?);
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

fn read_number_field(record: &Map<String, Value>, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| match record.get(*key)? {
        Value::Number(number) => number.as_f64().filter(|value| value.is_finite()),
        Value::String(text) if !js_trim(text).is_empty() => {
            Some(zc_json::number::parse_js_number(text)).filter(|value| value.is_finite())
        }
        _ => None,
    })
}

fn read_boolean_field(record: &Map<String, Value>, keys: &[&str]) -> Option<bool> {
    keys.iter().find_map(|key| match record.get(*key)? {
        Value::Bool(flag) => Some(*flag),
        Value::String(text) => match js_trim(text).to_lowercase().as_str() {
            "true" | "yes" | "1" => Some(true),
            "false" | "no" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    })
}

fn read_instant_ms(record: &Map<String, Value>, keys: &[&str]) -> Option<f64> {
    if let Some(number) = read_number_field(record, keys) {
        return Some(number);
    }
    keys.iter().find_map(|key| {
        let candidate = record.get(*key)?.as_str()?;
        if js_trim(candidate).is_empty() {
            return None;
        }
        zc_json::date::parse_date(candidate).map(|ms| ms as f64)
    })
}

fn command_from_value(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) if !js_trim(text).is_empty() => Some(js_trim(text).to_owned()),
        Value::Array(items) => {
            let parts: Vec<&str> = items
                .iter()
                .map(|item| item.as_str().map(js_trim).unwrap_or_default())
                .filter(|item| !item.is_empty())
                .collect();
            (!parts.is_empty()).then(|| parts.join(" "))
        }
        _ => None,
    }
}

fn read_command(record: &Map<String, Value>) -> Option<String> {
    let from = |source: &Map<String, Value>| {
        command_from_value(source.get("command"))
            .or_else(|| command_from_value(source.get("cmd")))
            .or_else(|| command_from_value(source.get("script")))
    };
    from(record).or_else(|| record.get("input")?.as_object().and_then(from))
}

/// Trimmed, lower-cased, every run of characters outside `a-z0-9` replaced by `_`.
fn normalize_token(value: Option<&str>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    let lowered = js_trim(value).to_lowercase();
    let mut out = String::with_capacity(lowered.len());
    let mut in_run = false;
    for char in lowered.chars() {
        if char.is_ascii_lowercase() || char.is_ascii_digit() {
            out.push(char);
            in_run = false;
        } else if !in_run {
            out.push('_');
            in_run = true;
        }
    }
    out
}

fn task_kind_from_token(token: &str) -> Option<BackgroundTaskControlKind> {
    match token {
        "agent" | "local_agent" | "subagent" | "background_agent" => {
            Some(BackgroundTaskControlKind::Agent)
        }
        "bash" | "local_bash" | "shell" | "terminal" | "background_bash" | "background_shell" => {
            Some(BackgroundTaskControlKind::Bash)
        }
        _ => None,
    }
}

fn read_explicit_task_kind(record: &Map<String, Value>) -> Option<BackgroundTaskControlKind> {
    let token = normalize_token(
        read_string_field(record, &["taskKind", "task_kind", "taskType", "task_type"]).as_deref(),
    );
    task_kind_from_token(&token)
}

fn read_tool_task_kind(record: &Map<String, Value>) -> Option<BackgroundTaskControlKind> {
    let token = normalize_token(read_string_field(record, &["toolName", "tool_name"]).as_deref());
    if token == "task" {
        return Some(BackgroundTaskControlKind::Agent);
    }
    task_kind_from_token(&token)
}

fn read_background_type_task_kind(
    record: &Map<String, Value>,
) -> Option<BackgroundTaskControlKind> {
    let token =
        normalize_token(read_string_field(record, &["type", "kind", "category"]).as_deref());
    match token.as_str() {
        "local_agent" | "subagent" | "background_agent" | "agent_background" => {
            Some(BackgroundTaskControlKind::Agent)
        }
        "local_bash" | "background_bash" | "background_shell" | "bash_background"
        | "shell_background" => Some(BackgroundTaskControlKind::Bash),
        _ => None,
    }
}

fn resolve_task_kind(record: &Map<String, Value>) -> Option<BackgroundTaskControlKind> {
    read_explicit_task_kind(record)
        .or_else(|| read_tool_task_kind(record))
        .or_else(|| read_background_type_task_kind(record))
}

/// The only compatibility entry for the kind of old background task events. New protocols carry
/// `taskKind` directly; only historical records without the field are recovered from tool name
/// or type aliases.
pub fn resolve_zcode_background_task_control_kind(
    value: &Value,
) -> Option<BackgroundTaskControlKind> {
    value.as_object().and_then(resolve_task_kind)
}

fn read_display_command(
    record: &Map<String, Value>,
    task_kind: BackgroundTaskControlKind,
) -> Option<String> {
    let label = || read_string_field(record, &["description", "summary", "title", "label"]);
    match task_kind {
        BackgroundTaskControlKind::Agent => label().or_else(|| read_command(record)),
        BackgroundTaskControlKind::Bash => read_command(record).or_else(label),
    }
}

fn normalize_status(value: Option<&str>) -> ZCodeBackgroundTaskControlStatus {
    match normalize_token(value).as_str() {
        "queued" | "scheduled" | "starting" | "pending" => {
            ZCodeBackgroundTaskControlStatus::Pending
        }
        "running" | "in_progress" | "started" | "active" => {
            ZCodeBackgroundTaskControlStatus::Running
        }
        "completed" | "complete" | "success" | "succeeded" | "done" => {
            ZCodeBackgroundTaskControlStatus::Completed
        }
        "failed" | "failure" | "error" | "spawn_error" => ZCodeBackgroundTaskControlStatus::Failed,
        "killed" | "cancelled" | "canceled" | "stopped" | "terminated" | "timed_out"
        | "timeout" => ZCodeBackgroundTaskControlStatus::Killed,
        "lost" | "unknown" => ZCodeBackgroundTaskControlStatus::Lost,
        _ => ZCodeBackgroundTaskControlStatus::Running,
    }
}

fn read_job_id(record: &Map<String, Value>, command: &str) -> String {
    let explicit_id = read_string_field(
        record,
        &[
            // The cancel entry of ZCode Protocol background tasks looks the runtime task record
            // up by taskId; falling back to toolCallId here would make the UI send call_*, and
            // the backend could only answer background_task_not_found.
            "taskId",
            "task_id",
            "backgroundTaskId",
            "background_task_id",
            "jobId",
            "job_id",
            "backgroundJobId",
            "background_job_id",
            "id",
        ],
    );
    if let Some(explicit_id) = explicit_id {
        return explicit_id;
    }
    let started_at = read_instant_ms(
        record,
        &["startedAt", "started_at", "startTime", "start_time"],
    );
    let pid = read_number_field(record, &["pid", "processId", "process_id"]);
    format!(
        "background-task:{}:{}:{command}",
        pid.map(to_js_string).unwrap_or_else(|| "no-pid".to_owned()),
        started_at
            .map(to_js_string)
            .unwrap_or_else(|| "no-start".to_owned())
    )
}

/// The control items of a list of background task records; records without a known kind or a
/// command are skipped, a later record with the same job id replaces the earlier one in place.
pub fn parse_zcode_background_task_control_items(
    value: &Value,
) -> Vec<ZCodeBackgroundTaskControlItem> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let mut jobs: Vec<ZCodeBackgroundTaskControlItem> = Vec::new();
    let mut index_by_id: HashMap<String, usize> = HashMap::new();
    for item in items {
        let Some(record) = item.as_object() else {
            continue;
        };
        let Some(task_kind) = resolve_task_kind(record) else {
            continue;
        };
        let Some(command) = read_display_command(record, task_kind) else {
            continue;
        };
        let job = ZCodeBackgroundTaskControlItem {
            job_id: read_job_id(record, &command),
            tool_call_id: read_string_field(record, &["toolCallId", "tool_call_id"]),
            command,
            task_kind,
            cancellable: read_boolean_field(record, &["cancellable"]),
            title: read_string_field(record, &["title", "name", "label", "description"]),
            status: normalize_status(
                read_string_field(record, &["status", "state", "phase"]).as_deref(),
            ),
            started_at: read_instant_ms(
                record,
                &["startedAt", "started_at", "startTime", "start_time"],
            ),
            elapsed_ms: read_number_field(
                record,
                &["elapsedMs", "elapsed_ms", "durationMs", "duration_ms"],
            ),
            pid: read_number_field(record, &["pid", "processId", "process_id"]),
            stdout_tail: read_string_field(record, &["stdoutTail", "stdout_tail"]),
            stderr_tail: read_string_field(record, &["stderrTail", "stderr_tail"]),
            output_tail: read_string_field(record, &["outputTail", "output_tail"]),
            raw: Some(item.clone()),
        };
        match index_by_id.get(&job.job_id) {
            Some(&index) => jobs[index] = job,
            None => {
                index_by_id.insert(job.job_id.clone(), jobs.len());
                jobs.push(job);
            }
        }
    }
    jobs
}

/// Whether the task is still running.
pub fn is_active_zcode_background_task_control_item(job: &ZCodeBackgroundTaskControlItem) -> bool {
    ACTIVE_BACKGROUND_TASK_CONTROL_STATUSES.contains(&job.status)
}

/// How long the task has run: the larger of the time since its start and its reported elapsed
/// time.
pub fn get_zcode_background_task_control_item_elapsed_ms(
    job: &ZCodeBackgroundTaskControlItem,
    now: f64,
) -> f64 {
    let elapsed_from_start = job
        .started_at
        .map(|started_at| (now - started_at).max(0.0))
        .unwrap_or(0.0);
    elapsed_from_start.max(job.elapsed_ms.unwrap_or(0.0))
}

/// The running tasks that have run at least `threshold_ms` (default 30 s), with `elapsed_ms`
/// filled in, longest first.
pub fn collect_visible_zcode_background_task_control_items(
    jobs: &[ZCodeBackgroundTaskControlItem],
    now: f64,
    threshold_ms: Option<f64>,
) -> Vec<ZCodeBackgroundTaskControlItem> {
    let threshold_ms = threshold_ms.unwrap_or(30_000.0);
    let mut visible: Vec<ZCodeBackgroundTaskControlItem> = jobs
        .iter()
        .filter(|job| is_active_zcode_background_task_control_item(job))
        .map(|job| ZCodeBackgroundTaskControlItem {
            elapsed_ms: Some(get_zcode_background_task_control_item_elapsed_ms(job, now)),
            ..job.clone()
        })
        .filter(|job| job.elapsed_ms.unwrap_or(0.0) >= threshold_ms)
        .collect();
    visible.sort_by(|left, right| {
        right
            .elapsed_ms
            .unwrap_or(0.0)
            .total_cmp(&left.elapsed_ms.unwrap_or(0.0))
    });
    visible
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // From test/backgroundBashJobs.test.ts.
    #[test]
    fn parses_running_background_agent_tasks() {
        let jobs = parse_zcode_background_task_control_items(&json!([{
            "taskId": "agent_background_123",
            "toolCallId": "call_agent_00",
            "toolName": "Agent",
            "description": "Review the branch",
            "status": "running",
            "outputPath": "/tmp/agent/output.txt"
        }]));
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].job_id, "agent_background_123");
        assert_eq!(jobs[0].tool_call_id.as_deref(), Some("call_agent_00"));
        assert_eq!(jobs[0].command, "Review the branch");
        assert_eq!(jobs[0].title.as_deref(), Some("Review the branch"));
        assert_eq!(jobs[0].status, ZCodeBackgroundTaskControlStatus::Running);
        assert_eq!(jobs[0].task_kind, BackgroundTaskControlKind::Agent);
    }

    #[test]
    fn accepts_normalized_items_and_rejects_generic_tasks() {
        let jobs = parse_zcode_background_task_control_items(&json!([{
            "jobId": "agent_normalized_123",
            "taskKind": "agent",
            "command": "Review the branch",
            "status": "running",
            "cancellable": true
        }]));
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].cancellable, Some(true));
        assert_eq!(jobs[0].command, "Review the branch");
        let generic = json!([
            {"taskId": "generic_task_123", "type": "task", "description": "d", "status": "running"},
            {"taskId": "background_task_123", "type": "background_task", "command": "sleep 30",
             "status": "running"}
        ]);
        assert!(parse_zcode_background_task_control_items(&generic).is_empty());
    }

    #[test]
    fn bash_tasks_prefer_task_id_and_derive_ids() {
        let jobs = parse_zcode_background_task_control_items(&json!([
            {
                "taskId": "exec_background_123", "id": "call_like_generic_id",
                "toolCallId": "call_00_abc", "toolName": "Bash",
                "command": "node background-ticker.js", "status": "running", "pid": 5542
            },
            {"task_kind": "Local Bash", "input": {"cmd": [" ls ", "", "-la"]}, "pid": "12",
             "started_at": "2026-01-01T00:00:00Z", "state": "Timed-Out", "cancellable": "no"},
            {"taskId": "exec_background_123", "toolName": "shell", "command": "replaced",
             "status": "done"}
        ]));
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].command, "replaced");
        assert_eq!(jobs[0].status, ZCodeBackgroundTaskControlStatus::Completed);
        assert_eq!(jobs[1].job_id, "background-task:12:1767225600000:ls -la");
        assert_eq!(jobs[1].status, ZCodeBackgroundTaskControlStatus::Killed);
        assert_eq!(jobs[1].cancellable, Some(false));
        assert_eq!(normalize_token(Some(" Local--Agent ")), "local_agent");
    }

    #[test]
    fn collects_visible_long_running_items() {
        let jobs = parse_zcode_background_task_control_items(&json!([
            {"jobId": "a", "taskKind": "bash", "command": "x", "status": "running", "startedAt": 0},
            {"jobId": "b", "taskKind": "bash", "command": "y", "status": "running",
             "elapsedMs": 90000},
            {"jobId": "c", "taskKind": "bash", "command": "z", "status": "completed",
             "startedAt": 0},
            {"jobId": "d", "taskKind": "bash", "command": "w", "status": "running",
             "startedAt": 50000}
        ]));
        let visible = collect_visible_zcode_background_task_control_items(&jobs, 60_000.0, None);
        let ids: Vec<&str> = visible.iter().map(|job| job.job_id.as_str()).collect();
        assert_eq!(ids, ["b", "a"]);
        assert_eq!(visible[1].elapsed_ms, Some(60_000.0));
    }
}
