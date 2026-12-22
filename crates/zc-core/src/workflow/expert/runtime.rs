//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/runtime.ts` (276 lines).
//!
//! - `new ExpertWorkflowRuntime(deps)` returns `Result` (the context's schema parse can throw).
//! - `startBackground`'s `void continueRun(...)` runs on a `zc_rt::registry` thread
//!   (`expert-workflow-<runId>`); its `.catch` and `.finally` run on that thread.
//! - The `resume` options `ExpertWorkflowLookupOptions & { onEvent, traceContext }` are
//!   [`ExpertWorkflowResumeOptions`].
//! - `abort(new Error("Workflow cancelled"))` is `CancelReason::Other("Workflow cancelled")`.
//! - A payload key whose value is `undefined` is left out.

use serde_json::{Value, json};
use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::workflow::index::{
    WorkflowEvent, WorkflowEventType, WorkflowRunListItem, WorkflowRunStatus,
    WorkflowStoreListRunsOptions,
};
use zc_rt::{CancelReason, CancelToken};

use super::formatters::format_expert_workflow_status;
use super::ids::is_terminal_status;
use super::retry_state::{RetryStateOptions, prepare_snapshot_for_retry};
use super::run_loop::continue_run;
use super::runtime_context::{
    CreateInitialSnapshotOptions, ExpertWorkflowRuntimeContext, compact_workflow_payload,
    lifecycle_payload,
};
use super::types::{
    ExpertWorkflowCommandResult, ExpertWorkflowEventsOptions, ExpertWorkflowListOptions,
    ExpertWorkflowLookupOptions, ExpertWorkflowRetryOptions, ExpertWorkflowRunOptions,
    ExpertWorkflowRuntimeDeps,
};
use crate::runtime::types::RuntimeError;
use crate::workflow::lifecycle::{
    CancelWorkflowSnapshotOptions, ReconcileWorkflowSnapshotForResumeOptions,
    cancel_workflow_snapshot, reconcile_workflow_snapshot_for_resume,
};
use crate::workflow::scheduler::events::EmitEventOptions;
use crate::workflow::scheduler::types::SessionEventSink;

use super::runtime_context::SnapshotPatch;

/// `ExpertWorkflowLookupOptions & { onEvent?, traceContext? }` of `resume`.
#[derive(Clone, Default)]
pub struct ExpertWorkflowResumeOptions {
    pub lookup: ExpertWorkflowLookupOptions,
    pub on_event: Option<SessionEventSink>,
    pub trace_context: Option<TraceContext>,
}

fn not_found() -> ExpertWorkflowCommandResult {
    ExpertWorkflowCommandResult {
        response: "No expert workflow found.".to_string(),
        ..ExpertWorkflowCommandResult::default()
    }
}

fn status_result(
    snapshot: zc_contracts::workflow::index::ExpertWorkflowRunSnapshot,
) -> ExpertWorkflowCommandResult {
    ExpertWorkflowCommandResult {
        report_path: None,
        response: format_expert_workflow_status(&snapshot),
        run_id: Some(snapshot.run_id.clone()),
        status: Some(snapshot.status),
        trace_id: snapshot.trace_id.clone(),
        snapshot: Some(snapshot),
    }
}

#[derive(Clone)]
pub struct ExpertWorkflowRuntime {
    ctx: ExpertWorkflowRuntimeContext,
}

pub type WorkflowRuntime = ExpertWorkflowRuntime;

impl ExpertWorkflowRuntime {
    pub fn new(deps: ExpertWorkflowRuntimeDeps) -> Result<Self, RuntimeError> {
        Ok(Self {
            ctx: ExpertWorkflowRuntimeContext::new(deps)?,
        })
    }

    fn initial_snapshot_options(
        options: &ExpertWorkflowRunOptions,
    ) -> CreateInitialSnapshotOptions {
        CreateInitialSnapshotOptions {
            cwd: options.cwd.clone(),
            session_id: options.session_id.clone(),
            task: options.task.clone(),
            trace_id: options
                .trace_context
                .as_ref()
                .map(|trace| trace.trace_id.clone()),
        }
    }

