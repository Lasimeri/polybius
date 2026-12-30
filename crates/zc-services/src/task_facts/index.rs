//! Port of `packages/services/src/task-facts/index.ts` (168 lines): brings the host's index of tasks
//! in line with the facts that the command line owns.
//!
//! THROUGH THE STORE THAT IS HANDED IN IT CHANGES ROWS OF A USER'S INDEX OF TASKS, AND THROUGH THE
//! SOURCE THAT IS HANDED IN IT HAS THE AGENT RENAME OR DELETE A SESSION: `mutate` by its caller's
//! word, `reconcile` by the bits of a saved row (1 a deletion, 2 a rename; with both the deletion
//! alone). The file itself writes no statement, starts nothing, opens nothing and joins no path. The
//! title of a task goes to the agent as the text of a rename and into no error.
//!
//! NO DEBUG: [`TaskFacts`].
//!
//! LOCKS AND THREADS. It starts no thread. One mutex holds the refreshes in flight, for a lookup
//! alone. Every write of the store for a task is made in that task's turn
//! ([`KeyTurns`], which holds no mutex while a turn runs and gives it back on a panic). In the turn
//! of a refresh, directly before the write, its generation is asked: an older answer never lands on
//! a newer ingest. `ingest` and `removed` take the generation away at the call, before they wait.
//! THE STORE MUST NOT CALL THIS SERVICE FOR THE SAME TASK FROM INSIDE A WRITE: it would wait for its
//! own turn for ever. `still_current` and `changed`, the caller's functions, run with no turn and no
//! lock held and may call in.
//!
//! RECORDED DEVIATIONS:
//! - `still_current` is asked directly before the turn is asked for. In the original a write of
//!   `reconcile` that has begun can END after the caller's judgement has turned; here it can also
//!   BEGIN after it.
//! - Two threads can announce their changes in another order than they wrote them. A listener that
//!   wants the state reads the store.
//! - An answer that names an existing session which was not asked for is an error of its own that
//!   names the step alone; the original fails there with a TypeError. What was executed before it
//!   stays, as there.
//! - The cancel tokens, which the original has not: asked before each batch, before each call of the
//!   source and until a write has its turn. A write that has begun does not heed them. A TOKEN THAT
//!   FIRES BETWEEN `execute` AND THE MIRROR leaves the agent changed and the index behind, and
//!   `changed` is not called; the next refresh or reconciliation brings the index after.
//!
//! THE PORT'S OWN CHOICES, which no row decides and no test holds. `refresh` asks its token before it
//! takes a generation, so that a call that is cancelled already takes no older refresh's right to
//! write away. A token that fires behind a good answer and before the write has its turn answers
//! `Cancelled`, and that write is not made.
//!
//! Proven by the rows of lanes/t26/task_facts_index_probe.out behind its `meta` row, taken under bun
//! over a store and a source that are doubles; its `listener` rows are not played (the test says
//! why). A FAULT OF THAT PROBE: the summaries of the record carry the phase `idle`, which the
//! protocol does not have; neither the original's `ingest` nor the port's reads the phase.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use zc_json::stringify::quote;
use zc_rt::CancelToken;
use zc_shared::errors::SharedError;
use zc_shared::task_realtime_core::resolve_workspace_key;
use zc_shared::zcode_agent_policy::ZCODE_AGENT_PROVIDER;
use zc_shared::zcode_protocol_v4::sessions_index::{
    SessionLastOutcome, SessionSummary, SessionsIndexExistingSession, SessionsIndexReconcileResult,
    SessionsIndexReconciledSession,
};
use zc_shared::zcode_protocol_v4::snapshot::SessionTitleSource;
use zc_shared::zcode_task_types::{ZCodeWorkspaceTaskListChangedReason, generate_trace_id};
use zc_shared::zcode_task_types_core::{
    TaskRealtimeReason, ZCodeTaskMeta, ZCodeTaskMode, ZCodeTaskPersistStatus,
};

use super::contract::{CliTaskFacts, CliTaskOutcome, TaskFactChange, TaskWorkspace};
pub use super::contract::{
    TaskFactMutation, TaskFactSource, TaskFactStore, TaskFactTarget, TaskFactsContract,
};
use crate::bots::group_queue_card::KeyTurns;

/// How many sessions one question of a reconciliation names.
const BATCH: usize = 256;

/// The bit of a row whose deletion the agent has not been told.
const DELETION_WAITS: u64 = 1;

/// The bit of a row whose title the agent has not been told.
const RENAME_WAITS: u64 = 2;

/// The error of an answer about a session that was not asked for.
const NOT_ASKED_FOR: &str = "Reconciling the tasks: the answer names a session not asked for";

/// Is told of every fact that changed.
pub type TaskFactListener = Box<dyn Fn(&TaskFactChange) + Send + Sync>;

/// The refreshes in flight, by their task; each has a number of its own.
#[derive(Default)]
struct Refreshes {
    last: u64,
    in_flight: HashMap<String, u64>,
}

