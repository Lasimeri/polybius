//! Port of `apps/zcode-cli/packages/core/src/workflow/scheduler.ts` (216 lines).
//!
//! Concurrency. The original keeps its active nodes as promises and `Promise.race`s them. Here
//! the run owns one `zc_rt` mailbox; every dispatched node's `runner.run` works on its own
//! `zc_rt::registry` thread (`run_workflow_node`) and posts its child-session callback and its
//! result into that mailbox. The snapshot has one owner, the thread that calls
//! [`WorkflowGraphScheduler::run`]: it runs each node's start section before it dispatches the
//! next (`await promise.started`), and it runs a node's session link and completion or failure
//! section when it takes the node's message. `Promise.race(active.values())` is "take messages
//! until one node settles"; `Promise.all` is "until every active node has settled". The
//! original's completion sections run as soon as a runner resolves, in microtask order; here
//! they run when the scheduler waits in the race, which is the same order whenever a runner
//! settles while the scheduler is waiting (every scripted run of the probe).
//!
//! `throwIfAborted` throws the signal's reason (`RuntimeError::Cancelled`), as in
//! `collection_planner.rs`.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::workflow::index::{WorkflowEventType, WorkflowRunSnapshot};
use zc_rt::CancelToken;

use super::collection_planner::check_collection_planners;
use super::collection_runtime::WorkflowCollectionPlannerRuntime;
use super::events::{EmitEventOptions, WorkflowSchedulerEventLog};
use super::graph::{
    are_executable_nodes_complete, blocked_executable_nodes, ordered_ready_executable_nodes,
    ready_executable_nodes,
};
use super::node_runner::{WorkflowNodeRunnerRuntime, run_workflow_node};
use super::types::{
    NodeRunOutcome, WorkflowGraphSchedulerDeps, WorkflowGraphSchedulerPlannerRunner,
    WorkflowGraphSchedulerRunOptions, WorkflowGraphSchedulerRunReason,
    WorkflowGraphSchedulerRunResult, WorkflowGraphSchedulerRunStatus, WorkflowGraphSchedulerRunner,
    WorkflowGraphSchedulerSnapshotAccess, WorkflowSchedulerNodeMessage,
    WorkflowSchedulerNodePromise, WriteArtifactFn, WriteSnapshotFn,
};
use crate::runtime::types::RuntimeError;
use crate::workflow::lifecycle::{
    ReconcileWorkflowSnapshotForResumeOptions, reconcile_workflow_snapshot_for_resume,
};

pub use super::types::{
    WorkflowGraphSchedulerActivityInput, WorkflowGraphSchedulerActivityResult,
    WorkflowGraphSchedulerChildSessionStartedEvent, WorkflowGraphSchedulerPlannerInput,
    WorkflowGraphSchedulerPlannerRunResult,
};
pub use zc_contracts::workflow::index::{
    WorkflowSchedulerDerivedNode, WorkflowSchedulerState, derive_workflow_run_scheduler_state,
    derive_workflow_scheduler_state,
};

/// The scheduler's `let snapshot`, read and replaced through `getSnapshot` / `setSnapshot`.
struct SnapshotCell(RefCell<WorkflowRunSnapshot>);

impl WorkflowGraphSchedulerSnapshotAccess for SnapshotCell {
    fn get_snapshot(&self) -> WorkflowRunSnapshot {
        self.0.borrow().clone()
    }

    fn set_snapshot(&self, snapshot: WorkflowRunSnapshot) -> WorkflowRunSnapshot {
        *self.0.borrow_mut() = snapshot.clone();
        snapshot
    }
}

pub struct WorkflowGraphScheduler {
    create_activity_id: Arc<dyn Fn() -> String + Send + Sync>,
    event_log: WorkflowSchedulerEventLog,
    planner_runner: Option<Arc<dyn WorkflowGraphSchedulerPlannerRunner>>,
    runner: Arc<dyn WorkflowGraphSchedulerRunner>,
    write_artifact: WriteArtifactFn,
    write_snapshot: WriteSnapshotFn,
}

/// The run's active nodes (`Map<string, WorkflowSchedulerNodePromise>`, insertion order) and the
/// mailbox their threads post into.
struct ActiveNodes {
    nodes: Vec<WorkflowSchedulerNodePromise>,
    sender: zc_rt::Sender<WorkflowSchedulerNodeMessage>,
    mailbox: zc_rt::Mailbox<WorkflowSchedulerNodeMessage>,
}

