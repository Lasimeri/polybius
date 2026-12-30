//! Port of `packages/services/src/task-facts/repairSubagentTaskIndex.ts` (39 lines): takes the rows
//! of subagents out of the host's index of tasks, where an older version had put them.
//!
//! IT REMOVES ROWS OF A USER'S INDEX OF TASKS THROUGH THE REPO THAT IS HANDED IN. The file itself
//! writes no statement, starts nothing, opens nothing, joins no path and makes no text of its own;
//! the transcript of a session is not touched.
//!
//! A REMOVAL NEEDS ALL FOUR OF THESE TOGETHER:
//! - THE CALLER'S `is_current` STILL SAYS YES, asked for each session.
//! - THE AGENT GIVES THE SESSION AN AUXILIARY KIND ([`is_auxiliary_session_kind`]); an absent kind is
//!   none.
//! - ITS ID STANDS IN THE BATCH THAT WAS ASKED FOR, which holds ids of the index alone, none of them
//!   visible.
//! - THE WORKSPACE KEY OF THE ANSWER IS THE KEY OF THE TARGET ([`resolve_workspace_key`]).
//!
//! A SESSION THAT THE AGENT DOES NOT ANSWER IS NEVER REMOVED. The agent is asked with
//! [`SubagentRuntimePolicy::ExistingOnly`] every time: a repair starts no runtime.
//!
//! As in the original: a session that is answered twice is removed twice and announced twice; a row
//! that goes while the caller's judgement turns is announced to nobody; behind an error the rows
//! removed before it stay removed.
//!
//! NO LOCK, NO TURN AND NO THREAD: `is_current` and `on_removed`, the caller's functions, run with
//! nothing held, and a panic of either passes through. What an `is_current` that throws does in the
//! original is not recorded. A REMOVAL TAKES NO TURN OF `TaskFacts` (index.rs): an `ingest` of the
//! same task on another thread can write the row again behind it, as it can in the original between
//! two awaits.
//!
//! RECORDED DEVIATION: the cancel token, which the original has not. It is asked before the list of
//! the repo, before each batch and before each removal, and the agent's answer is waited for with
//! it. A removal that has begun does not heed it and is still announced; the rows removed before it
//! fires stay removed. That `is_current` is asked before the token is the port's own order, which no
//! row decides: a repair that is not wanted any more ends without an error.
//!
//! NO DEBUG: [`SubagentIndexRepair`].
//!
//! Proven by the 43 `repair` rows of lanes/t26/repair_subagent_task_index_probe.out, taken under bun
//! over an index and an agent that are doubles.

use zc_rt::CancelToken;
use zc_shared::errors::SharedError;
use zc_shared::task_realtime_core::resolve_workspace_key;
use zc_shared::zcode_protocol_legacy_types::is_auxiliary_session_kind;

use super::contract::{
    SubagentIndexRepair, SubagentRuntimePolicy, SubagentSessionQuery, TaskFactTarget, TaskWorkspace,
};

/// How many sessions one question to the agent names.
const IDENTITY_QUERY_BATCH_SIZE: usize = 64;

fn key_of(workspace: &TaskWorkspace) -> String {
    resolve_workspace_key(
        &workspace.workspace_path,
        workspace.workspace_identity.as_deref(),
    )
}