/// The facts of the tasks. No state of a session is kept, only which refresh may still write.
pub struct TaskFacts {
    store: Arc<dyn TaskFactStore>,
    source: Arc<dyn TaskFactSource>,
    changed: TaskFactListener,
    refreshes: Mutex<Refreshes>,
    turns: KeyTurns,
}

/// Makes the facts of the tasks over a store and a source.
pub fn create_task_facts(
    store: Arc<dyn TaskFactStore>,
    source: Arc<dyn TaskFactSource>,
    changed: TaskFactListener,
) -> TaskFacts {
    TaskFacts {
        store,
        source,
        changed,
        refreshes: Mutex::default(),
        turns: KeyTurns::default(),
    }
}

/// One refresh in flight. It ends when it is dropped, and takes no later one's place away.
struct Generation<'a> {
    facts: &'a TaskFacts,
    key: String,
    number: u64,
}

impl Generation<'_> {
    /// Whether nothing newer has come for the task.
    fn stands(&self) -> bool {
        self.facts.refreshes().in_flight.get(&self.key) == Some(&self.number)
    }
}

impl Drop for Generation<'_> {
    fn drop(&mut self) {
        let mut refreshes = self.facts.refreshes();
        if refreshes.in_flight.get(&self.key) == Some(&self.number) {
            refreshes.in_flight.remove(&self.key);
        }
    }
}

/// What decides whether an answer may still be written.
enum Currency<'a> {
    /// A refresh: its generation. It announces nothing itself.
    Refresh(&'a Generation<'a>),
    /// A reconciliation: its caller's function.
    Caller(&'a (dyn Fn() -> bool + Send + Sync)),
}

impl Currency<'_> {
    /// Asks the caller, with nothing held.
    fn caller_agrees(&self) -> bool {
        match self {
            Currency::Refresh(_) => true,
            Currency::Caller(still_current) => still_current(),
        }
    }

    /// Asks the generation, in the turn of the task.
    fn generation_stands(&self) -> bool {
        match self {
            Currency::Refresh(generation) => generation.stands(),
            Currency::Caller(_) => true,
        }
    }

    fn announces(&self) -> bool {
        matches!(self, Currency::Caller(_))
    }
}

impl TaskFacts {
    fn refreshes(&self) -> MutexGuard<'_, Refreshes> {
        self.refreshes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Begins a refresh; an older one of the same task loses its right to write.
    fn begin(&self, key: String) -> Generation<'_> {
        let mut refreshes = self.refreshes();
        refreshes.last += 1;
        let number = refreshes.last;
        refreshes.in_flight.insert(key.clone(), number);
        drop(refreshes);
        Generation {
            facts: self,
            key,
            number,
        }
    }

    /// Runs a write of the store in the turn of its task.
    fn in_turn<T>(
        &self,
        key: &str,
        cancel: &CancelToken,
        write: impl FnOnce() -> Result<T, SharedError>,
    ) -> Result<T, SharedError> {
        let turn = self.turns.take(key);
        turn.wait(cancel)?;
        write()
    }

    /// Writes what the source answered, for as long as `currency` allows it.
    fn mirror(
        &self,
        workspace: &TaskWorkspace,
        result: &SessionsIndexReconcileResult,
        currency: &Currency<'_>,
        cancel: &CancelToken,
    ) -> Result<(), SharedError> {
        for answered in &result.sessions {
            if !currency.caller_agrees() {
                return Ok(());
            }
            let task = task_of(workspace, session_id(answered));
            let key = key_of(&task);
            let Some(fact) = existing(answered) else {
                let marked = self.in_turn(&key, cancel, || {
                    if !currency.generation_stands() {
                        return Ok(None);
                    }
                    self.store.mark_cli_orphan(&task).map(Some)
                })?;
                if marked.is_none() {
                    return Ok(());
                }
                continue;
            };
            let before = if currency.announces() {
                self.store.get_task_meta(&task)?
            } else {
                None
            };
            if !currency.caller_agrees() {
                return Ok(());
            }
            let facts = facts_of(&task, fact);
            let written = self.in_turn(&key, cancel, || {
                if !currency.generation_stands() {
                    return Ok(None);
                }
                self.store.apply_cli_facts(&facts).map(Some)
            })?;
            let Some(meta) = written else {
                return Ok(());
            };
            if currency.announces()
                && currency.caller_agrees()
                && (fact.deleted || before.is_none_or(|before| differs(&before, &meta)))
            {
                (self.changed)(&TaskFactChange {
                    target: task,
                    meta: Some(meta),
                    reason: reason(fact.deleted),
                });
            }
        }
        Ok(())
    }
}

