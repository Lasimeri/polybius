//! Port of `apps/zcode-cli/packages/tui/src/app-workflow-seed.ts`: after a cold start or a resumed
//! session the workflow mirror is replayed and named, and the interrupted runs are announced.
//!
//! Three rules:
//!   1. Run state comes from the replay only: `replayWorkflowRuns` gives what the journal casts in
//!      sequence order, the same progress envelopes as live, fed one by one to the shared reducer.
//!      A replay of real events in order cannot move a phase backwards (what stays forbidden is to
//!      make up events from summaries: a summary adds the display name only).
//!   2. The seeds carry display facts only (label, updatedAt): no status is invented and
//!      `resumable` is not guessed (they are state, which the reducer moves).
//!   3. There is no second clock: one query when the screen mounts and one when the application is
//!      replaced; no polling, no interval.
//!
//! `useWorkflowRunSeeding`, an effect that depends on the identity of the two query functions, is
//! [`WorkflowRunSeeding`]: [`WorkflowRunSeeding::update`] gives a [`WorkflowRunSeedingJob`] when
//! they changed, which the host runs on a thread of its own, since both queries block. The
//! callbacks the original reads through a ref (always the newest ones) are the trait
//! [`WorkflowRunSeedingHost`].

use std::collections::HashSet;
use std::sync::Arc;

use zc_i18n::types::{TuiCopy, TuiTranscriptWorkflowInterruptedNoticeInput};
use zc_rt::{CancelReason, CancelToken};
use zc_shared::zcode_protocol_v4::workflow_runs_reducer::WorkflowRunProgressEnvelope;

use crate::app_events::SetStateAction;
use crate::app_model::{Message, MessageRole};
pub use crate::app_workflow_mirror::TuiWorkflowRunSeed;
use crate::types::{TuiListWorkflowRuns, TuiReplayWorkflowRuns, TuiWorkflowRunSummary};

/// `workflowRunSeedFromSummary`: the display facts the server gave; what is absent stays absent
/// (no label is made up).
pub fn workflow_run_seed_from_summary(summary: &TuiWorkflowRunSummary) -> TuiWorkflowRunSeed {
    TuiWorkflowRunSeed {
        run_id: summary.run_id.clone(),
        label: summary.label.clone(),
        updated_at: summary.updated_at,
    }
}

/// `workflowInterruptedNoticeText`: the text of one notice. Without a label it names the run by
/// its id: a missing label is a poorer list, not an error.
pub fn workflow_interrupted_notice_text(seed: &TuiWorkflowRunSeed, copy: &TuiCopy) -> String {
    (copy.transcript.workflow.interrupted_notice)(&TuiTranscriptWorkflowInterruptedNoticeInput {
        label: seed.label.as_deref().unwrap_or(&seed.run_id),
        run_id: &seed.run_id,
    })
}

/// `appendWorkflowInterruptedNotices`: one row per resumable run behind the transcript, nothing
/// without a run. System rows and not user rows: the user did not say this.
pub fn append_workflow_interrupted_notices(
    mut messages: Vec<Message>,
    seeds: &[TuiWorkflowRunSeed],
    copy: &TuiCopy,
) -> Vec<Message> {
    messages.extend(seeds.iter().map(|seed| Message {
        content: workflow_interrupted_notice_text(seed, copy),
        id: None,
        parts: None,
        role: MessageRole::System,
        stream_projected: None,
        streaming: None,
        timeline: None,
    }));
    messages
}

/// `interruptedWorkflowNotices`: the runs to announce after a start or `/resume`, those the server
/// calls `resumable`. Not sorted on purpose: `updatedAt` is for display only, sorting is the
/// store's job (the latest first), and sorting again here would drift from the server's order of
/// equal times.
pub fn interrupted_workflow_notices(
    summaries: &[TuiWorkflowRunSummary],
) -> Vec<TuiWorkflowRunSeed> {
    summaries
        .iter()
        .filter(|summary| summary.resumable == Some(true))
        .map(workflow_run_seed_from_summary)
        .collect()
}

/// What the seeding reads and writes (the input object of `useWorkflowRunSeeding`).
pub trait WorkflowRunSeedingHost {
    /// `copy`.
    fn copy(&self) -> &'static TuiCopy;
    /// `knownRunIds`: the runs the mirror holds already (this process saw events of them); the
    /// replay leaves them out.
    fn known_run_ids(&self) -> HashSet<String>;
    /// `replay`: the envelopes go through the shared reducer.
    fn replay(&self, envelopes: Vec<WorkflowRunProgressEnvelope>);
    /// `seed`.
    fn seed(&self, seeds: Vec<TuiWorkflowRunSeed>);
    /// `setMessages`.
    fn set_messages(&self, action: SetStateAction<Vec<Message>>);
}

