//! Port of `apps/zcode-cli/packages/tui/src/app-workflow-controller.ts`: the mirror of the workflow
//! runs with its cards, and which cards are unfolded.
//!
//! State and what follows from it only; the session's events reach the mirror through
//! [`TuiWorkflowRuns::set_mirror`], which the screen's event reducer calls.
//!
//! Differences: the hook `useTuiWorkflowRuns` is [`TuiWorkflowRuns`]. Its seeding asks two queries
//! that block: [`TuiWorkflowRuns::update`] gives a [`WorkflowRunSeedingJob`] which the host runs on
//! a thread of its own with a [`TuiWorkflowRunsSeedingHost`], so the state is shared. A set and a
//! map are sorted here; the original keeps the order of insertion and only looks things up in them.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zc_i18n::types::TuiCopy;
use zc_shared::zcode_protocol_v4::workflow_runs_reducer::WorkflowRunProgressEnvelope;

use crate::app_events::SetStateAction;
use crate::app_model::Message;
use crate::app_workflow_mirror::{
    TuiWorkflowCard, TuiWorkflowMirror, TuiWorkflowRunSeed, apply_workflow_progress_to_mirror,
    build_tui_workflow_card_index, empty_tui_workflow_mirror, seed_workflow_mirror,
};
use crate::app_workflow_seed::{WorkflowRunSeeding, WorkflowRunSeedingHost, WorkflowRunSeedingJob};
use crate::types::TuiOptions;

/// What separates the run ids in `runIdsKey`.
const RUN_ID_SEPARATOR: &str = "\0";

/// `useTuiWorkflowRuns` (`TuiWorkflowRunsController`).
pub struct TuiWorkflowRuns {
    mirror: TuiWorkflowMirror,
    expanded_run_ids: BTreeSet<String>,
    seeding: WorkflowRunSeeding,
}

impl Default for TuiWorkflowRuns {
    fn default() -> TuiWorkflowRuns {
        TuiWorkflowRuns {
            mirror: empty_tui_workflow_mirror(),
            expanded_run_ids: BTreeSet::new(),
            seeding: WorkflowRunSeeding::default(),
        }
    }
}

impl TuiWorkflowRuns {
    /// The screen draws with these options: the job that seeds the mirror, once when the screen
    /// appears and again when a query is another function. There is no polling.
    pub fn update(&mut self, options: &TuiOptions) -> Option<WorkflowRunSeedingJob> {
        self.seeding.update(
            options.list_workflow_runs.as_ref(),
            options.replay_workflow_runs.as_ref(),
        )
    }

    /// `mirror`.
    pub fn mirror(&self) -> &TuiWorkflowMirror {
        &self.mirror
    }

    /// `setMirror`.
    pub fn set_mirror(&mut self, action: SetStateAction<TuiWorkflowMirror>) {
        self.mirror = action.apply(std::mem::take(&mut self.mirror));
    }

    /// `cardsByToolCallId`.
    pub fn cards_by_tool_call_id(&self) -> BTreeMap<String, TuiWorkflowCard> {
        build_tui_workflow_card_index(&self.mirror)
    }

    /// `expandedRunIds`.
    pub fn expanded_run_ids(&self) -> &BTreeSet<String> {
        &self.expanded_run_ids
    }

    /// `toggleExpansion`.
    pub fn toggle_expansion(&mut self, run_id: &str) {
        if !self.expanded_run_ids.remove(run_id) {
            self.expanded_run_ids.insert(run_id.to_string());
        }
    }

    /// `seed`: display names only; the runs' state comes from events, live or replayed in order.
    pub fn seed(&mut self, seeds: &[TuiWorkflowRunSeed]) {
        self.mirror = seed_workflow_mirror(std::mem::take(&mut self.mirror), seeds);
    }

    /// `replay`: the journal's events in their order, through the same reducer as live ones.
    pub fn replay(&mut self, envelopes: &[WorkflowRunProgressEnvelope]) {
        self.mirror = envelopes.iter().fold(
            std::mem::take(&mut self.mirror),
            apply_workflow_progress_to_mirror,
        );
    }

    /// `knownRunIds`.
    pub fn known_run_ids(&self) -> HashSet<String> {
        let runs = self.mirror.state.runs.iter();
        runs.map(|run| run.run_id.clone()).collect()
    }

    /// `expansion.hasCards`: only then `+` and `-` are not typed into the draft.
    pub fn has_cards(&self) -> bool {
        !self.cards_by_tool_call_id().is_empty()
    }

    /// `expansion.expandAll`: there is no selected card, so the keys act on all of them.
    pub fn expand_all(&mut self) {
        let cards = self.cards_by_tool_call_id();
        let run_ids: Vec<&str> = cards.values().map(|card| card.run_id.as_str()).collect();
        let run_ids_key = run_ids.join(RUN_ID_SEPARATOR);
        self.expanded_run_ids = if run_ids_key.is_empty() {
            BTreeSet::new()
        } else {
            let ids = run_ids_key.split(RUN_ID_SEPARATOR);
            ids.map(str::to_string).collect()
        };
    }

    /// `expansion.collapseAll`.
    pub fn collapse_all(&mut self) {
        self.expanded_run_ids.clear();
    }

    /// The screen goes: a job in flight writes nothing more.
    pub fn stop(&mut self) {
        self.seeding.stop();
    }
}

/// What the seeding job writes to: the shared state and the transcript's setter.
pub struct TuiWorkflowRunsSeedingHost {
    /// `input.copy`.
    pub copy: &'static TuiCopy,
    /// The controller.
    pub runs: Arc<Mutex<TuiWorkflowRuns>>,
    /// `input.setMessages`.
    pub set_messages: Arc<dyn Fn(SetStateAction<Vec<Message>>) + Send + Sync>,
}