impl ActiveNodes {
    fn has(&self, node_id: &str) -> bool {
        self.nodes.iter().any(|promise| promise.node_id == node_id)
    }

    /// Takes messages until one node settles and returns its outcome (the node is removed).
    fn next_settled(
        &mut self,
        cell: &SnapshotCell,
        options: &WorkflowGraphSchedulerRunOptions,
        runtime: &WorkflowNodeRunnerRuntime,
    ) -> Result<NodeRunOutcome, RuntimeError> {
        loop {
            // The race itself watches no signal, as `Promise.race` does: a cancelled runner
            // settles by rejecting.
            let message = self
                .mailbox
                .recv(&CancelToken::new())
                .map_err(|error| RuntimeError::new(error.to_string()))?;
            match message {
                WorkflowSchedulerNodeMessage::ChildSessionStarted {
                    node_id,
                    event,
                    reply,
                } => {
                    let result = match self.nodes.iter().find(|p| p.node_id == node_id) {
                        Some(promise) => {
                            promise.child_session_started(cell, &event, options, runtime)
                        }
                        None => Ok(()),
                    };
                    drop(reply.send(result));
                }
                WorkflowSchedulerNodeMessage::Settled { node_id, result } => {
                    let Some(index) = self.nodes.iter().position(|p| p.node_id == node_id) else {
                        continue;
                    };
                    let promise = self.nodes.remove(index);
                    return promise.settle(cell, result, options, runtime);
                }
            }
        }
    }
}

impl WorkflowGraphScheduler {
    pub fn new(deps: &WorkflowGraphSchedulerDeps) -> Self {
        Self {
            create_activity_id: deps.create_activity_id.clone(),
            event_log: WorkflowSchedulerEventLog::new(deps),
            planner_runner: deps.planner_runner.clone(),
            runner: deps.runner.clone(),
            write_artifact: deps.write_artifact.clone(),
            write_snapshot: deps.write_snapshot.clone(),
        }
    }