/// One run of the effect: the queries to make, until it is cancelled.
#[derive(Clone)]
pub struct WorkflowRunSeedingJob {
    list_workflow_runs: Option<TuiListWorkflowRuns>,
    replay_workflow_runs: Option<TuiReplayWorkflowRuns>,
    cancel: CancelToken,
}

impl WorkflowRunSeedingJob {
    /// Replays first, then seeds once: the replay comes first so that a card shows its real steps
    /// as soon as it appears, the seeds then only add names. Both queries may fail and the screen
    /// starts all the same (live events still draw the runs in flight). Nothing is written once
    /// the job is cancelled.
    pub fn run(&self, host: &dyn WorkflowRunSeedingHost) {
        if let Some(replay) = &self.replay_workflow_runs {
            // A failed replay must not keep the screen from starting.
            let envelopes = replay(&host.known_run_ids());
            if self.cancel.is_cancelled() && envelopes.is_ok() {
                return;
            }
            if let Ok(envelopes) = envelopes
                && !envelopes.is_empty()
            {
                host.replay(envelopes);
            }
        }
        let Some(list) = &self.list_workflow_runs else {
            return;
        };
        let Ok(summaries) = list() else {
            return;
        };
        if self.cancel.is_cancelled() || summaries.is_empty() {
            return;
        }
        host.seed(
            summaries
                .iter()
                .map(workflow_run_seed_from_summary)
                .collect(),
        );
        // The order is the server's (the latest first).
        let resumable = interrupted_workflow_notices(&summaries);
        if resumable.is_empty() {
            return;
        }
        let copy = host.copy();
        host.set_messages(SetStateAction::Update(Box::new(move |current| {
            append_workflow_interrupted_notices(current, &resumable, copy)
        })));
    }
}

/// `useWorkflowRunSeeding`: which query functions the last job used.
#[derive(Default)]
pub struct WorkflowRunSeeding {
    queries: Option<(Option<TuiListWorkflowRuns>, Option<TuiReplayWorkflowRuns>)>,
    running: Option<CancelToken>,
}

impl WorkflowRunSeeding {
    /// The screen draws with these query functions: a new job at the first call and whenever one
    /// of them is another function than before (the application was replaced); the former job is
    /// cancelled then. No job without any function.
    pub fn update(
        &mut self,
        list_workflow_runs: Option<&TuiListWorkflowRuns>,
        replay_workflow_runs: Option<&TuiReplayWorkflowRuns>,
    ) -> Option<WorkflowRunSeedingJob> {
        let same = self.queries.as_ref().is_some_and(|(list, replay)| {
            same_function(list.as_ref(), list_workflow_runs)
                && same_function(replay.as_ref(), replay_workflow_runs)
        });
        if same {
            return None;
        }
        self.stop();
        self.queries = Some((list_workflow_runs.cloned(), replay_workflow_runs.cloned()));
        if list_workflow_runs.is_none() && replay_workflow_runs.is_none() {
            return None;
        }
        let cancel = CancelToken::new();
        self.running = Some(cancel.clone());
        Some(WorkflowRunSeedingJob {
            list_workflow_runs: list_workflow_runs.cloned(),
            replay_workflow_runs: replay_workflow_runs.cloned(),
            cancel,
        })
    }

    /// The screen goes (the effect's cleanup): the job in flight writes nothing more.
    pub fn stop(&mut self) {
        if let Some(cancel) = self.running.take() {
            cancel.cancel(CancelReason::User);
        }
    }
}