impl TaskFactsContract for TaskFacts {
    fn ingest(
        &self,
        target: &TaskWorkspace,
        summary: &SessionSummary,
    ) -> Result<ZCodeTaskMeta, SharedError> {
        let task = task_of(target, &summary.session_id);
        let key = key_of(&task);
        self.refreshes().in_flight.remove(&key);
        let last_outcome = summary.last_outcome.as_ref().map(outcome);
        let mut meta = meta_of(
            &task,
            &summary.title,
            summary.created_at,
            summary.last_activity_at,
        );
        meta.forked_from_task_id = summary
            .parent_session_id
            .clone()
            .filter(|parent| !parent.is_empty());
        meta.status = last_outcome.map(|outcome| match outcome {
            CliTaskOutcome::Error => ZCodeTaskPersistStatus::Error,
            CliTaskOutcome::Completed | CliTaskOutcome::Interrupted => {
                ZCodeTaskPersistStatus::Completed
            }
        });
        let facts = CliTaskFacts {
            meta,
            title_source: summary.title_source.as_ref().map(title_source),
            last_outcome,
            deleted: None,
        };
        self.in_turn(&key, &CancelToken::new(), || {
            self.store.apply_cli_facts(&facts)
        })
    }

    fn removed(&self, target: &TaskFactTarget) -> Result<(), SharedError> {
        let key = key_of(target);
        self.refreshes().in_flight.remove(&key);
        self.in_turn(&key, &CancelToken::new(), || {
            self.store.apply_cli_deletion(target)
        })?;
        (self.changed)(&TaskFactChange {
            target: target.clone(),
            meta: None,
            reason: reason(true),
        });
        Ok(())
    }

    fn refresh(
        &self,
        target: &TaskFactTarget,
        cancel: &CancelToken,
    ) -> Result<Option<ZCodeTaskMeta>, SharedError> {
        cancel.check()?;
        let generation = self.begin(key_of(target));
        let ids = std::slice::from_ref(&target.task_id);
        let result = self.source.reconcile(&target.workspace, ids, cancel)?;
        let currency = Currency::Refresh(&generation);
        self.mirror(&target.workspace, &result, &currency, cancel)?;
        self.store.get_task_meta(target)
    }

    fn mutate(
        &self,
        target: &TaskFactTarget,
        intent: &TaskFactMutation,
        cancel: &CancelToken,
    ) -> Result<Option<ZCodeTaskMeta>, SharedError> {
        cancel.check()?;
        self.source.execute(target, intent, cancel)?;
        let meta = self.refresh(target, cancel)?;
        (self.changed)(&TaskFactChange {
            target: target.clone(),
            meta: meta.clone(),
            reason: reason(matches!(intent, TaskFactMutation::Delete)),
        });
        Ok(meta)
    }

    fn reconcile(
        &self,
        target: &TaskWorkspace,
        present_session_ids: &HashSet<String>,
        still_current: &(dyn Fn() -> bool + Send + Sync),
        cancel: &CancelToken,
    ) -> Result<(), SharedError> {
        let mut rows = self.store.list_reconciliation_rows(target)?;
        rows.retain(|row| {
            !present_session_ids.contains(&row.meta.task_id)
                || row.handoff_pending & (DELETION_WAITS | RENAME_WAITS) != 0
        });
        for batch in rows.chunks(BATCH) {
            if !still_current() {
                return Ok(());
            }
            cancel.check()?;
            let ids: Vec<String> = batch.iter().map(|row| row.meta.task_id.clone()).collect();
            let mut result = self.source.reconcile(target, &ids, cancel)?;
            if !still_current() {
                return Ok(());
            }
            let mut told = Vec::new();
            for answered in &result.sessions {
                if !still_current() {
                    return Ok(());
                }
                if existing(answered).is_none_or(|fact| fact.deleted) {
                    continue;
                }
                let id = session_id(answered);
                let row = batch
                    .iter()
                    .find(|row| row.meta.task_id == id)
                    .ok_or_else(|| SharedError::message(NOT_ASKED_FOR))?;
                let intent = if row.handoff_pending & DELETION_WAITS != 0 {
                    TaskFactMutation::Delete
                } else if row.handoff_pending & RENAME_WAITS != 0 {
                    TaskFactMutation::Rename {
                        title: row.meta.title.clone(),
                    }
                } else {
                    continue;
                };
                cancel.check()?;
                self.source.execute(&task_of(target, id), &intent, cancel)?;
                told.push(id.to_owned());
            }
            if !told.is_empty() && still_current() {
                cancel.check()?;
                let confirmed = self.source.reconcile(target, &told, cancel)?;
                result
                    .sessions
                    .retain(|answered| !told.iter().any(|id| id == session_id(answered)));
                result.sessions.extend(confirmed.sessions);
            }
            self.mirror(target, &result, &Currency::Caller(still_current), cancel)?;
        }
        Ok(())
    }
}

fn task_of(workspace: &TaskWorkspace, task_id: &str) -> TaskFactTarget {
    TaskFactTarget {
        workspace: workspace.clone(),
        task_id: task_id.to_owned(),
    }
}

/// The key of a task: its workspace's and its id, in a form in which no two run together.
fn key_of(task: &TaskFactTarget) -> String {
    let workspace = resolve_workspace_key(
        &task.workspace.workspace_path,
        task.workspace.workspace_identity.as_deref(),
    );
    format!("[{},{}]", quote(&workspace), quote(&task.task_id))
}