    pub fn start(
        &self,
        options: &ExpertWorkflowRunOptions,
    ) -> Result<ExpertWorkflowCommandResult, RuntimeError> {
        let ctx = &self.ctx;
        let signal = options.abort_signal.as_ref();
        let snapshot = ctx.create_initial_snapshot(&Self::initial_snapshot_options(options))?;
        ctx.store
            .write_snapshot(&snapshot, &signal.cloned().unwrap_or_default())?;
        ctx.write_initial_graph(&snapshot, signal)?;
        ctx.append_event(
            &snapshot.run_id,
            WorkflowEventType::RunStarted,
            EmitEventOptions {
                message: Some(format!("{} started.", ctx.definition.title)),
                signal: signal.cloned(),
                ..EmitEventOptions::default()
            },
        )?;

        let run_abort = ctx.register_run_abort_signal(&snapshot.run_id, signal);
        let run_options = ExpertWorkflowRunOptions {
            abort_signal: Some(run_abort.signal.clone()),
            ..options.clone()
        };
        let result = continue_run(ctx, &snapshot, &run_options);
        run_abort.dispose();
        result
    }

    pub fn start_background(
        &self,
        options: &ExpertWorkflowRunOptions,
    ) -> Result<ExpertWorkflowCommandResult, RuntimeError> {
        let ctx = &self.ctx;
        let signal = options.abort_signal.as_ref();
        let cancel = signal.cloned().unwrap_or_default();
        let snapshot = ctx.create_initial_snapshot(&Self::initial_snapshot_options(options))?;
        ctx.store.write_snapshot(&snapshot, &cancel)?;
        ctx.write_initial_graph(&snapshot, signal)?;
        ctx.append_event(
            &snapshot.run_id,
            WorkflowEventType::RunStarted,
            EmitEventOptions {
                message: Some(format!("{} started.", ctx.definition.title)),
                signal: signal.cloned(),
                ..EmitEventOptions::default()
            },
        )?;

        let started_at = match &snapshot.started_at {
            Some(started_at) => started_at.clone(),
            None => ctx.timestamp(),
        };
        let running = ctx.update_snapshot(
            &snapshot,
            &SnapshotPatch {
                started_at: Some(Some(started_at)),
                status: Some(WorkflowRunStatus::Running),
                ..SnapshotPatch::default()
            },
        );
        ctx.store.write_snapshot(&running, &cancel)?;

        let run_abort = ctx.register_run_abort_signal(&snapshot.run_id, signal);
        let run_options = ExpertWorkflowRunOptions {
            abort_signal: Some(run_abort.signal.clone()),
            ..options.clone()
        };
        let background_ctx = ctx.clone();
        let background_snapshot = running.clone();
        let run_id = snapshot.run_id.clone();
        drop(zc_rt::registry::spawn(
            &format!("expert-workflow-{run_id}"),
            move || {
                if let Err(error) =
                    continue_run(&background_ctx, &background_snapshot, &run_options)
                    && !run_abort.signal.is_cancelled()
                {
                    // A rejection of the `.catch` handler is unhandled in the original.
                    drop(background_ctx.append_event(
                        &run_id,
                        WorkflowEventType::RunFailed,
                        EmitEventOptions {
                            message: Some(error.message()),
                            ..EmitEventOptions::default()
                        },
                    ));
                }
                run_abort.dispose();
            },
        ));

        Ok(status_result(running))
    }

    pub fn resume(
        &self,
        options: &ExpertWorkflowResumeOptions,
    ) -> Result<ExpertWorkflowCommandResult, RuntimeError> {
        let ctx = &self.ctx;
        let signal = options.lookup.abort_signal.as_ref();
        let Some(snapshot) = ctx.resolve_snapshot(&options.lookup)? else {
            return Ok(not_found());
        };
        if is_terminal_status(snapshot.status) {
            return Ok(status_result(snapshot));
        }

        let resume_repair = reconcile_workflow_snapshot_for_resume(
            &snapshot,
            &ReconcileWorkflowSnapshotForResumeOptions {
                timestamp: ctx.timestamp(),
                ..ReconcileWorkflowSnapshotForResumeOptions::default()
            },
        );
        let mut resumed = resume_repair.snapshot.clone();
        resumed.status = WorkflowRunStatus::Running;
        resumed.updated_at = ctx.timestamp();
        ctx.store
            .write_snapshot(&resumed, &signal.cloned().unwrap_or_default())?;
        ctx.append_lifecycle_graph_changes(&resumed, &resume_repair.node_changes, signal)?;
        if resume_repair.changed {
            ctx.append_event(
                &resumed.run_id,
                WorkflowEventType::GraphUpdated,
                EmitEventOptions {
                    message: Some("Workflow resume repaired stale active work.".to_string()),
                    payload: Some(lifecycle_payload(&resume_repair)),
                    signal: signal.cloned(),
                    ..EmitEventOptions::default()
                },
            )?;
        }

        let run_abort = ctx.register_run_abort_signal(&resumed.run_id, signal);
        let result = continue_run(
            ctx,
            &resumed,
            &ExpertWorkflowRunOptions {
                abort_signal: Some(run_abort.signal.clone()),
                cwd: resumed.cwd.clone(),
                definition_id: None,
                on_event: options.on_event.clone(),
                session_id: resumed.session_id.clone(),
                task: resumed.task.clone(),
                trace_context: options.trace_context.clone(),
                workflow_kind: None,
            },
        );
        run_abort.dispose();
        result
    }