/// An older version wrote cold-recovered children into the main list. This clears only derived rows
/// of the index that the authoritative identity confirms, and deletes no transcript of the agent.
pub fn repair_subagent_task_index(
    params: &SubagentIndexRepair,
    cancel: &CancelToken,
) -> Result<(), SharedError> {
    cancel.check()?;
    let target = &params.target;
    // The index may keep the label of an old provider; whether a row is a child is judged by the
    // identity that the command line answers, and by nothing else.
    let mut ids = params.task_index_repo.list_task_ids(target)?;
    ids.retain(|id| !params.visible_session_ids.contains(id));
    let target_key = key_of(target);
    for batch in ids.chunks(IDENTITY_QUERY_BATCH_SIZE) {
        if !(params.is_current)() {
            return Ok(());
        }
        cancel.check()?;
        let query = SubagentSessionQuery {
            workspace: target.clone(),
            session_ids: batch.to_vec(),
            runtime_policy: SubagentRuntimePolicy::ExistingOnly,
        };
        // An old agent that does not know the parameter fails here. A missing record, an answer of
        // another identity and a subscription that has ended never mean that a row may go.
        for session in params.agent_service.list_sessions(&query, cancel)? {
            if !(params.is_current)() {
                return Ok(());
            }
            if !is_auxiliary_session_kind(session.session_kind.as_deref())
                || !batch.contains(&session.session_id)
                || key_of(&session.workspace) != target_key
            {
                continue;
            }
            cancel.check()?;
            params
                .task_index_repo
                .remove_subagent_index_row(&TaskFactTarget {
                    workspace: target.clone(),
                    task_id: session.session_id,
                })?;
            if (params.is_current)() {
                (params.on_removed)();
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use zc_rt::CancelReason;

    use super::super::contract::{
        SubagentIndexAgentService, SubagentRuntimePolicy, SubagentSessionIdentity,
        SubagentSessionQuery, SubagentTaskIndexRepo, TaskFactTarget, TaskWorkspace,
    };
    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/repair_subagent_task_index_probe.out");

    /// The index, the agent and the caller's two functions of one case, as the probe has them.
    struct Double {
        given: Value,
        calls: Mutex<Vec<Value>>,
        cancel: CancelToken,
        /// The call that fires the token, at its first time.
        fires: &'static str,
    }

    fn workspace_of(value: &Value) -> TaskWorkspace {
        TaskWorkspace {
            workspace_path: value["path"].as_str().unwrap().to_owned(),
            workspace_identity: value["identity"].as_str().map(str::to_owned),
        }
    }

    fn shown(workspace: &TaskWorkspace) -> Value {
        json!({ "path": workspace.workspace_path, "identity": workspace.workspace_identity })
    }

    fn texts(value: &Value) -> Vec<String> {
        let list = value.as_array().unwrap();
        list.iter()
            .map(|text| text.as_str().unwrap().to_owned())
            .collect()
    }

    impl Double {
        fn count(&self, call: &str) -> usize {
            let calls = self.calls.lock().unwrap();
            calls.iter().filter(|made| made["call"] == call).count()
        }

        /// Notes a call and fails where the case says so.
        fn note(&self, call: &str, mut made: Value) -> Result<(), SharedError> {
            made["call"] = json!(call);
            self.calls.lock().unwrap().push(made);
            if self.fires == call {
                self.cancel.cancel(CancelReason::User);
            }
            let fails = &self.given["fails"];
            if fails["call"] == call && fails["number"] == self.count(call) {
                return Err(SharedError::message(format!("the double's {call}")));
            }
            Ok(())
        }

        fn is_current(&self) -> bool {
            let number = self.count("current") + 1;
            let no = self.given["no"].as_array().unwrap();
            let answer = !no.contains(&json!(number));
            self.note("current", json!({ "answer": answer })).unwrap();
            answer
        }

        /// The ids of the rows that were removed.
        fn removed(&self) -> Vec<String> {
            let calls = self.calls.lock().unwrap();
            calls
                .iter()
                .filter(|made| made["call"] == "remove")
                .map(|made| made["id"].as_str().unwrap().to_owned())
                .collect()
        }
    }

    impl SubagentTaskIndexRepo for Double {
        fn list_task_ids(&self, target: &TaskWorkspace) -> Result<Vec<String>, SharedError> {
            self.note("list", json!({ "workspace": shown(target) }))?;
            Ok(texts(&self.given["index"]))
        }

        fn remove_subagent_index_row(&self, target: &TaskFactTarget) -> Result<(), SharedError> {
            let made = json!({ "workspace": shown(&target.workspace), "id": target.task_id });
            self.note("remove", made)
        }
    }

    impl SubagentIndexAgentService for Double {
        fn list_sessions(
            &self,
            query: &SubagentSessionQuery,
            _cancel: &CancelToken,
        ) -> Result<Vec<SubagentSessionIdentity>, SharedError> {
            let policy = match query.runtime_policy {
                SubagentRuntimePolicy::ExistingOnly => "existing-only",
            };
            let made = json!({
                "workspace": shown(&query.workspace),
                "ids": query.session_ids,
                "policy": policy,
            });
            self.note("sessions", made)?;
            let answers = self.given["answers"].as_array().unwrap();
            let Some(answer) = answers.get(self.count("sessions") - 1) else {
                return Ok(Vec::new());
            };
            let sessions = answer.as_array().unwrap().iter();
            Ok(sessions
                .map(|session| SubagentSessionIdentity {
                    session_id: session["id"].as_str().unwrap().to_owned(),
                    session_kind: session["kind"].as_str().map(str::to_owned),
                    workspace: workspace_of(&session["workspace"]),
                })
                .collect())
        }
    }

    /// The double of a case and what the repair is given.
    fn case(given: &Value, fires: &'static str) -> (Arc<Double>, SubagentIndexRepair) {
        let double = Arc::new(Double {
            given: given.clone(),
            calls: Mutex::default(),
            cancel: CancelToken::new(),
            fires,
        });
        let (judge, listener) = (double.clone(), double.clone());
        let params = SubagentIndexRepair {
            target: workspace_of(&given["target"]),
            visible_session_ids: texts(&given["visible"]).into_iter().collect::<HashSet<_>>(),
            agent_service: double.clone(),
            task_index_repo: double.clone(),
            is_current: Box::new(move || judge.is_current()),
            on_removed: Box::new(move || {
                let noted = listener.note("announce", json!({}));
                assert!(noted.is_ok(), "the listener's");
            }),
        };
        (double, params)
    }

    fn rows() -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["kind"] == "repair")
            .collect()
    }

    fn row(name: &str) -> Value {
        rows().into_iter().find(|row| row["name"] == name).unwrap()
    }

    /// Every case but `announcement-fails`, which the test of the panic plays.
    #[test]
    fn every_case_plays_as_in_the_original() {
        let mut rows = rows();
        rows.retain(|row| row["name"] != "announcement-fails");
        assert_eq!(rows.len(), 42);
        let mut failures = Vec::new();
        for row in &rows {
            let (double, params) = case(&row["given"], "");
            let end = match repair_subagent_task_index(&params, &double.cancel) {
                Ok(()) => "done".to_owned(),
                Err(error) => error.to_string(),
            };
            if row["end"] != end {
                failures.push(format!("{}: the end", row["name"]));
            }
            if row["calls"] != Value::Array(double.calls.lock().unwrap().clone()) {
                failures.push(format!("{}: the calls", row["name"]));
            }
        }
        assert!(failures.is_empty(), "{}: {failures:?}", failures.len());
    }

    /// Two children in one batch, and where the token fires.
    #[test]
    fn a_token_ends_the_repair_before_the_next_step() {
        let given = &row("second-removal-fails")["given"];
        for (fires, removed, last) in [
            ("list", vec![], "current"),
            ("sessions", vec![], "current"),
            ("remove", vec!["a"], "current"),
        ] {
            let (double, params) = case(given, fires);
            let end = repair_subagent_task_index(&params, &double.cancel);
            assert!(
                end.is_err_and(|error| error.is_cancelled()),
                "{fires}: the end"
            );
            assert_eq!(double.removed(), removed, "{fires}");
            assert_eq!(double.count("announce"), removed.len(), "{fires}");
            let calls = double.calls.lock().unwrap();
            assert_eq!(calls.last().unwrap()["call"], last, "{fires}");
        }
        let (double, params) = case(given, "");
        double.cancel.cancel(CancelReason::User);
        let end = repair_subagent_task_index(&params, &double.cancel);
        assert!(end.is_err_and(|error| error.is_cancelled()), "before: end");
        assert!(double.calls.lock().unwrap().is_empty(), "before: calls");
    }

    /// The row `announcement-fails`: the original's listener throws, the port's panics.
    #[test]
    fn a_listener_that_panics_passes_through_and_the_row_stays_removed() {
        let row = row("announcement-fails");
        let (double, params) = case(&row["given"], "");
        let work = AssertUnwindSafe(|| repair_subagent_task_index(&params, &double.cancel));
        assert!(catch_unwind(work).is_err(), "the panic was kept");
        assert_eq!(double.removed(), ["a"]);
        let same = row["calls"] == Value::Array(double.calls.lock().unwrap().clone());
        assert!(same, "the calls");
    }
}