impl TuiWorkflowRunsSeedingHost {
    fn runs(&self) -> MutexGuard<'_, TuiWorkflowRuns> {
        self.runs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl WorkflowRunSeedingHost for TuiWorkflowRunsSeedingHost {
    fn copy(&self) -> &'static TuiCopy {
        self.copy
    }
    fn known_run_ids(&self) -> HashSet<String> {
        self.runs().known_run_ids()
    }
    fn replay(&self, envelopes: Vec<WorkflowRunProgressEnvelope>) {
        self.runs().replay(&envelopes);
    }
    fn seed(&self, seeds: Vec<TuiWorkflowRunSeed>) {
        self.runs().seed(&seeds);
    }
    fn set_messages(&self, action: SetStateAction<Vec<Message>>) {
        (self.set_messages)(action);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::app_locale::default_tui_copy;
    use crate::types::tests::tui_options;

    fn started(value: Value) -> WorkflowRunProgressEnvelope {
        serde_json::from_value(value).unwrap()
    }

    /// The state as a row shows it; `sorted` puts seeds and cards in the order of their keys.
    fn shown(step: &Value, runs: &TuiWorkflowRuns) -> Value {
        let state = runs.mirror().state.runs.iter();
        let seeds = runs.mirror().seed_by_run_id.values().map(|seed| {
            let mut out = json!({"runId": seed.run_id});
            if let Some(label) = &seed.label {
                out["label"] = json!(label);
            }
            if let Some(at) = seed.updated_at {
                out["updatedAt"] = json!(zc_json::number::canonical(at));
            }
            out
        });
        let cards = runs.cards_by_tool_call_id();
        let cards = cards
            .iter()
            .map(|(id, card)| json!([id, card.run_id, card.label]));
        json!({
            "step": step,
            "runs": state.map(|run| run.run_id.as_str()).collect::<Vec<_>>(),
            "seeds": seeds.collect::<Vec<_>>(),
            "cards": cards.collect::<Vec<_>>(),
            "expanded": runs.expanded_run_ids(),
            "hasCards": runs.has_cards()
        })
    }

    fn sorted(mut row: Value) -> Value {
        for (list, key) in [("seeds", json!("runId")), ("cards", json!(0))] {
            let of = |one: &Value| match &key {
                Value::String(name) => one[name.as_str()].to_string(),
                _ => one[0].to_string(),
            };
            row[list].as_array_mut().unwrap().sort_by_key(of);
        }
        row
    }

    #[test]
    fn the_controller_follows_the_recorded_scripts() {
        let rows = components_record("workflowRuns");
        assert_eq!(rows.len(), 4);
        for row in rows {
            let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
            let mut options = tui_options();
            if !row["list"].is_null() {
                let (asked, list) = (asked.clone(), row["list"].clone());
                options.list_workflow_runs = Some(Arc::new(move || {
                    asked.lock().unwrap().push(json!("list"));
                    Ok(serde_json::from_value(list.clone()).unwrap())
                }));
            }
            if !row["replay"].is_null() {
                let (asked, replay) = (asked.clone(), row["replay"].clone());
                options.replay_workflow_runs = Some(Arc::new(move |known| {
                    asked.lock().unwrap().push(json!(["replay", known]));
                    let envelopes = replay.as_array().unwrap().iter();
                    Ok(envelopes.map(|one| started(one.clone())).collect())
                }));
            }
            let messages: Vec<Message> =
                vec![serde_json::from_value(json!({"role": "user", "content": "Hi"})).unwrap()];
            let messages = Arc::new(Mutex::new(messages));
            let written = messages.clone();
            let runs = Arc::new(Mutex::new(TuiWorkflowRuns::default()));
            let host = TuiWorkflowRunsSeedingHost {
                copy: default_tui_copy(),
                runs: runs.clone(),
                set_messages: Arc::new(move |action| {
                    let mut messages = written.lock().unwrap();
                    *messages = action.apply(std::mem::take(&mut *messages));
                }),
            };
            let job = runs.lock().unwrap().update(&options);
            if let Some(job) = job {
                job.run(&host);
            }
            for want in row["rows"].as_array().unwrap() {
                let step = want["step"].as_str().unwrap();
                let mut now = runs.lock().unwrap();
                assert!(now.update(&options).is_none(), "the same functions");
                let words: Vec<&str> = step.split(' ').collect();
                match words[0] {
                    "expand" => now.expand_all(),
                    "collapse" => now.collapse_all(),
                    "toggle" => now.toggle_expansion(words[1]),
                    "seed" => now.seed(&[TuiWorkflowRunSeed {
                        run_id: words[1].to_string(),
                        label: Some(words[2].to_string()),
                        updated_at: None,
                    }]),
                    "event" => {
                        let mut event = json!({
                            "runId": words[1], "sequence": 1,
                            "eventType": "run-started", "payload": {}
                        });
                        if let Some(id) = words.get(2) {
                            event["toolCallId"] = json!(id);
                        }
                        now.set_mirror(SetStateAction::Update(Box::new(move |mirror| {
                            apply_workflow_progress_to_mirror(mirror, &started(event))
                        })));
                    }
                    _ => {}
                }
                let found = sorted(shown(&want["step"], &now));
                assert_eq!(found, sorted(want.clone()), "{step}");
            }
            assert_eq!(json!(*asked.lock().unwrap()), row["asked"]);
            assert_eq!(json!(*messages.lock().unwrap()), row["messages"]);
        }
    }
}