fn session_id(answered: &SessionsIndexReconciledSession) -> &str {
    match answered {
        SessionsIndexReconciledSession::Existing(fact) => &fact.session_id,
        SessionsIndexReconciledSession::Missing(fact) => &fact.session_id,
    }
}

/// The facts of a session that exists.
fn existing(answered: &SessionsIndexReconciledSession) -> Option<&SessionsIndexExistingSession> {
    match answered {
        SessionsIndexReconciledSession::Existing(fact) => fact.exists.then_some(fact),
        SessionsIndexReconciledSession::Missing(_) => None,
    }
}

fn outcome(outcome: &SessionLastOutcome) -> CliTaskOutcome {
    match outcome {
        SessionLastOutcome::Completed => CliTaskOutcome::Completed,
        SessionLastOutcome::Error => CliTaskOutcome::Error,
        SessionLastOutcome::Interrupted => CliTaskOutcome::Interrupted,
    }
}

fn title_source(source: &SessionTitleSource) -> String {
    match source {
        SessionTitleSource::Default => "default",
        SessionTitleSource::Generated => "generated",
        SessionTitleSource::Custom => "custom",
    }
    .to_owned()
}

fn reason(deleted: bool) -> ZCodeWorkspaceTaskListChangedReason {
    ZCodeWorkspaceTaskListChangedReason::Realtime(if deleted {
        TaskRealtimeReason::TaskDeleted
    } else {
        TaskRealtimeReason::TaskTitleChanged
    })
}

/// Whether the list of tasks shows a difference.
fn differs(before: &ZCodeTaskMeta, meta: &ZCodeTaskMeta) -> bool {
    before.title != meta.title
        || before.updated_at != meta.updated_at
        || before.status != meta.status
}

fn facts_of(task: &TaskFactTarget, fact: &SessionsIndexExistingSession) -> CliTaskFacts {
    CliTaskFacts {
        meta: meta_of(task, &fact.title, fact.created_at, fact.updated_at),
        title_source: Some(title_source(&fact.title_source)),
        last_outcome: fact.last_outcome.as_ref().map(outcome),
        deleted: Some(fact.deleted),
    }
}

