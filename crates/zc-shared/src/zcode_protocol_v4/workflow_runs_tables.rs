//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-tables.ts`: the upsert semantics
//! of the **bounded tables** inside `workflowRuns`.
//!
//! Split out of workflow-runs-reducer.ts (the max-lines gate), the same precedent as
//! -started.ts / -phases.ts / -eviction.ts and the same discipline: pure functions, no clock, no
//! I/O.
//!
//! The two functions are two halves of one sentence: how a table recognizes "this is the same
//! record", and what happens when it is full. Hitting the bound means **refuse the new one, still
//! update existing ones**: freezing the phase of a running instance at "queued" misleads a reader
//! more than listing one instance fewer (that cell of the graph would show "not started"
//! forever). Who may make room for a newcomer is another matter, in workflow-runs-eviction.ts.
//!
//! Difference from the TypeScript: the structural constraint `T extends { siteId; ordinal }` is
//! the trait [`WorkflowInstanceKeyed`], implemented for the actor, node and report entries.

use super::workflow_runs::{
    WorkflowRunActor, WorkflowRunNode, WorkflowRunPendingQuestion, WorkflowRunReport,
};

/// The result of one bounded upsert. `truncated` = this record **did not make it into the
/// table** (as opposed to "already in the table, updated in place").
#[derive(Debug, Clone, PartialEq)]
pub struct BoundedUpsert<T> {
    /// The table after the upsert.
    pub list: Vec<T>,
    /// The record was refused.
    pub truncated: bool,
}

/// An entry identified by its site instance (site id times ordinal).
pub trait WorkflowInstanceKeyed {
    /// The site id.
    fn site_id(&self) -> &str;
    /// The ordinal at the site.
    fn ordinal(&self) -> u64;
}

impl WorkflowInstanceKeyed for WorkflowRunActor {
    fn site_id(&self) -> &str {
        &self.site_id
    }
    fn ordinal(&self) -> u64 {
        self.ordinal
    }
}

impl WorkflowInstanceKeyed for WorkflowRunNode {
    fn site_id(&self) -> &str {
        &self.site_id
    }
    fn ordinal(&self) -> u64 {
        self.ordinal
    }
}

impl WorkflowInstanceKeyed for WorkflowRunReport {
    fn site_id(&self) -> &str {
        &self.site_id
    }
    fn ordinal(&self) -> u64 {
        self.ordinal
    }
}

/// The options of [`upsert_bounded_by_instance`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpsertBoundedByInstanceOptions {
    /// `Some(false)` admits no new entry.
    pub admit_new: Option<bool>,
}

/// Upserts into a bounded list by (siteId, ordinal) (the deduplication key of the actors /
/// nodes / reports tables).
///
/// `admit_new: false` extends "take no new entry" from the bound to other reasons (a replayed
/// event, an intermediate phase of an instance outside the table; see `born` in the node branch
/// of the reduction), with output **word for word identical** to a refusal at the bound,
/// because it says the same thing: this instance is not in the table. The caller counts as
/// usual from it.
pub fn upsert_bounded_by_instance<T: WorkflowInstanceKeyed + Clone>(
    list: &[T],
    entry: T,
    limit: usize,
    options: Option<UpsertBoundedByInstanceOptions>,
) -> BoundedUpsert<T> {
    let index = list
        .iter()
        .position(|item| item.site_id() == entry.site_id() && item.ordinal() == entry.ordinal());
    if let Some(index) = index {
        let mut next = list.to_vec();
        next[index] = entry;
        return BoundedUpsert {
            list: next,
            truncated: false,
        };
    }
    if options.unwrap_or_default().admit_new == Some(false) || list.len() >= limit {
        return BoundedUpsert {
            list: list.to_vec(),
            truncated: true,
        };
    }
    let mut next = list.to_vec();
    next.push(entry);
    BoundedUpsert {
        list: next,
        truncated: false,
    }
}

/// Upserts into the bounded table of parked questions by `qid`.
///
/// The same bound semantics as [`upsert_bounded_by_instance`] (refuse new, still update
/// existing), only with another key: an escalation has no site instance identity, its qid is
/// the key. The two are not merged into one generic function because **how the key is taken**
/// is the only thing to say here; merged, the call site would pass a key function and a reader
/// could no longer see "what this table deduplicates by".
pub fn upsert_bounded_by_qid(
    list: &[WorkflowRunPendingQuestion],
    entry: WorkflowRunPendingQuestion,
    limit: usize,
) -> BoundedUpsert<WorkflowRunPendingQuestion> {
    let index = list.iter().position(|item| item.qid == entry.qid);
    if let Some(index) = index {
        let mut next = list.to_vec();
        next[index] = entry;
        return BoundedUpsert {
            list: next,
            truncated: false,
        };
    }
    if list.len() >= limit {
        return BoundedUpsert {
            list: list.to_vec(),
            truncated: true,
        };
    }
    let mut next = list.to_vec();
    next.push(entry);
    BoundedUpsert {
        list: next,
        truncated: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(site_id: &str, ordinal: u64, preview: &str) -> WorkflowRunReport {
        serde_json::from_value(serde_json::json!({
            "siteId": site_id, "ordinal": ordinal, "preview": preview
        }))
        .expect("report")
    }

    #[test]
    fn refuses_new_and_updates_existing_at_the_bound() {
        let list = vec![report("a", 0, "x")];
        let updated = upsert_bounded_by_instance(&list, report("a", 0, "y"), 1, None);
        assert!(!updated.truncated);
        assert_eq!(updated.list[0].preview, "y");
        let refused = upsert_bounded_by_instance(&list, report("b", 0, "z"), 1, None);
        assert!(refused.truncated);
        assert_eq!(refused.list, list);
        let not_admitted = upsert_bounded_by_instance(
            &list,
            report("b", 0, "z"),
            9,
            Some(UpsertBoundedByInstanceOptions {
                admit_new: Some(false),
            }),
        );
        assert!(not_admitted.truncated);
        let added = upsert_bounded_by_instance(&list, report("b", 0, "z"), 9, None);
        assert_eq!(added.list.len(), 2);
    }
}