    pub fn status(
        &self,
        options: &ExpertWorkflowLookupOptions,
    ) -> Result<ExpertWorkflowCommandResult, RuntimeError> {
        let Some(snapshot) = self.ctx.resolve_snapshot(options)? else {
            return Ok(not_found());
        };
        Ok(ExpertWorkflowCommandResult {
            report_path: snapshot.report_path.clone(),
            ..status_result(snapshot)
        })
    }

    pub fn retry(
        &self,
        options: &ExpertWorkflowRetryOptions,
    ) -> Result<ExpertWorkflowCommandResult, RuntimeError> {
        let ctx = &self.ctx;
        let signal = options.lookup.abort_signal.as_ref();
        let Some(snapshot) = ctx.resolve_snapshot(&options.lookup)? else {
            return Ok(not_found());
        };
        if matches!(
            snapshot.status,
            WorkflowRunStatus::Completed | WorkflowRunStatus::Cancelled
        ) {
            return Ok(status_result(snapshot));
        }

        let prepared = prepare_snapshot_for_retry(
            ctx,
            &snapshot,
            &RetryStateOptions {
                activity_id: options.activity_id.clone(),
                node_id: options.node_id.clone(),
                phase: options.phase.clone(),
            },
        );
        ctx.store
            .write_snapshot(&prepared.snapshot, &signal.cloned().unwrap_or_default())?;
        ctx.append_lifecycle_graph_changes(&prepared.snapshot, &prepared.node_changes, signal)?;
        let phase = options
            .phase
            .clone()
            .or_else(|| prepared.snapshot.current_phase.clone());
        ctx.append_event(
            &prepared.snapshot.run_id,
            WorkflowEventType::WorkflowRetryStarted,
            EmitEventOptions {
                message: Some(format!("{} retry started.", ctx.definition.title)),
                payload: Some(compact_workflow_payload(vec![
                    ("activityId", options.activity_id.clone().map(Value::String)),
                    ("nodeId", options.node_id.clone().map(Value::String)),
                    ("phase", phase.clone().map(Value::String)),
                    (
                        "resetNodeIds",
                        Some(json!(
                            prepared
                                .node_changes
                                .iter()
                                .map(|change| change.node_id.clone())
                                .collect::<Vec<_>>()
                        )),
                    ),
                ])),
                phase,
                signal: signal.cloned(),
                ..EmitEventOptions::default()
            },
        )?;

        let run_abort = ctx.register_run_abort_signal(&prepared.snapshot.run_id, signal);
        let result = continue_run(
            ctx,
            &prepared.snapshot,
            &ExpertWorkflowRunOptions {
                abort_signal: Some(run_abort.signal.clone()),
                cwd: prepared.snapshot.cwd.clone(),
                definition_id: None,
                on_event: options.on_event.clone(),
                session_id: prepared.snapshot.session_id.clone(),
                task: prepared.snapshot.task.clone(),
                trace_context: options.trace_context.clone(),
                workflow_kind: None,
            },
        );
        run_abort.dispose();
        result
    }