    pub fn run(
        &self,
        options: &WorkflowGraphSchedulerRunOptions,
    ) -> Result<WorkflowGraphSchedulerRunResult, RuntimeError> {
        let mut executable_node_ids: Vec<String> = Vec::new();
        let mut executable_set: HashSet<String> = HashSet::new();
        let initial_ids: Vec<String> = match &options.executable_node_ids {
            Some(ids) => ids.clone(),
            None => options
                .snapshot
                .graph
                .nodes
                .iter()
                .map(|node| node.id.clone())
                .collect(),
        };
        for id in initial_ids {
            if executable_set.insert(id.clone()) {
                executable_node_ids.push(id);
            }
        }
        let resume_repair = reconcile_workflow_snapshot_for_resume(
            &options.snapshot,
            &ReconcileWorkflowSnapshotForResumeOptions {
                node_ids: Some(executable_node_ids.clone()),
                reset_phases: Some(false),
                timestamp: self.event_log.timestamp(),
                ..ReconcileWorkflowSnapshotForResumeOptions::default()
            },
        );
        let cell = SnapshotCell(RefCell::new(resume_repair.snapshot));
        let signal = options.abort_signal.as_ref();
        if resume_repair.changed {
            (self.write_snapshot)(&cell.get_snapshot(), signal)?;
        }

        let executor = cell.get_snapshot().strategy.executor;
        let max_concurrent = executor.max_concurrent_loops.max(1);
        let max_consecutive_errors = executor.max_consecutive_errors.max(1);
        let (sender, mailbox) = zc_rt::mailbox();
        let mut active = ActiveNodes {
            nodes: Vec::new(),
            sender,
            mailbox,
        };
        let runtime = self.node_runner_runtime();
        let mut consecutive_errors: i64 = 0;
        let mut frontier_key = String::new();

        loop {
            throw_if_aborted(signal)?;
            let planner_result = check_collection_planners(
                &cell.get_snapshot(),
                &executable_set,
                options,
                &self.collection_planner_runtime(),
            )?;
            cell.set_snapshot(planner_result.snapshot);
            for node_id in planner_result.added_node_ids {
                if executable_set.insert(node_id.clone()) {
                    executable_node_ids.push(node_id);
                }
            }
            if planner_result.planners_ran > 0 {
                frontier_key = String::new();
            }

            frontier_key = self.emit_frontier_changed_if_needed(
                &cell.get_snapshot(),
                &executable_set,
                &frontier_key,
                signal,
            )?;

            let snapshot = cell.get_snapshot();
            if are_executable_nodes_complete(
                &snapshot.graph,
                &executable_set,
                self.planner_runner.is_some(),
            ) && active.nodes.is_empty()
            {
                self.event_log.emit_event(
                    &snapshot,
                    WorkflowEventType::ExecutorCompleted,
                    EmitEventOptions {
                        message: Some(format!("{} scheduler completed.", options.phase)),
                        phase: Some(options.phase.clone()),
                        signal: options.abort_signal.clone(),
                        ..EmitEventOptions::default()
                    },
                )?;
                return Ok(WorkflowGraphSchedulerRunResult {
                    reason: WorkflowGraphSchedulerRunReason::Completed,
                    snapshot,
                    status: WorkflowGraphSchedulerRunStatus::Completed,
                });
            }

            if consecutive_errors >= max_consecutive_errors {
                while !active.nodes.is_empty() {
                    active.next_settled(&cell, options, &runtime)?;
                }
                let snapshot = cell.get_snapshot();
                let mut payload = Map::new();
                payload.insert("consecutiveErrors".to_string(), json!(consecutive_errors));
                self.event_log.emit_event(
                    &snapshot,
                    WorkflowEventType::ExecutorPaused,
                    EmitEventOptions {
                        message: Some(format!(
                            "{} scheduler paused after {} consecutive node error(s).",
                            options.phase, consecutive_errors
                        )),
                        payload: Some(payload),
                        phase: Some(options.phase.clone()),
                        signal: options.abort_signal.clone(),
                        ..EmitEventOptions::default()
                    },
                )?;
                return Ok(WorkflowGraphSchedulerRunResult {
                    reason: WorkflowGraphSchedulerRunReason::ErrorThreshold,
                    snapshot,
                    status: WorkflowGraphSchedulerRunStatus::Paused,
                });
            }

            let ready_nodes: Vec<_> =
                ordered_ready_executable_nodes(&cell.get_snapshot().graph, &executable_set)
                    .into_iter()
                    .filter(|node| !active.has(&node.id))
                    .collect();
            let mut dispatched = 0usize;
            for node in &ready_nodes {
                if i64::try_from(active.nodes.len()).unwrap_or(i64::MAX) >= max_concurrent {
                    break;
                }
                let promise = run_workflow_node(
                    &cell,
                    node,
                    options,
                    max_consecutive_errors,
                    &runtime,
                    &active.sender,
                )?;
                cell.set_snapshot(promise.started.snapshot.clone());
                active.nodes.push(promise);
                dispatched += 1;
            }

            if dispatched > 0 {
                continue;
            }

            if !active.nodes.is_empty() {
                let outcome = active.next_settled(&cell, options, &runtime)?;
                consecutive_errors = if outcome.ok {
                    0
                } else {
                    consecutive_errors + 1
                };
                continue;
            }

            let snapshot = cell.get_snapshot();
            let blocked = blocked_executable_nodes(&snapshot.graph, &executable_set);
            let mut payload = Map::new();
            payload.insert(
                "blockedNodes".to_string(),
                serde_json::to_value(&blocked).unwrap_or(Value::Null),
            );
            self.event_log.emit_event(
                &snapshot,
                WorkflowEventType::ExecutorPaused,
                EmitEventOptions {
                    message: Some(format!(
                        "{} scheduler paused because pending nodes are blocked.",
                        options.phase
                    )),
                    payload: Some(payload),
                    phase: Some(options.phase.clone()),
                    signal: options.abort_signal.clone(),
                    ..EmitEventOptions::default()
                },
            )?;
            return Ok(WorkflowGraphSchedulerRunResult {
                reason: WorkflowGraphSchedulerRunReason::Deadlock,
                snapshot,
                status: WorkflowGraphSchedulerRunStatus::Paused,
            });
        }
    }

    fn collection_planner_runtime(&self) -> WorkflowCollectionPlannerRuntime {
        WorkflowCollectionPlannerRuntime {
            create_activity_id: self.create_activity_id.clone(),
            event_log: self.event_log.clone(),
            planner_runner: self.planner_runner.clone(),
            write_artifact: self.write_artifact.clone(),
            write_snapshot: self.write_snapshot.clone(),
        }
    }