/// A task with what the command line knows of it, and nothing of what the host adds.
fn meta_of(task: &TaskFactTarget, title: &str, created_at: i64, updated_at: i64) -> ZCodeTaskMeta {
    ZCodeTaskMeta {
        task_id: task.task_id.clone(),
        trace_id: generate_trace_id(&task.task_id),
        title: title.to_owned(),
        title_overridden: None,
        workspace_path: task.workspace.workspace_path.clone(),
        workspace_identity: task.workspace.workspace_identity.clone(),
        source_server_id: None,
        server_display_name: None,
        workspace_purpose: None,
        created_at,
        updated_at,
        mode: ZCodeTaskMode::Default,
        model: None,
        thought_level: None,
        runtime_epoch: None,
        provider: Some(ZCODE_AGENT_PROVIDER),
        migration_source: None,
        cron_automation_id: None,
        off_peak_task_id: None,
        forked_from_task_id: None,
        unread_at: None,
        status: None,
        pending_interaction: None,
        last_error: None,
        repair_state: None,
        change_summary: None,
        target: zc_json::Maybe::Absent,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Condvar, OnceLock, Weak};
    use std::time::Duration;

    use serde_json::{Map, Value, json};

    use super::super::contract::TaskReconciliationRow;
    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/task_facts_index_probe.out");

    /// The limit of every wait of these tests.
    const LIMIT: Duration = Duration::from_secs(5);

    /// Opened once; whoever waits longer than the limit fails.
    #[derive(Default)]
    struct Latch(Mutex<bool>, Condvar);

    impl Latch {
        fn open(&self) {
            *self.0.lock().unwrap() = true;
            self.1.notify_all();
        }

        fn wait(&self) {
            let open = self.0.lock().unwrap();
            let (open, _) = self
                .1
                .wait_timeout_while(open, LIMIT, |open| !*open)
                .unwrap();
            assert!(*open, "a latch stayed shut");
        }
    }

    type Hook = Box<dyn Fn(&Case, &str, u64) + Send + Sync>;

    /// The store, the source and the listener of one case, as the probe has them.
    struct Case {
        given: Value,
        /// Runs behind the note of every call, with nothing of the case locked.
        hook: Hook,
        calls: Mutex<Vec<Value>>,
        counts: Mutex<HashMap<String, u64>>,
        stored: Mutex<Vec<(String, Value)>>,
        pending: HashMap<String, u64>,
        unread: HashSet<String>,
        answers: Mutex<VecDeque<Value>>,
        ends: Mutex<Vec<Value>>,
        port: OnceLock<Weak<TaskFacts>>,
    }

    fn is_uuid(text: &str) -> bool {
        text.len() == 36
            && text.char_indices().all(|(at, sign)| match at {
                8 | 13 | 18 | 23 => sign == '-',
                14 => sign == '4',
                19 => "89ab".contains(sign),
                _ => sign.is_ascii_digit() || ('a'..='f').contains(&sign),
            })
    }

    /// A task as a row holds it: a trace id by its form.
    fn shown(mut meta: Value) -> Value {
        if meta["traceId"].as_str().is_some_and(is_uuid) {
            meta["traceId"] = json!("UUID");
        }
        meta
    }

    fn workspace_json(workspace: &TaskWorkspace) -> Value {
        let mut value = json!({ "workspacePath": workspace.workspace_path });
        if let Some(identity) = &workspace.workspace_identity {
            value["workspaceIdentity"] = json!(identity);
        }
        value
    }

    fn task_json(task: &TaskFactTarget) -> Value {
        let mut value = workspace_json(&task.workspace);
        value["taskId"] = json!(task.task_id);
        value
    }

    fn workspace_from(value: &Value) -> TaskWorkspace {
        TaskWorkspace {
            workspace_path: value["workspacePath"].as_str().unwrap().to_owned(),
            workspace_identity: value["workspaceIdentity"].as_str().map(str::to_owned),
        }
    }

    fn task_from(value: &Value) -> TaskFactTarget {
        task_of(&workspace_from(value), value["taskId"].as_str().unwrap())
    }

    fn list(value: &Value) -> &[Value] {
        value.as_array().map_or(&[], Vec::as_slice)
    }

    impl Case {
        fn new(given: &Value, hook: Hook) -> (Arc<Case>, Arc<TaskFacts>) {
            let known: Vec<Value> = match given["many"].as_u64() {
                Some(many) => (0..many)
                    .map(|index| json!({ "taskId": format!("s{index}") }))
                    .collect(),
                None => list(&given["stored"]).to_vec(),
            };
            let mut stored = Vec::new();
            let mut pending = HashMap::new();
            let mut unread = HashSet::new();
            for row in known {
                let id = row["taskId"].as_str().unwrap().to_owned();
                let mut meta = json!({
                    "traceId": "trace", "title": "Old", "workspacePath": "/repo", "createdAt": 1,
                    "updatedAt": 2, "mode": "default", "provider": "glm",
                });
                for (name, value) in row.as_object().unwrap() {
                    match name.as_str() {
                        "handoffPending" => {
                            pending.insert(id.clone(), value.as_u64().unwrap());
                        }
                        "unread" => {
                            unread.insert(id.clone());
                        }
                        _ => meta[name] = value.clone(),
                    }
                }
                stored.push((id, meta));
            }
            let case = Arc::new(Case {
                given: given.clone(),
                hook,
                calls: Mutex::default(),
                counts: Mutex::default(),
                stored: Mutex::new(stored),
                pending,
                unread,
                answers: Mutex::new(list(&given["answers"]).iter().cloned().collect()),
                ends: Mutex::default(),
                port: OnceLock::new(),
            });
            let heard = case.clone();
            let facts = Arc::new(create_task_facts(
                case.clone(),
                case.clone(),
                Box::new(move |change| {
                    let mut more = json!({
                        "target": task_json(&change.target), "reason": change.reason,
                    });
                    if let Some(meta) = &change.meta {
                        more["meta"] = shown(json!(meta));
                    }
                    heard.note("changed", more).unwrap();
                }),
            ));
            assert!(case.port.set(Arc::downgrade(&facts)).is_ok());
            (case, facts)
        }

        fn count(&self, name: &str) -> u64 {
            let mut counts = self.counts.lock().unwrap();
            let count = counts.entry(name.to_owned()).or_default();
            *count += 1;
            *count
        }

        /// Counts a call, notes it, and does what the case hangs on it.
        fn note(&self, name: &str, more: Value) -> Result<(), SharedError> {
            let call = self.count(name);
            let mut noted = json!({ "call": name });
            for (member, value) in more.as_object().unwrap() {
                noted[member] = value.clone();
            }
            self.calls.lock().unwrap().push(noted);
            (self.hook)(self, name, call);
            let hung = &self.given["on"][format!("{name}#{call}")];
            for op in list(&hung["ops"]) {
                self.run(op);
            }
            if hung["fail"] == json!(true) {
                return Err(SharedError::message("refused"));
            }
            Ok(())
        }

        fn play(&self, op: &Value, cancel: &CancelToken) -> Result<Value, SharedError> {
            let facts = self.port.get().unwrap().upgrade().unwrap();
            let target = &op["target"];
            let answer =
                |meta: Option<ZCodeTaskMeta>| meta.map_or(Value::Null, |m| shown(json!(m)));
            match op["do"].as_str().unwrap() {
                "ingest" => {
                    // The probe wrote `idle` for the phase, which the protocol does not have. The
                    // original's `ingest` does not read the phase, nor does the port's.
                    let mut summary = op["summary"].clone();
                    if summary["phase"] == json!("idle") {
                        summary["phase"] = json!("draft");
                    }
                    let summary = serde_json::from_value(summary).unwrap();
                    let meta = facts.ingest(&workspace_from(target), &summary)?;
                    Ok(answer(Some(meta)))
                }
                "removed" => facts.removed(&task_from(target)).map(|()| Value::Null),
                "refresh" => facts.refresh(&task_from(target), cancel).map(answer),
                "mutate" => {
                    let intent = match op["intent"]["title"].as_str() {
                        Some(title) => TaskFactMutation::Rename {
                            title: title.to_owned(),
                        },
                        None => TaskFactMutation::Delete,
                    };
                    let meta = facts.mutate(&task_from(target), &intent, cancel)?;
                    Ok(answer(meta))
                }
                "reconcile" => {
                    let present = list(&op["present"])
                        .iter()
                        .map(|id| id.as_str().unwrap().to_owned())
                        .collect();
                    let still_current = || {
                        let limit = self.given["currentFor"].as_u64();
                        let current = self.count("stillCurrent") <= limit.unwrap_or(u64::MAX);
                        let noted = json!({ "call": "stillCurrent", "answer": current });
                        self.calls.lock().unwrap().push(noted);
                        current
                    };
                    facts
                        .reconcile(&workspace_from(target), &present, &still_current, cancel)
                        .map(|()| Value::Null)
                }
                _ => panic!("a case names no operation"),
            }
        }

        fn run(&self, op: &Value) {
            let end = match self.play(op, &CancelToken::new()) {
                Ok(value) => json!({ "op": op["do"], "value": value }),
                Err(error) => {
                    let kind = match error.to_string().as_str() {
                        "refused" => "the double's",
                        NOT_ASKED_FOR => "TypeError",
                        _ => "another",
                    };
                    json!({ "op": op["do"], "error": kind })
                }
            };
            self.ends.lock().unwrap().push(end);
        }

        /// What differs from the row, by the names of its members.
        fn differences(&self, row: &Value) -> Vec<String> {
            let pairs = [("calls", &self.calls), ("ends", &self.ends)];
            pairs
                .iter()
                .filter(|(member, own)| json!(*own.lock().unwrap()) != row[*member])
                .map(|(member, _)| format!("{}/{}: {member}", row["kind"], row["name"]))
                .collect()
        }

        /// The names of the calls so far.
        fn called(&self) -> Vec<String> {
            let calls = self.calls.lock().unwrap();
            calls
                .iter()
                .map(|call| call["call"].as_str().unwrap().to_owned())
                .collect()
        }
    }

    impl TaskFactStore for Case {
        fn apply_cli_facts(&self, facts: &CliTaskFacts) -> Result<ZCodeTaskMeta, SharedError> {
            let outcome = facts.last_outcome.map(|outcome| match outcome {
                CliTaskOutcome::Completed => "completed",
                CliTaskOutcome::Interrupted => "interrupted",
                CliTaskOutcome::Error => "error",
            });
            let mut noted = Map::new();
            noted.insert("meta".to_owned(), shown(json!(facts.meta)));
            for (name, value) in [
                ("titleSource", json!(facts.title_source)),
                ("lastOutcome", json!(outcome)),
                ("deleted", json!(facts.deleted)),
            ] {
                if !value.is_null() {
                    noted.insert(name.to_owned(), value);
                }
            }
            self.note("applyCliFacts", json!({ "facts": noted }))?;
            let id = &facts.meta.task_id;
            let mut stored = self.stored.lock().unwrap();
            let place = stored.iter().position(|(known, _)| known == id);
            let mut meta = place.map_or_else(|| json!({}), |at| stored[at].1.clone());
            // The original names the identity in every task, also where it is undefined: that takes
            // a stored one away in the probe's store.
            for name in ["status", "workspaceIdentity"] {
                meta.as_object_mut().unwrap().remove(name);
            }
            for (name, value) in json!(facts.meta).as_object().unwrap() {
                meta[name] = value.clone();
            }
            if let Some(outcome) = outcome {
                let error = outcome == "error";
                meta["status"] = json!(if error { "error" } else { "completed" });
            }
            match (facts.deleted == Some(true), place) {
                (true, Some(at)) => drop(stored.remove(at)),
                (true, None) => {}
                (false, Some(at)) => stored[at].1 = meta.clone(),
                (false, None) => stored.push((id.clone(), meta.clone())),
            }
            Ok(serde_json::from_value(meta).unwrap())
        }

        fn apply_cli_deletion(&self, target: &TaskFactTarget) -> Result<(), SharedError> {
            self.note("applyCliDeletion", json!({ "target": task_json(target) }))?;
            let mut stored = self.stored.lock().unwrap();
            stored.retain(|(id, _)| *id != target.task_id);
            Ok(())
        }

        fn mark_cli_orphan(&self, target: &TaskFactTarget) -> Result<(), SharedError> {
            self.note("markCliOrphan", json!({ "target": task_json(target) }))
        }

        fn list_reconciliation_rows(
            &self,
            target: &TaskWorkspace,
        ) -> Result<Vec<TaskReconciliationRow>, SharedError> {
            let more = json!({ "target": workspace_json(target) });
            self.note("listReconciliationRows", more)?;
            let stored = self.stored.lock().unwrap();
            Ok(stored
                .iter()
                .map(|(id, meta)| TaskReconciliationRow {
                    meta: serde_json::from_value(meta.clone()).unwrap(),
                    handoff_pending: self.pending.get(id).copied().unwrap_or_default(),
                })
                .collect())
        }

        fn get_task_meta(
            &self,
            target: &TaskFactTarget,
        ) -> Result<Option<ZCodeTaskMeta>, SharedError> {
            self.note("getTaskMeta", json!({ "target": task_json(target) }))?;
            if self.unread.contains(&target.task_id) {
                return Ok(None);
            }
            let stored = self.stored.lock().unwrap();
            Ok(stored
                .iter()
                .find(|(id, _)| *id == target.task_id)
                .map(|(_, meta)| serde_json::from_value(meta.clone()).unwrap()))
        }
    }

    impl TaskFactSource for Case {
        fn reconcile(
            &self,
            target: &TaskWorkspace,
            session_ids: &[String],
            _cancel: &CancelToken,
        ) -> Result<SessionsIndexReconcileResult, SharedError> {
            let mut more = json!({ "target": workspace_json(target) });
            if session_ids.len() <= 4 {
                more["ids"] = json!(session_ids);
            } else {
                more["first"] = json!(session_ids.first());
                more["last"] = json!(session_ids.last());
                more["count"] = json!(session_ids.len());
            }
            let answer = self.answers.lock().unwrap().pop_front();
            self.note("reconcile", more)?;
            Ok(serde_json::from_value(answer.expect("an answer is left")).unwrap())
        }

        fn execute(
            &self,
            target: &TaskFactTarget,
            intent: &TaskFactMutation,
            _cancel: &CancelToken,
        ) -> Result<(), SharedError> {
            let intent = match intent {
                TaskFactMutation::Rename { title } => json!({ "type": "rename", "title": title }),
                TaskFactMutation::Delete => json!({ "type": "delete" }),
            };
            let more = json!({ "target": task_json(target), "intent": intent });
            self.note("execute", more)
        }
    }

    /// The rows of these kinds.
    fn rows(kinds: &[&str]) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| kinds.contains(&row["kind"].as_str().unwrap()))
            .collect()
    }

    /// Every row but those of two kinds and `meta`. The 2 `overlap` rows have the next test. NOT
    /// PLAYED, 3 rows of the kind `listener`, because the original's listener throws an error that
    /// its caller gets, and the port's answers nothing and can only panic:
    /// - `fails-in-removed`: `a_listener_that_panics_leaves_nothing_held`, its case `removed`.
    /// - `fails-in-mutate`: the same test, its case `mutate`.
    /// - `fails-in-reconcile`: the same test, its case `reconcile`.
    #[test]
    fn every_case_plays_as_in_the_original() {
        let rows = rows(&["ingest", "removed", "refresh", "mutate", "reconcile"]);
        assert_eq!(rows.len(), 100);
        let mut failures = Vec::new();
        for row in &rows {
            let (case, _facts) = Case::new(&row["given"], Box::new(|_, _, _| {}));
            for op in list(&row["given"]["ops"]) {
                case.run(op);
            }
            failures.extend(case.differences(row));
        }
        assert!(failures.is_empty(), "{}: {failures:?}", failures.len());
    }

    #[test]
    fn of_two_refreshes_in_flight_the_newer_alone_writes() {
        let rows = rows(&["overlap"]);
        assert_eq!(rows.len(), 2);
        let mut failures = Vec::new();
        for row in &rows {
            let gates: Arc<[(Latch, Latch); 2]> = Arc::default();
            let at = gates.clone();
            let hook: Hook = Box::new(move |_, name, call| {
                if name == "reconcile" {
                    let (reached, open) = &at[call as usize - 1];
                    reached.open();
                    open.wait();
                }
            });
            let (case, _facts) = Case::new(&row["given"], hook);
            std::thread::scope(|scope| {
                let mut flights = Vec::new();
                for (op, (reached, _)) in list(&row["given"]["ops"]).iter().zip(gates.iter()) {
                    let case = &case;
                    flights.push(Some(scope.spawn(move || case.run(op))));
                    reached.wait();
                }
                for index in list(&row["given"]["release"]) {
                    let index = index.as_u64().unwrap() as usize;
                    gates[index].1.open();
                    flights[index].take().unwrap().join().unwrap();
                }
            });
            failures.extend(case.differences(row));
        }
        assert!(failures.is_empty(), "{failures:?}");
    }

    #[test]
    fn a_token_behind_the_execute_leaves_the_index_for_the_next_refresh() {
        let token = CancelToken::new();
        let fired = token.clone();
        let given = json!({
            "stored": [{ "taskId": "a" }],
            "answers": [{ "sessions": [{
                "sessionId": "a", "exists": true, "deleted": false, "title": "Late",
                "titleSource": "custom", "createdAt": 1, "updatedAt": 5,
            }] }],
        });
        let hook: Hook = Box::new(move |_, name, _| {
            if name == "execute" {
                fired.cancel(zc_rt::CancelReason::User);
            }
        });
        let (case, _facts) = Case::new(&given, hook);
        let target = json!({ "workspacePath": "/repo", "taskId": "a" });
        let rename = json!({ "type": "rename", "title": "Late" });
        let mutate = json!({ "do": "mutate", "target": target, "intent": rename });
        let end = case.play(&mutate, &token);
        assert!(end.is_err_and(|error| error.is_cancelled()));
        assert_eq!(case.called(), ["execute"]);
        // A fired token begins no batch either.
        let whole = json!({ "do": "reconcile", "target": target });
        assert!(
            case.play(&whole, &token)
                .is_err_and(|error| error.is_cancelled())
        );
        assert_eq!(
            case.called(),
            ["execute", "listReconciliationRows", "stillCurrent"]
        );
        let refresh = json!({ "do": "refresh", "target": target });
        let meta = case.play(&refresh, &CancelToken::new()).unwrap();
        assert!(meta["title"] == json!("Late"), "the index is behind");
    }

    /// One known task and answers that find it changed.
    fn one_task(answers: usize) -> Value {
        let session = json!({
            "sessionId": "a", "exists": true, "deleted": false, "title": "Late",
            "titleSource": "custom", "createdAt": 1, "updatedAt": 5,
        });
        let answer = json!({ "sessions": [session] });
        json!({ "stored": [{ "taskId": "a" }], "answers": vec![answer; answers] })
    }

    fn op(name: &str) -> Value {
        json!({
            "do": name, "target": { "workspacePath": "/repo", "taskId": "a" },
            "intent": { "type": "rename", "title": "Late" },
            "summary": {
                "sessionId": "a", "workspaceId": "/repo", "title": "Streamed", "createdAt": 1,
                "lastActivityAt": 9, "phase": "draft", "sessionEnded": false,
                "hasBackgroundWork": false,
            },
        })
    }

    /// Runs `work` on a thread of its own; whether it came back within the limit.
    fn comes_back(work: impl FnOnce() + Send + 'static) -> bool {
        let done = Arc::new(Latch::default());
        let ended = done.clone();
        std::thread::spawn(move || {
            work();
            ended.open();
        });
        let open = done.0.lock().unwrap();
        *done
            .1
            .wait_timeout_while(open, LIMIT, |open| !*open)
            .unwrap()
            .0
    }

    #[test]
    fn a_refresh_that_waits_for_its_turn_yields_to_an_ingest() {
        let (case, facts) = Case::new(&one_task(1), Box::new(|_, _, _| {}));
        let key = key_of(&task_from(&op("refresh")["target"]));
        let stand = |count: usize| {
            let started = std::time::Instant::now();
            while facts.turns.standing(&key) != count {
                assert!(started.elapsed() < LIMIT, "the line never held {count}");
                std::thread::yield_now();
            }
        };
        let held = facts.turns.take(&key);
        std::thread::scope(|scope| {
            scope.spawn(|| case.run(&op("refresh")));
            stand(2);
            scope.spawn(|| case.run(&op("ingest")));
            stand(3);
            drop(held);
        });
        let calls = case.calls.lock().unwrap();
        let written: Vec<&Value> = calls
            .iter()
            .filter(|call| call["call"] == json!("applyCliFacts"))
            .map(|call| &call["facts"]["meta"]["title"])
            .collect();
        assert_eq!(written.len(), 1, "the older answer was written too");
        assert!(*written[0] == json!("Streamed"));
    }

    #[test]
    fn still_current_may_ingest_the_same_task() {
        let (case, facts) = Case::new(&one_task(1), Box::new(|_, _, _| {}));
        let kept = case.clone();
        let back = comes_back(move || {
            let workspace = workspace_from(&op("reconcile")["target"]);
            let summary: SessionSummary =
                serde_json::from_value(op("ingest")["summary"].clone()).unwrap();
            let still_current = || facts.ingest(&workspace, &summary).is_ok();
            let present = HashSet::new();
            let end = facts.reconcile(&workspace, &present, &still_current, &CancelToken::new());
            assert!(end.is_ok());
        });
        assert!(back, "still_current waits inside a turn");
        assert!(kept.called().iter().any(|call| call == "changed"));
    }

    #[test]
    fn a_listener_that_panics_leaves_nothing_held() {
        for (name, answers) in [("removed", 0), ("mutate", 1), ("reconcile", 1)] {
            let hook: Hook = Box::new(|_, name, _| assert!(name != "changed", "the listener's"));
            let (case, facts) = Case::new(&one_task(answers), hook);
            let work = std::panic::AssertUnwindSafe(|| case.run(&op(name)));
            assert!(std::panic::catch_unwind(work).is_err(), "{name}");
            assert_eq!(case.called().last().unwrap(), "changed", "{name}");
            let next = case.clone();
            let back = comes_back(move || next.run(&op("ingest")));
            assert!(back, "{name}: the turn is still held");
            assert!(case.ends.lock().unwrap()[0]["value"].is_object(), "{name}");
            assert!(facts.refreshes().in_flight.is_empty(), "{name}");
        }
    }
}
