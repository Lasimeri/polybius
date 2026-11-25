//! Port of `packages/shared/src/background-bash-jobs.ts`: the Bash subset of the background
//! task control items.
//!
//! Differences from the TypeScript: `ZCodeBackgroundBashJob` is the control item type itself,
//! because Rust has no intersection type narrowing `taskKind` to `"bash"`; the invariant is kept
//! by [`parse_zcode_background_bash_jobs`], the only producer, and the `now` defaults
//! (`Date.now()`) are explicit parameters.

use serde_json::Value;

use crate::background_task_controls::{
    BackgroundTaskControlKind, ZCodeBackgroundTaskControlItem, ZCodeBackgroundTaskControlStatus,
    collect_visible_zcode_background_task_control_items,
    get_zcode_background_task_control_item_elapsed_ms,
    is_active_zcode_background_task_control_item, parse_zcode_background_task_control_items,
};

/// The status of a background Bash job.
pub type ZCodeBackgroundBashJobStatus = ZCodeBackgroundTaskControlStatus;

/// A background Bash job: a control item whose `task_kind` is `bash`.
pub type ZCodeBackgroundBashJob = ZCodeBackgroundTaskControlItem;

/// The Bash jobs among the control items of the records in `value`.
pub fn parse_zcode_background_bash_jobs(value: &Value) -> Vec<ZCodeBackgroundBashJob> {
    parse_zcode_background_task_control_items(value)
        .into_iter()
        .filter(is_background_bash_job)
        .collect()
}

/// Whether the job is still running.
pub fn is_active_zcode_background_bash_job(job: &ZCodeBackgroundBashJob) -> bool {
    is_active_zcode_background_task_control_item(job)
}

/// How long the job has run at `now` (ms since the epoch).
pub fn get_zcode_background_bash_job_elapsed_ms(job: &ZCodeBackgroundBashJob, now: f64) -> f64 {
    get_zcode_background_task_control_item_elapsed_ms(job, now)
}

/// The running jobs that have run at least `threshold_ms` (default 30 s) at `now`, with
/// `elapsed_ms` filled in, longest first.
pub fn collect_visible_zcode_background_bash_jobs(
    jobs: &[ZCodeBackgroundBashJob],
    now: f64,
    threshold_ms: Option<f64>,
) -> Vec<ZCodeBackgroundBashJob> {
    collect_visible_zcode_background_task_control_items(jobs, now, threshold_ms)
}

fn is_background_bash_job(job: &ZCodeBackgroundTaskControlItem) -> bool {
    job.task_kind == BackgroundTaskControlKind::Bash
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn jobs() -> Vec<ZCodeBackgroundBashJob> {
        parse_zcode_background_bash_jobs(&json!([
            {"jobId": "bash-1", "taskKind": "bash", "command": "sleep 100", "status": "running",
             "startedAt": 1000},
            {"jobId": "agent-1", "taskKind": "agent", "command": "research", "status": "running",
             "startedAt": 1000},
            {"jobId": "bash-2", "taskKind": "bash", "command": "make", "status": "completed",
             "startedAt": 1000},
            {"jobId": "bash-3", "taskKind": "bash", "command": "tail -f log", "status": "running",
             "startedAt": 59000}
        ]))
    }

    // From test/backgroundBashJobs.test.ts.
    #[test]
    fn the_cancel_id_prefers_the_protocol_task_id() {
        let jobs = parse_zcode_background_bash_jobs(&json!([{
            "taskId": "exec_background_123",
            "id": "call_like_generic_id",
            "toolCallId": "call_00_abc",
            "toolName": "Bash",
            "command": "node background-ticker.js",
            "status": "running",
            "pid": 5542
        }]));
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].job_id, "exec_background_123");
        assert_eq!(jobs[0].tool_call_id.as_deref(), Some("call_00_abc"));
        assert_eq!(jobs[0].command, "node background-ticker.js");
        assert_eq!(jobs[0].task_kind, BackgroundTaskControlKind::Bash);
        assert_eq!(jobs[0].status, ZCodeBackgroundBashJobStatus::Running);
        assert_eq!(jobs[0].pid, Some(5542.0));
    }

    #[test]
    fn the_bash_parser_does_not_include_background_agent_tasks() {
        let jobs = parse_zcode_background_bash_jobs(&json!([{
            "taskId": "agent_background_123",
            "toolCallId": "call_agent_00",
            "toolName": "Agent",
            "description": "Review the branch",
            "status": "running"
        }]));
        assert!(jobs.is_empty());
    }

    #[test]
    fn parsing_keeps_only_bash_jobs() {
        let ids: Vec<String> = jobs().into_iter().map(|job| job.job_id).collect();
        assert_eq!(ids, vec!["bash-1", "bash-2", "bash-3"]);
        assert!(parse_zcode_background_bash_jobs(&json!("not a list")).is_empty());
    }

    #[test]
    fn activity_and_elapsed_time_follow_the_control_item_rules() {
        let jobs = jobs();
        assert!(is_active_zcode_background_bash_job(&jobs[0]));
        assert!(!is_active_zcode_background_bash_job(&jobs[1]));
        assert_eq!(
            get_zcode_background_bash_job_elapsed_ms(&jobs[0], 61_000.0),
            60_000.0
        );
        assert_eq!(
            get_zcode_background_bash_job_elapsed_ms(&jobs[2], 61_000.0),
            2_000.0
        );
    }

    #[test]
    fn only_long_running_jobs_are_visible() {
        let visible = collect_visible_zcode_background_bash_jobs(&jobs(), 61_000.0, None);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].job_id, "bash-1");
        assert_eq!(visible[0].elapsed_ms, Some(60_000.0));
        let all = collect_visible_zcode_background_bash_jobs(&jobs(), 61_000.0, Some(0.0));
        let ids: Vec<&str> = all.iter().map(|job| job.job_id.as_str()).collect();
        assert_eq!(ids, vec!["bash-1", "bash-3"]);
    }
}
