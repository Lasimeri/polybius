//! Port of `packages/services/src/task-facts/contract.example.ts` (5 lines): how a caller renames a
//! task.
//!
//! [`rename_task_example`] is the original's `renameTaskExample`.
//!
//! The caller's token goes to the port, whose method takes one; the original has no signal there.
//!
//! Proven by one test against a double of the port.

use zc_rt::CancelToken;
use zc_shared::errors::SharedError;
use zc_shared::zcode_task_types_core::ZCodeTaskMeta;

use super::contract::{TaskFactMutation, TaskFactTarget, TaskFactsContract};

/// The caller sends its intent. It must not change the title on its own side first, nor build a
/// second queue that tries again.
pub fn rename_task_example(
    facts: &dyn TaskFactsContract,
    target: &TaskFactTarget,
    cancel: &CancelToken,
) -> Result<Option<ZCodeTaskMeta>, SharedError> {
    let intent = TaskFactMutation::Rename {
        title: "Review project".to_owned(),
    };
    facts.mutate(target, &intent, cancel)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Mutex;

    use serde_json::json;
    use zc_rt::CancelReason;
    use zc_shared::zcode_protocol_v4::sessions_index::SessionSummary;

    use super::super::contract::TaskWorkspace;
    use super::*;

    /// What one call of `mutate` was given.
    #[derive(Debug, PartialEq)]
    struct Mutation {
        target: TaskFactTarget,
        renames_to_the_example_title: bool,
        fired: bool,
    }

    struct RecordingFacts {
        answer: Result<Option<ZCodeTaskMeta>, SharedError>,
        mutations: Mutex<Vec<Mutation>>,
    }

    impl TaskFactsContract for RecordingFacts {
        fn ingest(
            &self,
            _target: &TaskWorkspace,
            _summary: &SessionSummary,
        ) -> Result<ZCodeTaskMeta, SharedError> {
            panic!("the example takes in no session")
        }

        fn removed(&self, _target: &TaskFactTarget) -> Result<(), SharedError> {
            panic!("the example removes no task")
        }

        fn refresh(
            &self,
            _target: &TaskFactTarget,
            _cancel: &CancelToken,
        ) -> Result<Option<ZCodeTaskMeta>, SharedError> {
            panic!("the example asks for no task anew")
        }

        fn mutate(
            &self,
            target: &TaskFactTarget,
            intent: &TaskFactMutation,
            cancel: &CancelToken,
        ) -> Result<Option<ZCodeTaskMeta>, SharedError> {
            self.mutations.lock().unwrap().push(Mutation {
                target: target.clone(),
                renames_to_the_example_title: matches!(
                    intent,
                    TaskFactMutation::Rename { title } if title == "Review project"
                ),
                fired: cancel.check().is_err(),
            });
            self.answer.clone()
        }

        fn reconcile(
            &self,
            _target: &TaskWorkspace,
            _present_session_ids: &HashSet<String>,
            _still_current: &(dyn Fn() -> bool + Send + Sync),
            _cancel: &CancelToken,
        ) -> Result<(), SharedError> {
            panic!("the example reconciles nothing")
        }
    }

    #[test]
    fn the_example_sends_one_rename_and_answers_what_the_facts_answer() {
        let target = TaskFactTarget {
            workspace: TaskWorkspace {
                workspace_path: "/invented/project".to_owned(),
                workspace_identity: None,
            },
            task_id: "task-1".to_owned(),
        };
        let renamed: ZCodeTaskMeta = serde_json::from_value(json!({
            "taskId": "task-1",
            "traceId": "trace-1",
            "title": "Review project",
            "workspacePath": "/invented/project",
            "createdAt": 1,
            "updatedAt": 2,
            "mode": "default",
        }))
        .expect("the invented task has every member that a task needs");
        let cases = [
            ("renamed", Ok(Some(renamed)), false),
            ("no such task", Ok(None), true),
            ("failed", Err(SharedError::message("no agent")), false),
        ];
        for (case, answer, fired) in cases {
            let facts = RecordingFacts {
                answer: answer.clone(),
                mutations: Mutex::new(Vec::new()),
            };
            let cancel = CancelToken::new();
            if fired {
                cancel.cancel(CancelReason::Shutdown);
            }

            let answered = rename_task_example(&facts, &target, &cancel);

            assert!(answered == answer, "{case}: another answer");
            assert_eq!(
                *facts.mutations.lock().unwrap(),
                [Mutation {
                    target: target.clone(),
                    renames_to_the_example_title: true,
                    fired,
                }],
                "{case}"
            );
        }
    }
}