    fn node_runner_runtime(&self) -> WorkflowNodeRunnerRuntime {
        WorkflowNodeRunnerRuntime {
            create_activity_id: self.create_activity_id.clone(),
            event_log: self.event_log.clone(),
            runner: self.runner.clone(),
            write_artifact: self.write_artifact.clone(),
            write_snapshot: self.write_snapshot.clone(),
        }
    }

    fn emit_frontier_changed_if_needed(
        &self,
        snapshot: &WorkflowRunSnapshot,
        executable_node_ids: &HashSet<String>,
        previous_key: &str,
        signal: Option<&CancelToken>,
    ) -> Result<String, RuntimeError> {
        let ready_node_ids: Vec<String> =
            ready_executable_nodes(&snapshot.graph, executable_node_ids)
                .into_iter()
                .map(|node| node.id)
                .collect();
        let active_node_ids: Vec<String> = snapshot
            .graph
            .nodes
            .iter()
            .filter(|node| {
                executable_node_ids.contains(&node.id)
                    && node.status == zc_contracts::workflow::index::WorkflowNodeStatus::Active
            })
            .map(|node| node.id.clone())
            .collect();
        let blocked_nodes = blocked_executable_nodes(&snapshot.graph, executable_node_ids);
        let mut payload = Map::new();
        payload.insert("activeNodeIds".to_string(), json!(active_node_ids));
        payload.insert(
            "blockedNodes".to_string(),
            serde_json::to_value(&blocked_nodes).unwrap_or(Value::Null),
        );
        payload.insert("readyNodeIds".to_string(), json!(ready_node_ids));
        let next_key = zc_json::stringify::to_string(&Value::Object(payload.clone()));
        if next_key == previous_key {
            return Ok(previous_key.to_string());
        }
        self.event_log.emit_event(
            snapshot,
            WorkflowEventType::FrontierChanged,
            EmitEventOptions {
                message: Some("Workflow scheduler frontier changed.".to_string()),
                payload: Some(payload),
                signal: signal.cloned(),
                ..EmitEventOptions::default()
            },
        )?;
        Ok(next_key)
    }
}