/// The identity comparison of an effect's function dependency.
pub(crate) fn same_function<T: ?Sized>(a: Option<&Arc<T>>, b: Option<&Arc<T>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};

    use super::*;
    use crate::app_locale::default_tui_copy;
    use crate::app_sidebar::tests::record;

    fn seed_json(seed: &TuiWorkflowRunSeed) -> Value {
        let mut out = json!({"runId": seed.run_id});
        if let Some(label) = &seed.label {
            out["label"] = json!(label);
        }
        if let Some(at) = seed.updated_at {
            out["updatedAt"] = json!(zc_json::number::canonical(at));
        }
        out
    }

    type Trace = Arc<Mutex<Vec<Value>>>;

    struct Host {
        trace: Trace,
        envelopes: Value,
        messages: Mutex<Vec<Message>>,
    }

    impl WorkflowRunSeedingHost for Host {
        fn copy(&self) -> &'static TuiCopy {
            default_tui_copy()
        }
        fn known_run_ids(&self) -> HashSet<String> {
            HashSet::from(["known".to_string()])
        }
        /// The record's envelopes are placeholders (`{"e": 1}`): their number is compared.
        fn replay(&self, envelopes: Vec<WorkflowRunProgressEnvelope>) {
            assert_eq!(self.envelopes.as_array().unwrap().len(), envelopes.len());
            let row = json!(["replayed", self.envelopes]);
            self.trace.lock().unwrap().push(row);
        }
        fn seed(&self, seeds: Vec<TuiWorkflowRunSeed>) {
            let seeds: Vec<Value> = seeds.iter().map(seed_json).collect();
            self.trace.lock().unwrap().push(json!(["seeded", seeds]));
        }
        fn set_messages(&self, action: SetStateAction<Vec<Message>>) {
            let mut messages = self.messages.lock().unwrap();
            *messages = action.apply(std::mem::take(&mut *messages));
            self.trace
                .lock()
                .unwrap()
                .push(json!(["messages", *messages]));
        }
    }

    #[test]
    fn summaries_give_seeds_and_notices_as_recorded() {
        let row = &record("seedFunctions")[0];
        let summaries: Vec<TuiWorkflowRunSummary> =
            serde_json::from_value(row["summaries"].clone()).unwrap();
        let seeds: Vec<TuiWorkflowRunSeed> = summaries
            .iter()
            .map(workflow_run_seed_from_summary)
            .collect();
        let shown: Vec<Value> = seeds.iter().map(seed_json).collect();
        assert_eq!(json!(shown), row["seeds"]);
        let notices: Vec<String> = seeds
            .iter()
            .map(|seed| workflow_interrupted_notice_text(seed, default_tui_copy()))
            .collect();
        assert_eq!(json!(notices), row["notices"]);
    }

    /// Eleven scripts: both queries, an empty and a failed replay, a failed and an empty list,
    /// one query or none, and a screen that goes while a query runs (`stop`).
    #[test]
    fn the_effect_replays_seeds_and_announces_as_recorded() {
        let rows = record("seeding");
        assert_eq!(rows.len(), 11);
        for row in rows {
            let script = row["script"].clone();
            let trace = Trace::default();
            let seeding = Arc::new(Mutex::new(WorkflowRunSeeding::default()));
            let gate = |name: &'static str| {
                let (trace, seeding) = (trace.clone(), seeding.clone());
                let stop = script["stop"] == json!(format!("before {name}"));
                move |shown: String| {
                    trace.lock().unwrap().push(json!(shown));
                    if stop {
                        trace.lock().unwrap().push(json!("unmount"));
                        seeding.lock().unwrap().stop();
                    }
                }
            };
            let (at_list, at_replay) = (gate("list"), gate("replay"));
            let (listed, replayed) = (script["list"].clone(), script["replay"].clone());
            let answer = |value: &Value| {
                if value == "fails" {
                    Err("no".to_string())
                } else {
                    Ok(value.clone())
                }
            };
            let list: Option<TuiListWorkflowRuns> = (!listed.is_null()).then(|| {
                let query: TuiListWorkflowRuns = Arc::new(move || {
                    at_list("list".to_string());
                    answer(&listed).map(|value| serde_json::from_value(value).unwrap())
                });
                query
            });
            let replay: Option<TuiReplayWorkflowRuns> = (!replayed.is_null()).then(|| {
                let query: TuiReplayWorkflowRuns = Arc::new(move |known: &HashSet<String>| {
                    let known: Vec<&str> = known.iter().map(String::as_str).collect();
                    at_replay(format!("replay {}", known.join(",")));
                    answer(&replayed).map(|value| {
                        let count = value.as_array().unwrap().len();
                        vec![WorkflowRunProgressEnvelope::default(); count]
                    })
                });
                query
            });
            let host = Host {
                trace: trace.clone(),
                envelopes: script["replay"].clone(),
                messages: Mutex::new(vec![
                    serde_json::from_value(json!({"role": "user", "content": "Hi"})).unwrap(),
                ]),
            };
            let job = seeding
                .lock()
                .unwrap()
                .update(list.as_ref(), replay.as_ref());
            // The second drawing with the same functions starts nothing.
            let again = seeding
                .lock()
                .unwrap()
                .update(list.as_ref(), replay.as_ref());
            assert!(again.is_none());
            if let Some(job) = job {
                job.run(&host);
            }
            assert_eq!(json!(*trace.lock().unwrap()), row["trace"], "{script}");
        }
    }
}