    pub fn cancel(
        &self,
        options: &ExpertWorkflowLookupOptions,
    ) -> Result<ExpertWorkflowCommandResult, RuntimeError> {
        let ctx = &self.ctx;
        let signal = options.abort_signal.as_ref();
        let Some(snapshot) = ctx.resolve_snapshot(options)? else {
            return Ok(not_found());
        };
        if is_terminal_status(snapshot.status) {
            return Ok(status_result(snapshot));
        }
        let cancel_repair = cancel_workflow_snapshot(
            &snapshot,
            &CancelWorkflowSnapshotOptions {
                reason: None,
                timestamp: ctx.timestamp(),
            },
        );
        let cancelled = cancel_repair.snapshot.clone();
        ctx.store
            .write_snapshot(&cancelled, &signal.cloned().unwrap_or_default())?;
        ctx.append_lifecycle_graph_changes(&cancelled, &cancel_repair.node_changes, signal)?;
        ctx.append_event(
            &cancelled.run_id,
            WorkflowEventType::RunCancelled,
            EmitEventOptions {
                message: Some(format!("{} cancelled.", ctx.definition.title)),
                payload: Some(lifecycle_payload(&cancel_repair)),
                signal: signal.cloned(),
                ..EmitEventOptions::default()
            },
        )?;
        let controller: Option<CancelToken> = ctx
            .active_run_abort_controllers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&snapshot.run_id)
            .map(|(_, token)| token.clone());
        if let Some(controller) = controller {
            controller.cancel(CancelReason::Other("Workflow cancelled".to_string()));
        }
        Ok(status_result(cancelled))
    }

    pub fn list(
        &self,
        options: &ExpertWorkflowListOptions,
    ) -> Result<Vec<WorkflowRunListItem>, RuntimeError> {
        Ok(self.ctx.store.list_runs(
            &WorkflowStoreListRunsOptions {
                cwd: Some(options.cwd.clone()),
                kind: Some(self.ctx.definition.kind.clone()),
                limit: options.limit,
            },
            &options.abort_signal.clone().unwrap_or_default(),
        )?)
    }

    pub fn events(
        &self,
        options: &ExpertWorkflowEventsOptions,
    ) -> Result<Vec<WorkflowEvent>, RuntimeError> {
        let events = self.ctx.store.read_events(
            &options.run_id,
            &options.abort_signal.clone().unwrap_or_default(),
        )?;
        Ok(match options.limit {
            None => events,
            // `slice(-Math.max(0, limit))`: `slice(-0)` is the whole list.
            Some(limit) if limit <= 0 => events,
            Some(limit) => {
                let keep = usize::try_from(limit).unwrap_or(usize::MAX);
                let start = events.len().saturating_sub(keep);
                events[start..].to_vec()
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use zc_contracts::interfaces::session_port::PortError;
    use zc_contracts::workflow::index::{
        ExpertWorkflowRunSnapshot, WorkflowGraphRecord, WorkflowGraphSeedSource,
        WorkflowRunSnapshot, WorkflowStorePort, WorkflowStoreReadLatestRunOptions,
        WorkflowWrittenFile,
    };

    use super::*;
    use crate::workflow::definition::create_expert_workflow_definition;
    use crate::workflow::expert::types::{
        ExpertWorkflowAgentRunInput, ExpertWorkflowAgentRunResult, ExpertWorkflowAgentRunner,
        ExpertWorkflowChildSessionStartedEvent,
    };

    const BASE: &str = "2026-06-01T00:00:00.000Z";

    fn sec(timestamp: &str) -> Value {
        let base = zc_json::date::parse_iso(BASE).expect("base");
        json!((zc_json::date::parse_iso(timestamp).expect("timestamp") - base) / 1000)
    }

    fn text(value: &impl serde::Serialize) -> String {
        match serde_json::to_value(value) {
            Ok(Value::String(text)) => text,
            _ => String::new(),
        }
    }

    fn brief(s: &ExpertWorkflowRunSnapshot) -> Value {
        json!([
            text(&s.status),
            s.current_phase,
            s.phases
                .iter()
                .map(|p| format!(
                    "{}:{}:{}",
                    p.phase,
                    text(&p.status),
                    p.error.clone().unwrap_or_default()
                ))
                .collect::<Vec<_>>(),
            s.graph
                .nodes
                .iter()
                .map(|x| format!(
                    "{}:{}:{}",
                    x.id,
                    text(&x.status),
                    x.attempts.map(|a| a.to_string()).unwrap_or_default()
                ))
                .collect::<Vec<_>>(),
            s.activities
                .iter()
                .map(|a| format!(
                    "{}:{}:{}",
                    a.activity_id,
                    text(&a.status),
                    a.session_id.clone().unwrap_or_default()
                ))
                .collect::<Vec<_>>(),
            s.failure.as_ref().map(|f| text(&f.kind)),
            s.pause_reason,
            sec(&s.updated_at),
        ])
    }

    fn record_summary(record: &WorkflowGraphRecord) -> Value {
        match record {
            WorkflowGraphRecord::Op(r) => json!([
                "op",
                r.type_,
                r.node_id,
                r.node_ids,
                r.phase,
                r.status,
                r.payload,
                sec(&r.timestamp)
            ]),
            WorkflowGraphRecord::Node(r) => json!([
                "node",
                r.node.id,
                r.node.status,
                r.node.phase,
                r.node.depends_on,
                sec(&r.timestamp)
            ]),
            WorkflowGraphRecord::Edge(r) => json!([
                "edge",
                format!("{}->{}", r.edge.from, r.edge.to),
                sec(&r.timestamp)
            ]),
            WorkflowGraphRecord::Meta(r) => {
                json!(["meta", r.phase_order, r.definition_id, sec(&r.created_at)])
            }
            WorkflowGraphRecord::Collection(_) => json!(["collection"]),
        }
    }

    /// The test's shared state. Scheduled nodes call the agent on their own thread; every
    /// store call first waits until each started node's agent call is logged (the original
    /// calls the runner synchronously after `node_started`). Every wait has a deadline.
    #[derive(Default)]
    struct Shared {
        calls: Mutex<Vec<Value>>,
        saved: Mutex<Option<WorkflowRunSnapshot>>,
        counts: Mutex<(i64, i64)>,
        changed: Condvar,
        controller: Mutex<CancelToken>,
    }

    impl Shared {
        fn push(&self, value: Value) {
            self.calls.lock().expect("calls").push(value);
        }

        fn before_port(&self) {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut counts = self.counts.lock().expect("counts");
            while counts.1 < counts.0 {
                let now = Instant::now();
                assert!(
                    now < deadline,
                    "a started node's agent call was not logged in time"
                );
                counts = self
                    .changed
                    .wait_timeout(counts, deadline - now)
                    .expect("counts")
                    .0;
            }
        }

        fn count(&self, node_started: i64, exec_calls: i64) {
            let mut counts = self.counts.lock().expect("counts");
            counts.0 += node_started;
            counts.1 += exec_calls;
            self.changed.notify_all();
        }
    }

    struct Store(Arc<Shared>);

    impl WorkflowStorePort for Store {
        fn append_event(&self, e: &WorkflowEvent, _: &CancelToken) -> Result<(), PortError> {
            self.0.before_port();
            self.0.push(json!([
                "event",
                e.type_,
                e.node_id,
                e.message,
                e.payload,
                e.phase,
                sec(&e.timestamp)
            ]));
            if text(&e.type_) == "node_started" {
                self.0.count(1, 0);
            }
            Ok(())
        }
        fn append_graph_record(
            &self,
            _: &str,
            record: &WorkflowGraphRecord,
            _: &CancelToken,
        ) -> Result<(), PortError> {
            self.0.before_port();
            self.0.push(json!(["record", record_summary(record)]));
            Ok(())
        }
        fn list_runs(
            &self,
            _: &WorkflowStoreListRunsOptions,
            _: &CancelToken,
        ) -> Result<Vec<WorkflowRunListItem>, PortError> {
            Ok(Vec::new())
        }
        fn read_events(
            &self,
            run_id: &str,
            _: &CancelToken,
        ) -> Result<Vec<WorkflowEvent>, PortError> {
            self.0.push(json!(["readEvents", run_id]));
            Ok(["run_started", "phase_started", "run_completed"]
                .iter()
                .map(|type_| {
                    serde_json::from_value(json!({
                        "kind": "expert", "runId": run_id, "timestamp": BASE, "type": type_
                    }))
                    .expect("event")
                })
                .collect())
        }
        fn read_latest_run(
            &self,
            options: &WorkflowStoreReadLatestRunOptions,
            _: &CancelToken,
        ) -> Result<Option<WorkflowRunSnapshot>, PortError> {
            self.0
                .push(json!(["readLatestRun", options.cwd, options.kind]));
            Ok(self.0.saved.lock().expect("saved").clone())
        }
        fn read_run(
            &self,
            run_id: &str,
            _: &CancelToken,
        ) -> Result<Option<WorkflowRunSnapshot>, PortError> {
            self.0.before_port();
            self.0.push(json!(["readRun", run_id]));
            Ok(self.0.saved.lock().expect("saved").clone())
        }
        fn write_artifact(
            &self,
            _: &str,
            relative_path: &str,
            content: &str,
            _: &CancelToken,
        ) -> Result<WorkflowWrittenFile, PortError> {
            self.0.before_port();
            self.0
                .push(json!(["writeArtifact", relative_path, content]));
            Ok(WorkflowWrittenFile {
                path: format!("/abs/{relative_path}"),
                relative_path: relative_path.to_string(),
            })
        }
        fn write_report(
            &self,
            _: &str,
            content: &str,
            _: &CancelToken,
        ) -> Result<WorkflowWrittenFile, PortError> {
            self.0.before_port();
            self.0
                .push(json!(["writeReport", content.encode_utf16().count()]));
            Ok(WorkflowWrittenFile {
                path: "/abs/report.md".to_string(),
                relative_path: "report.md".to_string(),
            })
        }
        fn write_snapshot(
            &self,
            s: &WorkflowRunSnapshot,
            _: &CancelToken,
        ) -> Result<(), PortError> {
            self.0.before_port();
            self.0.push(json!([
                "writeSnapshot",
                text(&s.status),
                s.current_phase,
                s.activities.len(),
                sec(&s.updated_at)
            ]));
            *self.0.saved.lock().expect("saved") = Some(s.clone());
            Ok(())
        }
    }

    struct Agent {
        shared: Arc<Shared>,
        steps: Mutex<VecDeque<Value>>,
    }

    impl ExpertWorkflowAgentRunner for Agent {
        fn run(
            &self,
            i: ExpertWorkflowAgentRunInput,
        ) -> Result<ExpertWorkflowAgentRunResult, RuntimeError> {
            self.shared.push(json!([
                "agent",
                i.phase,
                i.activity_id,
                i.workflow_kind,
                i.prompt.encode_utf16().count(),
                i.parent_session_id,
                i.trace_context.as_ref().map(|t| t.trace_id.clone())
            ]));
            if i.phase == "exec" {
                self.shared.count(0, 1);
            }
            let step = self
                .steps
                .lock()
                .expect("steps")
                .pop_front()
                .unwrap_or_else(|| json!({ "throw": "script exhausted" }));
            if let Some(session) = step.get("session") {
                let event = ExpertWorkflowChildSessionStartedEvent {
                    model: session["model"].as_str().map(str::to_string),
                    session_id: session["sessionId"].as_str().expect("id").to_string(),
                    trace_id: session["traceId"].as_str().map(str::to_string),
                    turn_id: session["turnId"].as_str().map(str::to_string),
                };
                (i.on_child_session_started.as_ref().expect("sink"))(&event)?;
            }
            if step["abort"] == json!(true) {
                self.shared
                    .controller
                    .lock()
                    .expect("controller")
                    .cancel(CancelReason::Other("stop now".to_string()));
                return Err(RuntimeError::new("aborted by script"));
            }
            if let Some(message) = step.get("throw").and_then(Value::as_str) {
                return Err(RuntimeError::new(message));
            }
            Ok(ExpertWorkflowAgentRunResult {
                model: step["model"].as_str().map(str::to_string),
                response: step["response"].as_str().expect("response").to_string(),
                session_id: format!("s-{}", i.activity_id),
                trace_id: None,
                turn_id: None,
            })
        }
    }

    fn definition() -> zc_contracts::workflow::index::WorkflowDefinition {
        let mut d = create_expert_workflow_definition();
        let keep = ["arch_decompose", "exec", "final_critic", "complete"];
        d.phase_order = keep.iter().map(|p| p.to_string()).collect();
        d.phases.retain(|p| keep.contains(&p.phase.as_str()));
        for phase in &mut d.phases {
            if phase.phase == "arch_decompose" {
                phase.seed_graph_from_artifact = Some(WorkflowGraphSeedSource {
                    gate_after_phase: None,
                    target_phase: "exec".to_string(),
                });
            }
        }
        d.strategy.executor.max_concurrent_loops = 1;
        d
    }

    fn summarize(r: &ExpertWorkflowCommandResult) -> Value {
        json!({
            "response": [
                r.response.encode_utf16().count(),
                r.response.split('\n').next_back().unwrap_or("")
            ],
            "runId": r.run_id,
            "status": r.status.map(|s| text(&s)),
            "reportPath": r.report_path,
            "snapshot": r.snapshot.as_ref().map(brief),
        })
    }

    fn run_case(input: &Value) -> (Value, Value) {
        let shared = Arc::new(Shared::default());
        let tick = Arc::new(Mutex::new(0i64));
        let ids = Arc::new(Mutex::new(0u32));
        let base_ms = zc_json::date::parse_iso(BASE).expect("base");
        let runtime = ExpertWorkflowRuntime::new(ExpertWorkflowRuntimeDeps {
            agent_runner: Arc::new(Agent {
                shared: shared.clone(),
                steps: Mutex::new(
                    input["steps"]
                        .as_array()
                        .expect("steps")
                        .iter()
                        .cloned()
                        .collect(),
                ),
            }),
            create_activity_id: Some(Arc::new(move || {
                let mut ids = ids.lock().expect("ids");
                *ids += 1;
                format!("act-{}", *ids)
            })),
            create_run_id: Some(Arc::new(|| "run-1".to_string())),
            definition: Some(definition()),
            now: Some(Arc::new(move || {
                let mut tick = tick.lock().expect("tick");
                let now = base_ms + 1000 * *tick;
                *tick += 1;
                now
            })),
            on_workflow_event: None,
            store: Arc::new(Store(shared.clone())),
        })
        .expect("runtime");
        let mut results = Vec::new();
        for op in input["ops"].as_array().expect("ops") {
            let op = op.as_str().expect("op");
            let controller = CancelToken::new();
            *shared.controller.lock().expect("controller") = controller.clone();
            let lookup = ExpertWorkflowLookupOptions {
                abort_signal: Some(controller.clone()),
                cwd: "/work/repo".to_string(),
                run_id: Some("run-1".to_string()),
                ..ExpertWorkflowLookupOptions::default()
            };
            let outcome = match op {
                "start" => runtime
                    .start(&ExpertWorkflowRunOptions {
                        abort_signal: Some(controller.clone()),
                        cwd: "/work/repo".to_string(),
                        session_id: Some("sess-1".to_string()),
                        task: "Build it".to_string(),
                        ..ExpertWorkflowRunOptions::default()
                    })
                    .map(|r| summarize(&r)),
                "resume" => runtime
                    .resume(&ExpertWorkflowResumeOptions {
                        lookup: ExpertWorkflowLookupOptions {
                            run_id: None,
                            ..lookup
                        },
                        ..ExpertWorkflowResumeOptions::default()
                    })
                    .map(|r| summarize(&r)),
                "retry" => runtime
                    .retry(&ExpertWorkflowRetryOptions {
                        lookup,
                        ..ExpertWorkflowRetryOptions::default()
                    })
                    .map(|r| summarize(&r)),
                "status" => runtime
                    .status(&ExpertWorkflowLookupOptions {
                        abort_signal: None,
                        ..lookup
                    })
                    .map(|r| summarize(&r)),
                "cancel" => runtime
                    .cancel(&ExpertWorkflowLookupOptions {
                        abort_signal: None,
                        ..lookup
                    })
                    .map(|r| summarize(&r)),
                events => {
                    let limit: i64 = events
                        .strip_prefix("events:")
                        .expect("events op")
                        .parse()
                        .expect("limit");
                    runtime
                        .events(&ExpertWorkflowEventsOptions {
                            abort_signal: None,
                            limit: Some(limit),
                            run_id: "run-1".to_string(),
                        })
                        .map(|events| {
                            json!({ "events": events.iter().map(|e| text(&e.type_)).collect::<Vec<_>>() })
                        })
                }
            };
            results.push(outcome.unwrap_or_else(|error| json!({ "error": error.message() })));
        }
        let calls = Value::Array(shared.calls.lock().expect("calls").clone());
        (calls, Value::Array(results))
    }

    /// Whole runs of `lanes/t19/expert_probe.ts`: the ordered agent and store calls and the
    /// results of every operation.
    #[test]
    fn expert_runs_match_the_original() {
        let rows = include_str!("../../../../../lanes/t19/expert_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            let (calls, results) = run_case(&row[1]);
            assert_eq!(calls, row[2], "calls of {}", row[0]);
            assert_eq!(results, row[3], "results of {}", row[0]);
            replayed += 1;
        }
        assert_eq!(replayed, 5);
    }
}