/// `throwIfAborted(signal)`.
fn throw_if_aborted(signal: Option<&CancelToken>) -> Result<(), RuntimeError> {
    match signal.and_then(CancelToken::reason) {
        Some(reason) => Err(RuntimeError::Cancelled(reason)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    use zc_contracts::workflow::index::{WorkflowGraphRecord, WorkflowWrittenFile};
    use zc_rt::CancelReason;

    use super::*;
    use crate::workflow::scheduler::prompts::tests::snapshot_over;

    type Calls = Arc<Mutex<Vec<Value>>>;

    const BASE: &str = "2026-06-01T00:00:00.000Z";

    fn push(calls: &Calls, value: Value) {
        calls.lock().expect("calls").push(value);
    }

    fn sec(timestamp: &str) -> Value {
        let base = zc_json::date::parse_iso(BASE).expect("base");
        json!((zc_json::date::parse_iso(timestamp).expect("timestamp") - base) / 1000)
    }

    /// `brief(snapshot)` of the probe.
    fn brief(s: &WorkflowRunSnapshot) -> Value {
        json!([
            s.graph
                .nodes
                .iter()
                .map(|x| json!([x.id, x.status, x.attempts, x.error]))
                .collect::<Vec<_>>(),
            s.activities
                .iter()
                .map(|a| json!([
                    a.activity_id,
                    a.node_id,
                    a.status,
                    a.session_id,
                    a.model,
                    a.trace_id,
                    a.turn_id,
                    a.error,
                    a.artifact_path
                ]))
                .collect::<Vec<_>>(),
            s.artifacts
                .iter()
                .map(|a| a.path.clone())
                .collect::<Vec<_>>(),
            sec(&s.updated_at),
        ])
    }

    #[derive(Default)]
    struct Counts {
        /// Appended node_completed / node_failed events: the release rule's clock.
        settled: i64,
        /// Appended node_started events.
        node_started: i64,
        /// Logged runner calls.
        runner_calls: i64,
    }

    /// The test's synchronisation. In the original `runner.run` is called synchronously right
    /// after `node_started`; here it runs on the node's thread, so every port call of the
    /// scheduler first waits until each started node's runner call is logged (the log then
    /// has the original's order). Every wait has a deadline.
    #[derive(Default)]
    struct Settled {
        counts: Mutex<Counts>,
        changed: Condvar,
    }

    impl Settled {
        fn wait_until(&self, ready: impl Fn(&Counts) -> bool) -> bool {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut counts = self.counts.lock().expect("counts");
            while !ready(&counts) {
                let now = Instant::now();
                if now >= deadline {
                    return false;
                }
                counts = self
                    .changed
                    .wait_timeout(counts, deadline - now)
                    .expect("counts")
                    .0;
            }
            true
        }

        fn update(&self, change: impl FnOnce(&mut Counts)) {
            change(&mut self.counts.lock().expect("counts"));
            self.changed.notify_all();
        }

        fn before_port(&self) {
            assert!(
                self.wait_until(|c| c.runner_calls >= c.node_started),
                "a started node's runner was not called within the deadline"
            );
        }
    }

    struct ScriptedRunner {
        calls: Calls,
        script: Mutex<HashMap<String, VecDeque<Value>>>,
        settled: Arc<Settled>,
        controller: CancelToken,
    }

    impl WorkflowGraphSchedulerRunner for ScriptedRunner {
        fn run(
            &self,
            input: WorkflowGraphSchedulerActivityInput,
        ) -> Result<WorkflowGraphSchedulerActivityResult, RuntimeError> {
            push(
                &self.calls,
                json!(["runner", {
                    "activityId": input.activity_id,
                    "nodeId": input.node.id,
                    "phase": input.phase,
                    "runId": input.run_id,
                    "promptLength": input.prompt.encode_utf16().count(),
                    "traceId": input.trace_context.as_ref().map(|t| t.trace_id.clone()),
                }]),
            );
            let step = self
                .script
                .lock()
                .expect("script")
                .get_mut(&input.node.id)
                .and_then(VecDeque::pop_front)
                .unwrap_or_else(|| json!({ "rank": -1, "throw": "script exhausted" }));
            self.settled.update(|c| c.runner_calls += 1);
            let rank = step["rank"].as_i64().expect("rank");
            // Wait for the turn of this rank.
            if !self.settled.wait_until(|c| c.settled == rank - 1) {
                return Err(RuntimeError::new("script timeout"));
            }
            if let Some(session) = step.get("session") {
                let event = WorkflowGraphSchedulerChildSessionStartedEvent {
                    model: session["model"].as_str().map(str::to_string),
                    session_id: session["sessionId"]
                        .as_str()
                        .expect("sessionId")
                        .to_string(),
                    trace_id: session["traceId"].as_str().map(str::to_string),
                    turn_id: session["turnId"].as_str().map(str::to_string),
                };
                (input.on_child_session_started.as_ref().expect("sink"))(&event)?;
            }
            if step["abort"] == json!(true) {
                self.controller
                    .cancel(CancelReason::Other("stop now".to_string()));
                return Err(RuntimeError::new("aborted by script"));
            }
            if let Some(message) = step.get("throw").and_then(Value::as_str) {
                return Err(RuntimeError::new(message));
            }
            let text = |key: &str| step.get(key).and_then(Value::as_str).map(str::to_string);
            Ok(WorkflowGraphSchedulerActivityResult {
                model: text("model"),
                response: format!("response {}", input.activity_id),
                session_id: format!("s-{}", input.activity_id),
                trace_id: text("traceId"),
                turn_id: text("turnId"),
            })
        }
    }

    fn run_case(input: &Value) -> (Value, Value) {
        let calls: Calls = Arc::new(Mutex::new(Vec::new()));
        let tick = Arc::new(Mutex::new(0i64));
        let ids = Arc::new(Mutex::new(0u32));
        let settled = Arc::new(Settled::default());
        let base_ms = zc_json::date::parse_iso(BASE).expect("date");
        let controller = CancelToken::new();
        if input["abort"] == json!(true) {
            controller.cancel(CancelReason::Other("stop now".to_string()));
        }
        let script: HashMap<String, VecDeque<Value>> = input["runner"]
            .as_object()
            .map(|runner| {
                runner
                    .iter()
                    .map(|(id, steps)| {
                        (
                            id.clone(),
                            steps.as_array().expect("steps").iter().cloned().collect(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let deps = WorkflowGraphSchedulerDeps {
            append_event: {
                let calls = calls.clone();
                let settled = settled.clone();
                Arc::new(move |event, _| {
                    settled.before_port();
                    push(
                        &calls,
                        json!([
                            "event",
                            event.type_,
                            event.node_id,
                            event.message,
                            event.payload,
                            event.phase,
                            sec(&event.timestamp),
                            event.kind,
                            event.run_id
                        ]),
                    );
                    let kind = serde_json::to_value(event.type_).expect("type");
                    if kind == json!("node_completed") || kind == json!("node_failed") {
                        settled.update(|c| c.settled += 1);
                    }
                    if kind == json!("node_started") {
                        settled.update(|c| c.node_started += 1);
                    }
                    Ok(())
                })
            },
            append_graph_record: {
                let calls = calls.clone();
                let settled = settled.clone();
                Arc::new(move |_, record, _| {
                    settled.before_port();
                    let WorkflowGraphRecord::Op(op) = record else {
                        push(&calls, json!(["record", record]));
                        return Ok(());
                    };
                    push(
                        &calls,
                        json!([
                            "record",
                            "op",
                            op.type_,
                            op.node_id,
                            op.phase,
                            op.status,
                            sec(&op.timestamp),
                            op.run_id
                        ]),
                    );
                    Ok(())
                })
            },
            create_activity_id: {
                let ids = ids.clone();
                Arc::new(move || {
                    let mut ids = ids.lock().expect("ids");
                    *ids += 1;
                    format!("act-{}", *ids)
                })
            },
            now: Arc::new(move || {
                let mut tick = tick.lock().expect("tick");
                let now = base_ms + 1000 * *tick;
                *tick += 1;
                now
            }),
            on_workflow_event: None,
            planner_runner: None,
            runner: Arc::new(ScriptedRunner {
                calls: calls.clone(),
                script: Mutex::new(script),
                settled: settled.clone(),
                controller: controller.clone(),
            }),
            write_artifact: {
                let calls = calls.clone();
                let settled = settled.clone();
                Arc::new(move |_, relative_path, content, _| {
                    settled.before_port();
                    push(&calls, json!(["writeArtifact", relative_path, content]));
                    Ok(WorkflowWrittenFile {
                        path: format!("/abs/{relative_path}"),
                        relative_path: relative_path.to_string(),
                    })
                })
            },
            write_snapshot: {
                let calls = calls.clone();
                let settled = settled.clone();
                Arc::new(move |snapshot, _| {
                    settled.before_port();
                    push(&calls, json!(["writeSnapshot", brief(snapshot)]));
                    Ok(())
                })
            },
        };
        let mut snapshot = snapshot_over(&input["over"]);
        if let Some(executor) = input.get("executor").and_then(Value::as_object) {
            let mut strategy = serde_json::to_value(&snapshot.strategy).expect("strategy");
            for (key, value) in executor {
                strategy["executor"][key] = value.clone();
            }
            snapshot.strategy = serde_json::from_value(strategy).expect("strategy");
        }
        let options = WorkflowGraphSchedulerRunOptions {
            abort_signal: Some(controller),
            artifact_directory: None,
            build_prompt: None,
            cwd: "/work/repo".to_string(),
            executable_node_ids: input
                .get("ids")
                .map(|ids| serde_json::from_value(ids.clone()).expect("ids")),
            on_event: None,
            parent_session_id: Some("parent-1".to_string()),
            phase: "exec".to_string(),
            snapshot,
            trace_context: (input["trace"] == json!(true)).then(|| {
                serde_json::from_value(
                    json!({ "traceId": "trace-9", "spanId": "span-1", "sessionId": "sess-9" }),
                )
                .expect("trace")
            }),
        };
        let result = match WorkflowGraphScheduler::new(&deps).run(&options) {
            Ok(done) => json!({
                "reason": done.reason.as_str(),
                "status": done.status.as_str(),
                "snapshot": brief(&done.snapshot),
            }),
            Err(error) => json!({ "error": error.message() }),
        };
        let got = Value::Array(calls.lock().expect("calls").clone());
        (got, result)
    }

    /// Whole runs of `lanes/t19/scheduler_probe.ts`: the ordered store, runner and event calls
    /// and the result.
    #[test]
    fn scheduler_runs_match_the_original() {
        let rows = include_str!("../../../../../lanes/t19/scheduler_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            let (calls, result) = run_case(&row[1]);
            assert_eq!(calls, row[2], "calls of {}", row[0]);
            assert_eq!(result, row[3], "result of {}", row[0]);
            replayed += 1;
        }
        assert_eq!(replayed, 8);
    }
}
