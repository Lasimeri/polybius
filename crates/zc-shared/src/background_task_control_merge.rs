//! Port of `packages/shared/src/background-task-control-merge.ts`: merging background task
//! control items by job id.

use std::collections::HashMap;

use crate::background_task_controls::ZCodeBackgroundTaskControlItem;

/// The items of `current` with every item of `updates` merged in by `job_id`: an update replaces
/// the current item of the same id in place (keeping its position), and an id seen for the first
/// time is appended in update order.
pub fn merge_zcode_background_task_control_items(
    current: &[ZCodeBackgroundTaskControlItem],
    updates: &[ZCodeBackgroundTaskControlItem],
) -> Vec<ZCodeBackgroundTaskControlItem> {
    // A JavaScript `Map` keeps the insertion position of a key that is set again.
    let mut jobs: Vec<ZCodeBackgroundTaskControlItem> = Vec::with_capacity(current.len());
    let mut index_by_id: HashMap<&str, usize> = HashMap::with_capacity(current.len());
    for job in current.iter().chain(updates) {
        match index_by_id.get(job.job_id.as_str()) {
            Some(&index) => jobs[index] = job.clone(),
            None => {
                index_by_id.insert(job.job_id.as_str(), jobs.len());
                jobs.push(job.clone());
            }
        }
    }
    jobs
}

#[cfg(test)]
mod tests {
    use crate::background_task_controls::{
        BackgroundTaskControlKind, ZCodeBackgroundTaskControlStatus,
    };

    use super::*;

    fn job(id: &str, command: &str) -> ZCodeBackgroundTaskControlItem {
        ZCodeBackgroundTaskControlItem {
            job_id: id.to_owned(),
            tool_call_id: None,
            command: command.to_owned(),
            task_kind: BackgroundTaskControlKind::Bash,
            cancellable: None,
            title: None,
            status: ZCodeBackgroundTaskControlStatus::Running,
            started_at: None,
            elapsed_ms: None,
            pid: None,
            stdout_tail: None,
            stderr_tail: None,
            output_tail: None,
            raw: None,
        }
    }

    fn ids_and_commands(jobs: &[ZCodeBackgroundTaskControlItem]) -> Vec<(&str, &str)> {
        jobs.iter()
            .map(|job| (job.job_id.as_str(), job.command.as_str()))
            .collect()
    }

    #[test]
    fn updates_replace_in_place_and_new_ids_are_appended() {
        let current = [job("a", "old a"), job("b", "old b")];
        let updates = [job("c", "new c"), job("a", "new a")];
        let merged = merge_zcode_background_task_control_items(&current, &updates);
        assert_eq!(
            ids_and_commands(&merged),
            vec![("a", "new a"), ("b", "old b"), ("c", "new c")]
        );
    }

    // From test/backgroundBashJobs.test.ts ("merges partial background task control updates by
    // job id").
    #[test]
    fn a_partial_update_changes_status_and_output_only_of_its_job() {
        let mut agent = job("background_task_2", "Review branch");
        agent.task_kind = BackgroundTaskControlKind::Agent;
        let running = job("background_task_1", "sleep 1");
        let mut completed = job("background_task_1", "sleep 1");
        completed.status = ZCodeBackgroundTaskControlStatus::Completed;
        completed.output_tail = Some("done".to_owned());

        let merged = merge_zcode_background_task_control_items(
            &[running, agent.clone()],
            std::slice::from_ref(&completed),
        );
        assert_eq!(merged, vec![completed, agent]);
        assert_eq!(
            merged[0].status,
            ZCodeBackgroundTaskControlStatus::Completed
        );
        assert_eq!(merged[0].output_tail.as_deref(), Some("done"));
        assert_eq!(merged[1].status, ZCodeBackgroundTaskControlStatus::Running);
    }

    #[test]
    fn empty_inputs_merge_to_the_other_side() {
        let jobs = [job("a", "x")];
        assert_eq!(merge_zcode_background_task_control_items(&jobs, &[]), jobs);
        assert_eq!(merge_zcode_background_task_control_items(&[], &jobs), jobs);
        assert!(merge_zcode_background_task_control_items(&[], &[]).is_empty());
    }

    #[test]
    fn duplicate_ids_inside_one_side_collapse_to_the_last() {
        let current = [job("a", "first"), job("a", "second")];
        let merged = merge_zcode_background_task_control_items(&current, &[]);
        assert_eq!(ids_and_commands(&merged), vec![("a", "second")]);
    }
}
