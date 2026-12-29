//! Port of `apps/zcode-cli/packages/bootstrap/src/app/script-workflow-runtime.ts` (414 lines): runs a
//! script workflow, answers its child's requests with agents, and keeps the run in the store.
//!
//! NOTHING IN THE PROGRAM CALLS THIS FILE YET: its callers are `script_workflow_tool_port.rs` and
//! `script_workflow_methods.rs`, which are not ported.
//!
//! HANDED IN: the starter of the child and the evaluator of a script's meta (this file finds no
//! program and makes no environment), the clock, the source of ids, the number of processors, the
//! directory of the process, and in the agent's deps the home and the process's environment.
//!
//! THREADS. `run` blocks its caller's thread; the boundary (`prepare_user_execution_boundary`), the
//! reading of the script and the child's events run there. Each request of the child has a thread
//! of its own (`script_workflow_process.rs`), and `on_event` is called on whichever thread the agent's
//! runtime emits on, for many agents at once. No lock of this file is held during any of these.
//! What the request threads share:
//! - the index of the calls: one atomic number, checked and raised in one step;
//! - the limiter, with its own lock, which is not held while an agent runs;
//! - `statistics`, a mutex over EXACTLY the read and the write of a run's statistics. Its order: it,
//!   then the store's own lock. It is held during two calls of the store, which bends section 5 of
//!   docs/PORTING.md: a lost count is a lost part of the budget that was spent;
//! - the store. One call of it is atomic: `SqliteSessionStore::with_db` (zc-adapters,
//!   storage/session_store/sqlite_session_store.rs, 440) holds one lock over the whole body.
//!
//! WHAT THE TOKEN OF A REQUEST ENDS: the wait for a place of the limiter, and the agent's turn, whose
//! abort signal it is (with the request's own timeout, which starts just before the turn). WHAT IT
//! CANNOT END: a call of the store, the building of a runtime, the persisting of its session, an
//! `on_event` that does not return, a tool of the turn that ignores its token.
//!
//! THE END OF AN AGENT: `on_event` is taken off its runtime on every way out, a panic included, and the
//! runtime is dropped. Nothing else is ended here, as in the original: not the background work of
//! the agent (read, not probed).
//!
//! WHERE CONTENT GOES: the store holds what the original's holds (prompt, options, arguments, answers,
//! the script's events, an error's message and name) but no stack: the rows' masked stacks are absent
//! here. Nothing logs, and no type of this file has a debug text.
//!
//! KEPT FROM THE ORIGINAL, each by a row unless it says otherwise:
//! - The index of the calls belongs to the instance: `run` goes on with it, `validate` alone sets it to
//!   0. The limit is 1,000 calls (a test, no row).
//! - A "worktree" request and a builder that fails leave their activity as it was created, "queued".
//! - A cancelled run is stored as "failed". The answers carry the trace id of the deps, also where the
//!   options hand in another.
//! - A workflow inside a workflow is always refused.
//!
//! Differences from the TypeScript, by the coordinator's rulings, each shown by a row:
//! - R1: two agents that end together lose no count; in the original the last one wins.
//! - R2: a waiter that is cancelled at the limiter builds no runtime and persists no session; its
//!   activity is stored as failed. The original builds one and starts a turn whose signal is aborted.
//! - R3: a cancel before the run's record stands answers the cancellation and leaves no record. The
//!   original does not look at the signal there and stores a failed run.
//! - R4: an agent the script did not await is ended at the child's end and stored as failed with
//!   [`NOT_AWAITED`]; on a cancel "activity_failed" stands before "workflow_failed". In the original
//!   such an agent runs on.
//! - A panic while an agent runs marks its activity as failed, then its run, and rises on the
//!   caller's thread (a test, no row: a promise knows no panic). Where the store fails then, the
//!   panic rises all the same (read, not tested).
//! - A cancellation is stored with the text of its reason in the port.
//!
//! NO TEST RUNS [`StandingHost`] and [`StandingAgent`], the pass-through to the real runtimes, nor
//! [`ScriptWorkflowRuntime::new`]: read, not tested.
//!
//! Rows: lanes/t23/script_workflow_runtime_probe.out, recorded under node; 24.14.0 is not measured.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Map, Value, json};
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::session_port::{PortError, SessionEventSink};
use zc_contracts::interfaces::session_store_port::{SessionStorePort, SyntheticUserMessageSource};
use zc_contracts::interfaces::shared::{SessionId, TraceId, TurnId, create_session_id};
use zc_contracts::tracing::tracer::{
    CreateChildTraceContextOptions, TraceContext, create_child_trace_context,
};
use zc_contracts::workflow::script::{
    AppendScriptWorkflowEventInput, CreateScriptWorkflowActivityInput, CreateSessionTaskLinkInput,
    FindCachedScriptWorkflowActivityInput, ListScriptWorkflowActivitiesInput,
    ListScriptWorkflowRunsInput, ScriptWorkflowActivityRecord, ScriptWorkflowActivityStatus,
    ScriptWorkflowActivityType, ScriptWorkflowRunRecord, ScriptWorkflowRunStats,
    ScriptWorkflowRunStatus, ScriptWorkflowStorePort, UpdateScriptWorkflowActivityInput,
    UpdateScriptWorkflowRunInput, WorkflowAgentCallInput, WorkflowAgentIsolation,
    workflow_agent_call_input_schema,
};
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::internal_methods::{
    AgentRuntimeCoreMethods, EnsureSessionPersistedOptions, Unsubscribe,
};
use zc_core::runtime::internal_turn_methods::AgentRuntimeTurnMethods;
use zc_core::runtime::types::{ExecuteTurnOptions, RuntimeError};
use zc_json::Maybe;
use zc_rt::{CancelToken, Clock};
use zc_shared::model_selection::ModelSelection;

use super::script_workflow_child_runtime::{
    CreateScriptWorkflowAgentRuntimeInput, ScriptWorkflowAgentRuntimeDeps,
    create_script_workflow_agent_runtime,
};
use super::script_workflow_format::{
    empty_script_workflow_stats, format_script_workflow_list, format_script_workflow_run,
    format_script_workflow_validation, merge_script_workflow_stats,
};
use super::script_workflow_meta::{
    MetaEvaluator, StableValue, WorkflowScriptDocument, read_workflow_script_document, stable_hash,
};
use super::script_workflow_prepare::{PrepareScriptWorkflowRunInput, prepare_script_workflow_run};
use super::script_workflow_process::{
    RunScriptWorkflowChildInput, ScriptWorkflowChildError, ScriptWorkflowChildEvent,
    ScriptWorkflowChildRequest, ScriptWorkflowChildStarter, run_script_workflow_child,
};
use super::script_workflow_utils::{
    WorkflowLimiter, as_script_workflow_store, build_agent_prompt,
    collect_script_workflow_session_stats, merged_signal, parse_structured_response,
    serialize_error,
};
use super::types::{PrepareUserExecutionBoundary, PromptBoundaryOptions};
use super::workflow_default_concurrency::resolve_workflow_default_concurrency;

const MAX_WORKFLOW_AGENT_CALLS: i64 = 1000;
/// Stored for an agent that was still open when its script ended, or when the port ended the child.
const NOT_AWAITED: &str = "The workflow script ended before this agent did";
/// Stored for an agent whose work ended in a panic.
const PANICKED: &str = "The workflow agent ended in an internal error";

type Outcome<T> = Result<T, RuntimeError>;

/// `ScriptWorkflowRuntimeDeps`, with what the original takes from its process.
pub struct ScriptWorkflowRuntimeDeps {
    /// The part of `ScriptWorkflowAgentRuntimeDeps`.
    pub agent: ScriptWorkflowAgentRuntimeDeps,
    /// `prepareUserExecutionBoundary`.
    pub prepare_user_execution_boundary: PrepareUserExecutionBoundary,
    /// `traceContext`.
    pub trace_context: TraceContext,
    /// Starts the child of a run.
    pub starter: Arc<dyn ScriptWorkflowChildStarter>,
    /// Evaluates the meta of a script.
    pub evaluator: Arc<dyn MetaEvaluator>,
    pub clock: Arc<dyn Clock>,
    /// Answers a new UUID.
    pub random_uuid: Arc<dyn Fn() -> String + Send + Sync>,
    /// The number of processors, for the default concurrency.
    pub available_parallelism: i64,
    /// The directory of the process.
    pub process_cwd: String,
}

/// `ScriptWorkflowRunOptions`.
#[derive(Clone, Default)]
pub struct ScriptWorkflowRunOptions {
    /// The options of the boundary; its `abort_signal` is the run's.
    pub boundary: PromptBoundaryOptions,
    /// `onEvent`: gets every event of the run's agents, on their threads.
    pub on_event: Option<Arc<dyn SessionEventSink>>,
}

/// The input of [`ScriptWorkflowRuntime::run`].
#[derive(Clone, Default)]
pub struct ScriptWorkflowRunInput {
    /// `null` and no arguments at all are two things.
    pub args: Maybe<Value>,
    pub resume_from_run_id: Option<String>,
    pub run_id: Option<String>,
    pub script_path: String,
}

/// The answer of `validate` and `list`.
pub struct ScriptWorkflowResponse {
    pub response: String,
    pub trace_id: TraceId,
}

/// The answer of `status`; without a run it names none.
pub struct ScriptWorkflowStatusResponse {
    pub response: String,
    pub run_id: Option<String>,
    pub status: Option<ScriptWorkflowRunStatus>,
    pub trace_id: TraceId,
}

/// The answer of `run` and `resume`.
pub struct ScriptWorkflowRunResponse {
    pub response: String,
    pub run_id: String,
    pub status: ScriptWorkflowRunStatus,
    pub trace_id: TraceId,
}

/// What an agent's turn gave.
struct TurnAnswer {
    response: String,
    trace_id: TraceId,
    turn_id: TurnId,
}

/// What this file uses of the runtime of an agent.
trait WorkflowAgent {
    fn persist(&self, prompt: &str, trace: &TraceContext) -> Outcome<()>;
    fn subscribe(&self, sink: Arc<dyn SessionEventSink>) -> Unsubscribe;
    fn turn(&self, prompt: &str, options: ExecuteTurnOptions) -> Outcome<TurnAnswer>;
    fn model_selection(&self) -> Option<ModelSelection>;
}

/// What this file uses of the parent's runtime, and the builder of an agent's.
trait WorkflowHost: Send + Sync {
    fn persist_parent(&self, text: &str, trace: &TraceContext) -> Outcome<()>;
    fn build_agent(
        &self,
        child_session_id: SessionId,
        request: &WorkflowAgentCallInput,
        trace: &TraceContext,
    ) -> Outcome<Box<dyn WorkflowAgent>>;
}

struct StandingAgent(Arc<AgentRuntime>);

fn persisted_with(trace: &TraceContext) -> Option<EnsureSessionPersistedOptions> {
    Some(EnsureSessionPersistedOptions {
        trace_context: Some(trace.clone()),
    })
}

impl WorkflowAgent for StandingAgent {
    fn persist(&self, prompt: &str, trace: &TraceContext) -> Outcome<()> {
        self.0
            .ensure_session_persisted_for_external_activity(prompt, persisted_with(trace))
    }

    fn subscribe(&self, sink: Arc<dyn SessionEventSink>) -> Unsubscribe {
        self.0.subscribe_events(sink)
    }

    fn turn(&self, prompt: &str, options: ExecuteTurnOptions) -> Outcome<TurnAnswer> {
        let result = self.0.execute_turn(prompt, None, Some(options))?;
        Ok(TurnAnswer {
            response: result.response,
            trace_id: result.trace_id,
            turn_id: result.turn_id,
        })
    }

    fn model_selection(&self) -> Option<ModelSelection> {
        self.0.get_session_model_selection()
    }
}

struct StandingHost(ScriptWorkflowAgentRuntimeDeps);

impl WorkflowHost for StandingHost {
    fn persist_parent(&self, text: &str, trace: &TraceContext) -> Outcome<()> {
        self.0
            .runtime
            .ensure_session_persisted_for_external_activity(text, persisted_with(trace))
    }

    /// No overrides and none of an actor's members, as in the original.
    fn build_agent(
        &self,
        child_session_id: SessionId,
        request: &WorkflowAgentCallInput,
        trace: &TraceContext,
    ) -> Outcome<Box<dyn WorkflowAgent>> {
        let runtime =
            create_script_workflow_agent_runtime(CreateScriptWorkflowAgentRuntimeInput {
                child_session_id,
                deps: &self.0,
                request,
                trace_context: trace.clone(),
                config_overrides: None,
                workflow_submit_port: None,
                workflow_submit_schema: None,
                workflow_escalate_port: None,
                model_request_admission: None,
                interaction_description: None,
                browser_control_port: None,
            })?;
        Ok(Box::new(StandingAgent(runtime)))
    }
}

/// `ScriptWorkflowRuntime`.
pub struct ScriptWorkflowRuntime {
    shared: Arc<Shared>,
}

/// What the threads of a run's requests share.
struct Shared {
    host: Box<dyn WorkflowHost>,
    boundary: PrepareUserExecutionBoundary,
    trace_context: TraceContext,
    starter: Arc<dyn ScriptWorkflowChildStarter>,
    evaluator: Arc<dyn MetaEvaluator>,
    clock: Arc<dyn Clock>,
    random_uuid: Arc<dyn Fn() -> String + Send + Sync>,
    process_cwd: String,
    home: String,
    file_system: Arc<dyn FileSystemPort>,
    session_id: SessionId,
    session_store: Arc<dyn SessionStorePort>,
    /// The session store's own half for script workflows; none where it keeps none.
    workflow_store: Option<Arc<dyn ScriptWorkflowStorePort>>,
    working_directory: String,
    limiter: WorkflowLimiter,
    call_index: AtomicI64,
    statistics: Mutex<()>,
}

impl ScriptWorkflowRuntime {
    pub fn new(deps: ScriptWorkflowRuntimeDeps) -> ScriptWorkflowRuntime {
        let agent = deps.agent;
        let concurrency = resolve_workflow_default_concurrency(deps.available_parallelism);
        ScriptWorkflowRuntime {
            shared: Arc::new(Shared {
                workflow_store: as_script_workflow_store(&agent.session_store),
                boundary: deps.prepare_user_execution_boundary,
                trace_context: deps.trace_context,
                starter: deps.starter,
                evaluator: deps.evaluator,
                clock: deps.clock,
                random_uuid: deps.random_uuid,
                process_cwd: deps.process_cwd,
                home: agent.home_directory.clone(),
                file_system: agent.file_system_port.clone(),
                session_id: agent.session_id.clone(),
                session_store: agent.session_store.clone(),
                working_directory: agent.working_directory.clone(),
                limiter: WorkflowLimiter::new(usize::try_from(concurrency).unwrap_or(1)),
                call_index: AtomicI64::new(0),
                statistics: Mutex::new(()),
                host: Box::new(StandingHost(agent)),
            }),
        }
    }

    /// `validate`: reads the script and its meta. It sets the index of the calls back to 0.
    pub fn validate(
        &self,
        script_path: &str,
        cancel: &CancelToken,
    ) -> Outcome<ScriptWorkflowResponse> {
        let shared = &self.shared;
        let document = shared.read(script_path, &shared.trace_context, cancel)?;
        shared.call_index.store(0, Ordering::SeqCst);
        Ok(shared.response(format_script_workflow_validation(
            &document.meta,
            &document.hash,
            &document.path,
        )))
    }

    /// `list`: the runs of the working directory, 20 where no limit is given. No cancel token: the
    /// store's methods take none.
    pub fn list(&self, limit: Option<i64>) -> Outcome<ScriptWorkflowResponse> {
        let runs = self.shared.runs(limit.unwrap_or(20))?;
        Ok(self.shared.response(format_script_workflow_list(&runs)))
    }

    /// `status`: one run, or the first of the working directory where no id is given. No cancel
    /// token, as `list`.
    pub fn status(&self, run_id: Option<&str>) -> Outcome<ScriptWorkflowStatusResponse> {
        let shared = &self.shared;
        let trace_id = shared.trace_context.trace_id.clone();
        let run = match run_id.filter(|id| !id.is_empty()) {
            Some(id) => shared.store()?.get_script_workflow_run(id)?,
            None => shared.runs(1)?.into_iter().next(),
        };
        let Some(run) = run else {
            return Ok(ScriptWorkflowStatusResponse {
                response: "No workflow run found.".to_string(),
                run_id: None,
                status: None,
                trace_id,
            });
        };
        Ok(ScriptWorkflowStatusResponse {
            response: shared.formatted(&run)?,
            status: Some(run.status),
            run_id: Some(run.id),
            trace_id,
        })
    }

    /// `run`: runs a script to its end. A script that fails is an answer, not an error.
    pub fn run(
        &self,
        input: ScriptWorkflowRunInput,
        options: Option<&ScriptWorkflowRunOptions>,
    ) -> Outcome<ScriptWorkflowRunResponse> {
        let shared = &self.shared;
        (shared.boundary)(options.map(|options| &options.boundary))?;
        let options = options.cloned().unwrap_or_default();
        let cancel = options.boundary.abort_signal.clone().unwrap_or_default();
        let trace = options.boundary.trace_context.as_ref();
        let trace = trace.unwrap_or(&shared.trace_context);
        cancel.check()?;
        let document = shared.read(&input.script_path, trace, &cancel)?;
        let text = format!("/workflow run {}", document.path);
        shared.host.persist_parent(&text, trace)?;
        cancel.check()?;
        let store = shared.store()?;
        let run = prepare_script_workflow_run(PrepareScriptWorkflowRunInput {
            args: input.args.clone(),
            document: &document,
            parent_session_id: shared.session_id.clone(),
            resume_from_run_id: input.resume_from_run_id.as_deref(),
            run_id: input.run_id,
            store: store.as_ref(),
            working_directory: &shared.working_directory,
            home: &shared.home,
            cwd: &shared.process_cwd,
            random_uuid: shared.random_uuid.as_ref(),
        })?;
        let started = json!({ "scriptPath": document.path });
        shared.append_event(&run.id, "workflow_started", Maybe::Value(started))?;
        let failed = |error: &RuntimeError| -> Outcome<()> {
            let failure = serialize_error(&port_error(error));
            store.update_script_workflow_run(UpdateScriptWorkflowRunInput {
                completed_at: Maybe::Value(shared.clock.wall_ms()),
                failure: Maybe::Value(failure.clone()),
                status: Some(ScriptWorkflowRunStatus::Failed),
                ..run_update(&run.id)
            })?;
            shared.append_event(&run.id, "workflow_failed", Maybe::Value(failure))
        };
        match catch_unwind(AssertUnwindSafe(|| {
            shared.run_child(&run, input.args, &document, &options, &cancel)
        })) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => failed(&error)?,
            Err(panic) => {
                // The panic is what the caller gets, also where the store fails now.
                let text = "The workflow run ended in an internal error";
                let _ = failed(&RuntimeError::new(text));
                resume_unwind(panic);
            }
        }
        let run = store.get_script_workflow_run(&run.id)?.unwrap_or(run);
        Ok(ScriptWorkflowRunResponse {
            response: shared.formatted(&run)?,
            run_id: run.id,
            status: run.status,
            trace_id: shared.trace_context.trace_id.clone(),
        })
    }

    /// `resume`: runs the script of an earlier run again, with its arguments.
    pub fn resume(
        &self,
        run_id: &str,
        options: Option<&ScriptWorkflowRunOptions>,
    ) -> Outcome<ScriptWorkflowRunResponse> {
        let run = self.shared.store()?.get_script_workflow_run(run_id)?;
        let run =
            run.ok_or_else(|| RuntimeError::new(format!("Workflow run not found: {run_id}")))?;
        let script_path = run.script_path.filter(|path| !path.is_empty());
        let script_path = script_path.ok_or_else(|| {
            RuntimeError::new(format!("Workflow run has no script path: {run_id}"))
        })?;
        let input = ScriptWorkflowRunInput {
            args: run.args,
            resume_from_run_id: Some(run_id.to_string()),
            run_id: None,
            script_path,
        };
        self.run(input, options)
    }
}

impl Shared {
    fn store(&self) -> Outcome<Arc<dyn ScriptWorkflowStorePort>> {
        self.workflow_store.clone().ok_or_else(|| {
            RuntimeError::new("Script workflow store is not available for this session store.")
        })
    }

    fn response(&self, response: String) -> ScriptWorkflowResponse {
        ScriptWorkflowResponse {
            response,
            trace_id: self.trace_context.trace_id.clone(),
        }
    }

    fn runs(&self, limit: i64) -> Outcome<Vec<ScriptWorkflowRunRecord>> {
        let input = ListScriptWorkflowRunsInput {
            cwd: Some(self.working_directory.clone()),
            limit: Some(limit),
            statuses: None,
        };
        Ok(self.store()?.list_script_workflow_runs(Some(input))?)
    }

    fn formatted(&self, run: &ScriptWorkflowRunRecord) -> Outcome<String> {
        let input = ListScriptWorkflowActivitiesInput {
            run_id: run.id.clone(),
        };
        let activities = self.store()?.list_script_workflow_activities(input)?;
        Ok(format_script_workflow_run(run, &activities))
    }

    fn read(
        &self,
        script_path: &str,
        trace: &TraceContext,
        cancel: &CancelToken,
    ) -> Outcome<WorkflowScriptDocument> {
        Ok(read_workflow_script_document(
            self.file_system.as_ref(),
            self.evaluator.as_ref(),
            script_path,
            &self.process_cwd,
            trace,
            cancel,
        )?)
    }

    fn append_event(&self, run_id: &str, type_: &str, payload: Maybe<Value>) -> Outcome<()> {
        self.store()?
            .append_script_workflow_event(AppendScriptWorkflowEventInput {
                activity_id: None,
                id: format!("workflow_event_{}", (self.random_uuid)()),
                payload,
                phase: None,
                run_id: run_id.to_string(),
                type_: type_.to_string(),
            })?;
        Ok(())
    }

    /// The `try` of `run`: the child, from "running" to "completed".
    fn run_child(
        self: &Arc<Self>,
        run: &ScriptWorkflowRunRecord,
        args: Maybe<Value>,
        document: &WorkflowScriptDocument,
        options: &ScriptWorkflowRunOptions,
        cancel: &CancelToken,
    ) -> Outcome<()> {
        let store = self.store()?;
        store.update_script_workflow_run(UpdateScriptWorkflowRunInput {
            started_at: Maybe::Value(self.clock.wall_ms()),
            status: Some(ScriptWorkflowRunStatus::Running),
            ..run_update(&run.id)
        })?;
        let args = match (args, &run.args) {
            (Maybe::Value(args), _) => Some(args),
            (_, Maybe::Value(args)) => Some(args.clone()),
            (_, Maybe::Null) => Some(Value::Null),
            (_, Maybe::Absent) => None,
        };
        let handle_request = {
            let (shared, run, on_event) = (self.clone(), run.clone(), options.on_event.clone());
            let caller = cancel.clone();
            Arc::new(
                move |request: ScriptWorkflowChildRequest, token: &CancelToken| {
                    let call = Call {
                        shared: &shared,
                        run_id: &run.id,
                        on_event: on_event.as_ref(),
                        caller: &caller,
                        token,
                    };
                    call.answer(request).map_err(|error| error.message())
                },
            )
        };
        let result = run_script_workflow_child(
            self.starter.as_ref(),
            RunScriptWorkflowChildInput {
                args,
                budget_total: run.budget_total.map(|total| total as f64),
                document,
                handle_event: &mut |event| {
                    let done = self.handle_event(&run.id, event);
                    done.map_err(|error| error.message())
                },
                handle_request,
                working_directory: &self.working_directory,
            },
            cancel,
        );
        let result = result.map_err(|error| match error {
            ScriptWorkflowChildError::Cancelled(reason) => RuntimeError::Cancelled(reason),
            ScriptWorkflowChildError::Failed { message, .. } => RuntimeError::new(message),
        })?;
        store.update_script_workflow_run(UpdateScriptWorkflowRunInput {
            completed_at: Maybe::Value(self.clock.wall_ms()),
            status: Some(ScriptWorkflowRunStatus::Completed),
            ..run_update(&run.id)
        })?;
        let value = result.value.map(|value| ("result".to_string(), value));
        let payload = Value::Object(value.into_iter().collect::<Map<_, _>>());
        self.append_event(&run.id, "workflow_completed", Maybe::Value(payload))
    }

    /// `handleChildEvent`: one or two calls of the store, on the thread that reads the child.
    fn handle_event(&self, run_id: &str, event: ScriptWorkflowChildEvent) -> Outcome<()> {
        let type_ = event.type_.as_deref().unwrap_or("undefined");
        let title = event
            .payload
            .as_ref()
            .and_then(|payload| payload.get("title"));
        if let ("phase", Some(Value::String(title))) = (type_, title) {
            self.store()?
                .update_script_workflow_run(UpdateScriptWorkflowRunInput {
                    current_phase: Maybe::Value(title.clone()),
                    ..run_update(run_id)
                })?;
        }
        let payload = match event.payload {
            None => Maybe::Absent,
            Some(Value::Null) => Maybe::Null,
            Some(payload) => Maybe::Value(payload),
        };
        self.append_event(run_id, &format!("script_{type_}"), payload)
    }

    /// `addRunStats`, whose read and write no other agent of this instance comes between.
    fn add_run_stats(&self, run_id: &str, delta: &ScriptWorkflowRunStats) -> Outcome<()> {
        let store = self.store()?;
        let _alone = self
            .statistics
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let run = store.get_script_workflow_run(run_id)?;
        let spent = run.as_ref().map_or(0, |run| run.budget_spent);
        let current = run
            .and_then(|run| run.stats)
            .unwrap_or_else(empty_script_workflow_stats);
        store.update_script_workflow_run(UpdateScriptWorkflowRunInput {
            budget_spent: Some(spent.saturating_add(delta.tokens.total)),
            stats: Some(merge_script_workflow_stats(&current, delta)),
            ..run_update(run_id)
        })?;
        Ok(())
    }

    /// The next index of a call, or the refusal of the call behind the last one.
    fn next_call_index(&self) -> Outcome<i64> {
        let raised = self
            .call_index
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |index| {
                (index < MAX_WORKFLOW_AGENT_CALLS).then_some(index + 1)
            });
        raised.map(|index| index + 1).map_err(|_| {
            RuntimeError::new(format!(
                "Workflow agent call limit exceeded: {MAX_WORKFLOW_AGENT_CALLS}"
            ))
        })
    }
}

/// One request of a run's child, on its own thread.
struct Call<'a> {
    shared: &'a Shared,
    run_id: &'a str,
    on_event: Option<&'a Arc<dyn SessionEventSink>>,
    /// The token of the run's caller.
    caller: &'a CancelToken,
    /// The token of this request: cancelled with the caller's, and at the child's end.
    token: &'a CancelToken,
}

impl Call<'_> {
    /// `handleChildRequest`; none is `undefined`.
    fn answer(&self, request: ScriptWorkflowChildRequest) -> Outcome<Option<Value>> {
        match request.type_.as_deref() {
            Some("agent") => {
                let schema = workflow_agent_call_input_schema();
                let input = zc_schema::zod3::parse_opt(&schema, request.payload.as_ref())
                    .map_err(PortError::from)?;
                let input = zc_schema::typed::from_value(input.unwrap_or_default())
                    .map_err(PortError::from)?;
                self.run_agent(&input).map(Some)
            }
            Some("workflow") => Err(RuntimeError::new(
                "Nested workflow() is reserved for a later workflow runtime version.",
            )),
            other => Err(RuntimeError::new(format!(
                "Unknown workflow child request: {}",
                other.unwrap_or("undefined")
            ))),
        }
    }

    fn run_agent(&self, input: &WorkflowAgentCallInput) -> Outcome<Value> {
        let shared = self.shared;
        let call_index = shared.next_call_index()?;
        let call_path = input.call_path.clone();
        let call_path = call_path.unwrap_or_else(|| format!("root/agent{call_index}"));
        let opts = input.opts.as_ref();
        let phase = opts.and_then(|opts| opts.phase.clone());
        let phase = phase.or_else(|| input.phase.clone());
        let options = serde_json::to_value(opts)
            .map_err(|_| RuntimeError::new("The options of a workflow agent are no JSON"))?;
        let input_hash = stable_hash(&StableValue::Object(vec![
            (
                "opts",
                opts.map_or(StableValue::Undefined, |_| StableValue::Json(&options)),
            ),
            (
                "phase",
                phase
                    .as_deref()
                    .map_or(StableValue::Undefined, StableValue::Text),
            ),
            ("prompt", StableValue::Text(&input.prompt)),
        ]))?;
        let store = shared.store()?;
        let cached =
            store.find_cached_script_workflow_activity(FindCachedScriptWorkflowActivityInput {
                call_path: call_path.clone(),
                input_hash: input_hash.clone(),
                run_id: self.run_id.to_string(),
            })?;
        if let Some(cached) = cached
            && let Some(result) = cached.result.value().filter(is_truthy)
        {
            let payload = json!({ "activityId": cached.id });
            shared.append_event(self.run_id, "activity_cached", Maybe::Value(payload))?;
            // The child unwraps `value` and reads the statistics from the envelope.
            return Ok(result);
        }
        let activity =
            store.create_script_workflow_activity(CreateScriptWorkflowActivityInput {
                call_index,
                call_path,
                id: format!("activity_{}", (shared.random_uuid)()),
                input_hash,
                label: opts.and_then(|opts| opts.label.clone()),
                opts: input.opts.clone(),
                parent_activity_id: None,
                phase,
                prompt: Some(input.prompt.clone()),
                run_id: self.run_id.to_string(),
                status: None,
                type_: ScriptWorkflowActivityType::Agent,
            })?;
        let ran = shared
            .limiter
            .run(self.token, || self.run_live_agent(&activity, input));
        match ran {
            Ok(outcome) => outcome,
            Err(cancelled) => Err(self.failed(&activity, cancelled.into())?),
        }
    }

    fn run_live_agent(
        &self,
        activity: &ScriptWorkflowActivityRecord,
        input: &WorkflowAgentCallInput,
    ) -> Outcome<Value> {
        let shared = self.shared;
        let isolation = input.opts.as_ref().and_then(|opts| opts.isolation.as_ref());
        if let Some(WorkflowAgentIsolation::Worktree) = isolation {
            return Err(RuntimeError::new(
                "workflow agent isolation 'worktree' is not implemented yet.",
            ));
        }
        let started_at = shared.clock.wall_ms();
        let child = create_session_id(Some(&format!("workflow_{}", activity.id)));
        let attributes = [
            ("parentSessionId", shared.session_id.as_str()),
            ("workflowActivityId", &activity.id),
            ("workflowRunId", self.run_id),
        ];
        let attributes = attributes.map(|(name, id)| (name.to_string(), Value::from(id)));
        let trace = create_child_trace_context(
            &shared.trace_context,
            CreateChildTraceContextOptions {
                attributes: Some(attributes.into_iter().collect()),
                session_id: Some(child.clone()),
                ..Default::default()
            },
        );
        let agent = shared.host.build_agent(child.clone(), input, &trace)?;
        let live = LiveAgent {
            agent: agent.as_ref(),
            activity,
            input,
            child,
            trace,
            started_at,
        };
        let mut unsubscribe = None;
        let outcome = catch_unwind(AssertUnwindSafe(|| self.turn(&live, &mut unsubscribe)));
        let outcome = match outcome {
            Ok(Ok(value)) => Ok(Ok(value)),
            Ok(Err(error)) => Ok(self.failed(activity, error).and_then(Err)),
            Err(panic) => {
                // The panic is what the caller gets, also where the store fails now.
                let _ = self.failed(activity, RuntimeError::new(PANICKED));
                Err(panic)
            }
        };
        if let Some(unsubscribe) = unsubscribe {
            unsubscribe();
        }
        outcome.unwrap_or_else(|panic| resume_unwind(panic))
    }

    /// The `try` of `runLiveAgent`: from the persisted session to the completed activity.
    fn turn(&self, live: &LiveAgent<'_>, unsubscribe: &mut Option<Unsubscribe>) -> Outcome<Value> {
        let (shared, activity) = (self.shared, live.activity);
        let store = shared.store()?;
        let opts = live.input.opts.as_ref();
        let prompt = build_agent_prompt(live.input);
        // The activity's child session refers to a stored session, so it is linked after this.
        live.agent.persist(&prompt, &live.trace)?;
        store.update_script_workflow_activity(UpdateScriptWorkflowActivityInput {
            child_session_id: Maybe::Value(live.child.clone()),
            started_at: Maybe::Value(live.started_at),
            status: Some(ScriptWorkflowActivityStatus::Running),
            ..activity_update(&activity.id)
        })?;
        let named = json!({ "activityId": activity.id });
        shared.append_event(self.run_id, "activity_started", Maybe::Value(named.clone()))?;
        *unsubscribe = self.on_event.map(|sink| live.agent.subscribe(sink.clone()));
        let timeout = opts.and_then(|opts| opts.timeout_ms);
        // The guard holds the deadline until the turn has ended.
        let (signal, _deadline) = merged_signal(self.token, timeout, shared.clock.as_ref())?;
        let options = ExecuteTurnOptions {
            base: zc_core::runtime::types::ExecuteTurnOptionsBase {
                abort_signal: Some(signal),
                input_source: Some(SyntheticUserMessageSource::Subagent),
                trace_context: Some(live.trace.clone()),
                ..Default::default()
            },
            ..Default::default()
        };
        let answer = live.agent.turn(&prompt, options)?;
        let stats = collect_script_workflow_session_stats(
            shared.session_store.as_ref(),
            &live.child,
            empty_script_workflow_stats,
        )?;
        let value = match opts.and_then(|opts| opts.schema.as_ref()) {
            Some(_) => parse_structured_response(&answer.response)?,
            None => Value::from(answer.response.as_str()),
        };
        let result = json!({
            "response": answer.response,
            "stats": stats,
            "traceId": answer.trace_id,
            "turnId": answer.turn_id,
            "value": value,
        });
        store.update_script_workflow_activity(UpdateScriptWorkflowActivityInput {
            completed_at: Maybe::Value(shared.clock.wall_ms()),
            result: Maybe::Value(result.clone()),
            status: Some(ScriptWorkflowActivityStatus::Completed),
            ..activity_update(&activity.id)
        })?;
        let selection = live.agent.model_selection();
        store.create_session_task_link(CreateSessionTaskLinkInput {
            activity_id: Some(activity.id.clone()),
            agent_type: opts.and_then(|opts| opts.agent_type.clone()),
            child_session_id: live.child.clone(),
            depth: None,
            id: format!("tasklink_{}", (shared.random_uuid)()),
            label: opts.and_then(|opts| opts.label.clone()),
            model: selection.map(|model| format!("{}/{}", model.provider_id, model.model_id)),
            parent_link_id: None,
            parent_session_id: Some(shared.session_id.clone()),
            path: activity.call_path.clone(),
            phase: activity.phase.clone(),
            role: "workflow_agent".to_string(),
            root_workflow_run_id: Some(self.run_id.to_string()),
            status: "completed".to_string(),
        })?;
        shared.add_run_stats(self.run_id, &stats)?;
        shared.append_event(self.run_id, "activity_completed", Maybe::Value(named))?;
        // The envelope goes over the wire to the child; the script gets its `value`.
        Ok(result)
    }

    /// The `catch` of `runLiveAgent`: stores the failure and gives the error to answer with. An
    /// error of the store takes its place.
    fn failed(
        &self,
        activity: &ScriptWorkflowActivityRecord,
        error: RuntimeError,
    ) -> Outcome<RuntimeError> {
        let shared = self.shared;
        let ended = self.token.is_cancelled() && !self.caller.is_cancelled();
        let error = if ended && error.name() == "AbortError" {
            RuntimeError::named("AbortError", NOT_AWAITED)
        } else {
            error
        };
        let stored = serialize_error(&port_error(&error));
        shared
            .store()?
            .update_script_workflow_activity(UpdateScriptWorkflowActivityInput {
                completed_at: Maybe::Value(shared.clock.wall_ms()),
                error: Maybe::Value(stored.clone()),
                status: Some(ScriptWorkflowActivityStatus::Failed),
                ..activity_update(&activity.id)
            })?;
        let mut stats = empty_script_workflow_stats();
        stats.agent_calls = 1;
        stats.failed_agent_calls = 1;
        shared.add_run_stats(self.run_id, &stats)?;
        let payload = json!({ "activityId": activity.id, "error": stored });
        shared.append_event(self.run_id, "activity_failed", Maybe::Value(payload))?;
        Ok(error)
    }
}

/// An agent whose runtime is built.
struct LiveAgent<'a> {
    agent: &'a dyn WorkflowAgent,
    activity: &'a ScriptWorkflowActivityRecord,
    input: &'a WorkflowAgentCallInput,
    child: SessionId,
    trace: TraceContext,
    started_at: i64,
}

fn run_update(id: &str) -> UpdateScriptWorkflowRunInput {
    UpdateScriptWorkflowRunInput {
        budget_spent: None,
        completed_at: Maybe::Absent,
        current_phase: Maybe::Absent,
        failure: Maybe::Absent,
        id: id.to_string(),
        started_at: Maybe::Absent,
        stats: None,
        status: None,
    }
}

fn activity_update(id: &str) -> UpdateScriptWorkflowActivityInput {
    UpdateScriptWorkflowActivityInput {
        child_session_id: Maybe::Absent,
        completed_at: Maybe::Absent,
        error: Maybe::Absent,
        id: id.to_string(),
        result: Maybe::Absent,
        started_at: Maybe::Absent,
        status: None,
    }
}

/// The error in the form that [`serialize_error`] stores and that a port answers.
pub(super) fn port_error(error: &RuntimeError) -> PortError {
    match error {
        RuntimeError::Cancelled(reason) => PortError::Cancelled(reason.clone()),
        RuntimeError::Thrown(thrown) => PortError::named(&thrown.name, &thrown.message),
    }
}

/// Whether JavaScript takes a JSON value for true.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, VecDeque};
    use std::io::{self, Write};
    use std::sync::Condvar;
    use std::time::Duration;

    use serde::de::DeserializeOwned;
    use zc_adapters::storage::session_store::session_store::SqliteSessionStoreOptions;
    use zc_adapters::storage::session_store::sqlite_session_store::SqliteSessionStore;
    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::interfaces::file_system_port::*;
    use zc_contracts::workflow::script::*;
    use zc_libs::codec::base64url_encode;
    use zc_rt::child::{ChildEvent, ChildOutput};
    use zc_rt::{CancelReason, FakeClock, RtResult};

    use super::super::script_workflow_process::StartedScriptWorkflowChild;
    use super::*;

    /// No wait of these tests is longer.
    const LIMIT: Duration = Duration::from_secs(20);
    const SCRIPT: &str =
        "export const meta = {\"name\":\"Demo\",\"description\":\"A demo\"};\nreturn 1;";

    fn typed<T: DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("the shape of its type")
    }

    #[derive(Default)]
    struct Ledger {
        /// Every call of a double, as the rows write them.
        calls: Vec<Value>,
        /// The answers to the child's requests, by the number of the request.
        replies: BTreeMap<usize, Value>,
        runs: Vec<Value>,
        activities: Vec<Value>,
        uuids: usize,
        killed: bool,
    }

    impl Ledger {
        fn count(&self, method: &str) -> usize {
            self.calls.iter().filter(|call| call[0] == method).count()
        }
    }

    /// Everything that the doubles of one row share.
    struct World {
        input: Value,
        op: Mutex<Value>,
        ledger: Mutex<Ledger>,
        changed: Condvar,
        /// The caller's token.
        cancel: CancelToken,
        sessions: Arc<dyn SessionStorePort>,
        /// Called after a call of the store was written down and before it answers.
        in_store: Mutex<Option<InStore>>,
    }

    type InStore = Arc<dyn Fn(&str, &Value) + Send + Sync>;

    #[derive(Clone)]
    struct Double(Arc<World>);

    impl World {
        fn change<T>(&self, work: impl FnOnce(&mut Ledger) -> T) -> T {
            let mut ledger = self.ledger.lock().unwrap_or_else(PoisonError::into_inner);
            let answer = work(&mut ledger);
            self.changed.notify_all();
            answer
        }

        fn tell(&self, method: &str, input: Value) {
            self.change(|ledger| ledger.calls.push(json!([method, input])));
        }

        /// Waits until the ledger is as asked.
        fn until(&self, what: &str, ready: impl Fn(&Ledger) -> bool) {
            let ledger = self.ledger.lock().unwrap_or_else(PoisonError::into_inner);
            let (_ledger, wait) = self
                .changed
                .wait_timeout_while(ledger, LIMIT, |ledger| !ready(ledger))
                .unwrap_or_else(PoisonError::into_inner);
            assert!(!wait.timed_out(), "the limit of a wait: {what}");
        }

        fn stored(&self, method: &str, input: &Value) -> Result<(), PortError> {
            let nth = self.change(|ledger| {
                ledger.calls.push(json!([method, input]));
                ledger.count(method)
            });
            let hook = self.in_store.lock().expect("the hook").clone();
            if let Some(hook) = hook {
                hook(method, input);
            }
            let fails = self.input["fails"].as_array().into_iter().flatten();
            match fails.clone().any(|one| one[0] == method && one[1] == nth) {
                true => Err(PortError::failed("the store is down")),
                false => Ok(()),
            }
        }
    }

    /// Lays the members of an update over the record with its id.
    fn laid<T: DeserializeOwned>(records: &mut [Value], update: Value) -> T {
        let found = records
            .iter_mut()
            .find(|record| record["id"] == update["id"]);
        let record = found.expect("a record to update");
        for (name, value) in update.as_object().expect("an update") {
            record[name] = value.clone();
        }
        typed(record.clone())
    }

    /// A new record: what every one has, and the input over it.
    fn made<T: DeserializeOwned>(records: &mut Vec<Value>, base: Value, input: Value) -> T {
        records.push(base);
        let (id, last) = (input["id"].clone(), records.len() - 1);
        records[last]["id"] = id;
        laid(records, input)
    }

    impl ScriptWorkflowStorePort for Double {
        fn append_script_workflow_event(
            &self,
            input: AppendScriptWorkflowEventInput,
        ) -> Result<ScriptWorkflowEventRecord, PortError> {
            let mut event = json!(input);
            self.0.stored("appendScriptWorkflowEvent", &event)?;
            event["createdAt"] = json!(5000);
            event["sequence"] = json!(1);
            Ok(typed(event))
        }
        fn create_script_workflow_activity(
            &self,
            input: CreateScriptWorkflowActivityInput,
        ) -> Result<ScriptWorkflowActivityRecord, PortError> {
            let input = json!(input);
            self.0.stored("createScriptWorkflowActivity", &input)?;
            let base =
                json!({ "attempt": 1, "createdAt": 5000, "status": "queued", "updatedAt": 5000 });
            Ok(self.0.change(|it| made(&mut it.activities, base, input)))
        }
        fn create_script_workflow_run(
            &self,
            input: CreateScriptWorkflowRunInput,
        ) -> Result<ScriptWorkflowRunRecord, PortError> {
            let input = json!(input);
            self.0.stored("createScriptWorkflowRun", &input)?;
            let base = json!({
                "budgetSpent": 0, "createdAt": 5000, "kind": "script", "status": "pending",
                "updatedAt": 5000,
            });
            Ok(self.0.change(|it| made(&mut it.runs, base, input)))
        }
        fn create_session_task_link(
            &self,
            input: CreateSessionTaskLinkInput,
        ) -> Result<SessionTaskLinkRecord, PortError> {
            let mut link = json!(input);
            self.0.stored("createSessionTaskLink", &link)?;
            for name in ["createdAt", "updatedAt", "depth"] {
                link[name] = json!(1);
            }
            Ok(typed(link))
        }
        fn find_cached_script_workflow_activity(
            &self,
            input: FindCachedScriptWorkflowActivityInput,
        ) -> Result<Option<ScriptWorkflowActivityRecord>, PortError> {
            self.0
                .stored("findCachedScriptWorkflowActivity", &json!(input))?;
            let cached = self.0.input["seed"]["cached"].get(&input.call_path);
            Ok(cached.cloned().map(typed))
        }
        fn get_script_workflow_run(
            &self,
            run_id: &str,
        ) -> Result<Option<ScriptWorkflowRunRecord>, PortError> {
            let run = self.0.change(|it| {
                let run = it.runs.iter().find(|run| run["id"] == run_id);
                run.cloned()
            });
            self.0.stored("getScriptWorkflowRun", &json!(run_id))?;
            Ok(run.map(typed))
        }
        fn list_script_workflow_activities(
            &self,
            input: ListScriptWorkflowActivitiesInput,
        ) -> Result<Vec<ScriptWorkflowActivityRecord>, PortError> {
            self.0
                .stored("listScriptWorkflowActivities", &json!(input))?;
            let all = self.0.change(|it| it.activities.clone());
            let of_run = all.into_iter().filter(|one| one["runId"] == *input.run_id);
            Ok(of_run.map(typed).collect())
        }
        fn list_script_workflow_events(
            &self,
            _: ListScriptWorkflowEventsInput,
        ) -> Result<Vec<ScriptWorkflowEventRecord>, PortError> {
            unreachable!("no event is read")
        }
        fn list_script_workflow_runs(
            &self,
            input: Option<ListScriptWorkflowRunsInput>,
        ) -> Result<Vec<ScriptWorkflowRunRecord>, PortError> {
            let input = input.expect("a filter");
            self.0.stored("listScriptWorkflowRuns", &json!(input))?;
            let runs = self.0.change(|it| it.runs.clone());
            let limit = input.limit.expect("a limit") as usize;
            Ok(runs.into_iter().take(limit).map(typed).collect())
        }
        fn upsert_script_workflow_definition(
            &self,
            input: UpsertScriptWorkflowDefinitionInput,
        ) -> Result<ScriptWorkflowDefinitionRecord, PortError> {
            let mut definition = json!(input);
            self.0
                .stored("upsertScriptWorkflowDefinition", &definition)?;
            for name in ["timeCreated", "timeUpdated"] {
                definition[name] = json!(5000);
            }
            for name in ["enabled", "trusted"] {
                definition[name] = json!(true);
            }
            Ok(typed(definition))
        }
        fn update_script_workflow_activity(
            &self,
            input: UpdateScriptWorkflowActivityInput,
        ) -> Result<ScriptWorkflowActivityRecord, PortError> {
            let input = json!(input);
            self.0.stored("updateScriptWorkflowActivity", &input)?;
            Ok(self.0.change(|it| laid(&mut it.activities, input)))
        }
        fn update_script_workflow_run(
            &self,
            input: UpdateScriptWorkflowRunInput,
        ) -> Result<ScriptWorkflowRunRecord, PortError> {
            let input = json!(input);
            self.0.stored("updateScriptWorkflowRun", &input)?;
            Ok(self.0.change(|it| laid(&mut it.runs, input)))
        }
    }

    fn trace_told(trace: &TraceContext) -> Value {
        let mut told = json!({ "traceId": trace.trace_id });
        if let Some(id) = &trace.session_id {
            told["sessionId"] = json!(id);
        }
        if let Some(attributes) = &trace.attributes {
            told["attributes"] = json!(attributes);
        }
        told
    }

    /// Fails where the member of `how` holds a text.
    fn fails(how: &Value, name: &str) -> Outcome<()> {
        how[name]
            .as_str()
            .map_or(Ok(()), |text| Err(RuntimeError::new(text)))
    }

    impl WorkflowHost for Double {
        fn persist_parent(&self, text: &str, trace: &TraceContext) -> Outcome<()> {
            let told = json!({ "text": text, "trace": trace.trace_id });
            self.0.tell("parent persist", told);
            fails(&self.0.input, "parentThrows")
        }

        fn build_agent(
            &self,
            child: SessionId,
            request: &WorkflowAgentCallInput,
            trace: &TraceContext,
        ) -> Outcome<Box<dyn WorkflowAgent>> {
            let told = json!({
                "childSessionId": child, "request": request, "trace": trace_told(trace),
            });
            self.0.tell("build", told);
            // The id of the trace's span is one of the original's UUIDs; the port's has a source of
            // its own (zc-contracts, tracing/tracer.rs).
            self.0.change(|ledger| ledger.uuids += 1);
            let how = self.0.input["agents"][&request.prompt].clone();
            fails(&how, "buildThrows")?;
            Ok(Box::new(AgentDouble {
                world: self.0.clone(),
                child,
                how,
                sink: Mutex::new(None),
            }))
        }
    }

    struct AgentDouble {
        world: Arc<World>,
        child: SessionId,
        how: Value,
        sink: Mutex<Option<Arc<dyn SessionEventSink>>>,
    }

    impl AgentDouble {
        /// Lays the row's messages into the store of sessions, as the agent's own.
        fn save_messages(&self) {
            let sessions = &self.world.sessions;
            let messages = self.world.input["messages"].as_array();
            let Some(messages) = messages else { return };
            sessions
                .create_session(&typed(json!({
                    "id": self.child, "projectID": "proj_1", "slug": "s", "directory": "/work",
                    "title": "T", "version": "0.1.0", "time": { "created": 5 },
                })))
                .expect("a session");
            for (at, message) in messages.iter().enumerate() {
                let id = format!("msg_{at}_{}", self.child);
                let info = typed(json!({
                    "id": id, "sessionID": self.child, "role": "assistant",
                    "time": { "created": 6, "completed": 7 }, "parentID": "msg_x",
                    "mode": "build", "agent": "build", "path": { "cwd": "/work", "root": "/work" },
                    "cost": 0.5, "tokens": message["info"]["tokens"],
                }));
                sessions.save_message(&info, None).expect("a message");
                let part = typed(json!({
                    "id": format!("prt_{id}"), "sessionID": self.child, "messageID": id,
                    "type": "tool", "callID": "c", "tool": "Read",
                    "state": { "status": "pending", "input": {}, "raw": "" },
                }));
                sessions.save_part(&part, None).expect("a part");
            }
        }
    }

    impl WorkflowAgent for AgentDouble {
        fn persist(&self, prompt: &str, trace: &TraceContext) -> Outcome<()> {
            let told = json!({
                "childSessionId": self.child, "prompt": prompt, "trace": trace_told(trace),
            });
            self.world.tell("persist", told);
            fails(&self.how, "persistThrows")
        }

        fn subscribe(&self, sink: Arc<dyn SessionEventSink>) -> Unsubscribe {
            let told = json!({ "childSessionId": self.child });
            self.world.tell("subscribe", told.clone());
            *self.sink.lock().expect("the sink") = Some(sink);
            let world = self.world.clone();
            Box::new(move || world.tell("unsubscribe", told))
        }

        fn turn(&self, prompt: &str, options: ExecuteTurnOptions) -> Outcome<TurnAnswer> {
            let signal = options.abort_signal.clone().expect("a signal");
            self.save_messages();
            let told = json!({
                "childSessionId": self.child, "prompt": prompt, "attachments": false,
                "options": { "inputSource": options.input_source },
                "signal": if signal.is_cancelled() { "aborted" } else { "open" },
                "trace": trace_told(options.trace_context.as_ref().expect("a trace")),
            });
            self.world.tell("turn", told);
            let sink = self.sink.lock().expect("the sink").clone();
            for at in 0..self.how["events"].as_u64().unwrap_or(0) {
                sink.as_ref()
                    .expect("a sink")
                    .on_session_event(&SessionEvent {
                        id: format!("event_{at}"),
                        session_id: self.child.clone(),
                        turn_id: None,
                        type_: SessionEventType::PermissionRequested,
                        timestamp: 0,
                        trace_id: "trace_1".to_string(),
                        sequence_number: 1,
                        payload: json!({}),
                    });
            }
            if self.how["waits"] == true || self.how["untilCancelled"] == true {
                assert!(signal.wait(LIMIT), "the limit of an agent's wait");
            }
            signal.check()?;
            fails(&self.how, "throws")?;
            Ok(TurnAnswer {
                response: self.how["response"].as_str().unwrap_or("done").to_string(),
                trace_id: "trace_turn".to_string(),
                turn_id: "turn_1".to_string(),
            })
        }

        fn model_selection(&self) -> Option<ModelSelection> {
            let told = json!({ "childSessionId": self.child });
            self.world.tell("selection", told);
            self.how.get("selection").cloned().map(typed)
        }
    }

    impl SessionEventSink for Double {
        fn on_session_event(&self, _: &SessionEvent) {
            self.0.change(|ledger| ledger.calls.push(json!(["sink"])));
        }
    }

    impl MetaEvaluator for Double {
        fn evaluate(&self, _: Vec<u8>, cancel: &CancelToken) -> RtResult<ChildOutput> {
            cancel.check()?;
            let value = json!({ "name": "Demo", "description": "A demo" });
            Ok(ChildOutput {
                status: Some(0),
                signal: None,
                stdout: json!({ "ok": true, "value": value })
                    .to_string()
                    .into_bytes(),
                stderr: Vec::new(),
                truncated: false,
                timed_out: false,
            })
        }
    }

    macro_rules! only_read {
        ($($name:ident($request:ty) -> $answer:ty;)*) => {$(
            fn $name(
                &self,
                _: &$request,
                _: &FileSystemOperationOptions,
                _: &CancelToken,
            ) -> Result<$answer, FileSystemPortError> {
                unreachable!("a script is only read")
            }
        )*};
    }

    impl FileSystemPort for Double {
        fn read_text_file(
            &self,
            request: &FileSystemReadTextRequest,
            _: &FileSystemOperationOptions,
            _: &CancelToken,
        ) -> Result<FileSystemReadTextResult, FileSystemPortError> {
            let trace = request.trace.as_ref().expect("a trace");
            let told = json!({ "scriptPath": request.path, "trace": trace.trace_id });
            self.0.tell("read", told);
            let op = self.0.op.lock().expect("the op");
            if let Some(message) = op["script"]["throws"].as_str() {
                return Err(create_file_system_error(FileSystemErrorDetails {
                    code: FileSystemErrorCode::NotFound,
                    path: None,
                    message: message.to_string(),
                    cause: None,
                }));
            }
            Ok(FileSystemReadTextResult {
                path: request.path.clone(),
                content: SCRIPT.to_string(),
                encoding: FileSystemTextEncoding::Utf8,
                line_endings: None,
                bytes_read: 0,
                size_bytes: 0,
                truncated: false,
                revision: None,
            })
        }

        only_read! {
            stat(FileSystemStatRequest) -> FileSystemStatResult;
            read_binary_file(FileSystemReadBytesRequest) -> FileSystemReadBytesResult;
            create_directory(FileSystemCreateDirectoryRequest) -> FileSystemCreateDirectoryResult;
            read_text_file_range(FileSystemReadTextRangeRequest) -> FileSystemReadTextRangeResult;
            write_text_file(FileSystemWriteTextRequest) -> FileSystemWriteTextResult;
            remove_file(FileSystemRemoveFileRequest) -> FileSystemRemoveFileResult;
            list_directory(FileSystemListDirectoryRequest) -> FileSystemListDirectoryResult;
            search_files(FileSystemSearchFilesRequest) -> FileSystemSearchFilesResult;
            search_text(FileSystemSearchTextRequest) -> FileSystemSearchTextResult;
        }
    }

    /// The child's standard input: the payload, then the answers to its requests.
    struct Input {
        world: Arc<World>,
        line: Vec<u8>,
        directory: String,
        started: bool,
    }

    impl Write for Input {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            for byte in bytes {
                if *byte != b'\n' {
                    self.line.push(*byte);
                    continue;
                }
                let line = String::from_utf8(std::mem::take(&mut self.line)).expect("a text");
                if !std::mem::replace(&mut self.started, true) {
                    let told = json!({ "payload": line, "workingDirectory": self.directory });
                    self.world.tell("child", told);
                    continue;
                }
                let line: Value = serde_json::from_str(&line).expect("an answer is JSON");
                let at = line["id"].as_u64().expect("a number") as usize;
                let mut reply = json!({});
                for name in ["value", "error"] {
                    if let Some(value) = line.get(name) {
                        reply[name] = value.clone();
                    }
                }
                self.world.change(|ledger| ledger.replies.insert(at, reply));
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl ScriptWorkflowChildStarter for Double {
        fn start(&self, directory: &str) -> RtResult<StartedScriptWorkflowChild> {
            let world = self.0.clone();
            let op = world.op.lock().expect("the op").clone();
            let mut steps: VecDeque<Value> =
                op["steps"].as_array().cloned().unwrap_or_default().into();
            let children = world.change(|ledger| ledger.count("child")) + 1;
            let mut asked = world.change(|ledger| ledger.replies.len());
            let (first, mut waits_for, mut ended) = (asked, asked, false);
            let (input, killed) = (world.clone(), world.clone());
            let next_event = move || {
                world.until("the payload", |it| it.count("child") == children);
                world.until("the answers", |it| {
                    it.killed || it.replies.len() >= waits_for
                });
                if ended || world.change(|ledger| ledger.killed) {
                    let exit = ChildEvent::Exit {
                        status: Some(0),
                        signal: None,
                    };
                    return Some(exit);
                }
                let mut line = |mut message: Value, kind: &str| {
                    message["kind"] = json!(kind);
                    if kind == "request" {
                        message["id"] = json!(asked);
                        asked += 1;
                    }
                    format!("{message}\n")
                };
                let Some(step) = steps.pop_front() else {
                    ended = true;
                    let mut last = op["ends"].clone();
                    last["ok"] = json!(last.get("error").is_none());
                    return Some(ChildEvent::Stdout(line(last, "complete").into_bytes()));
                };
                let text = if let Some(event) = step.get("event") {
                    line(event.clone(), "event")
                } else if let Some(request) = step.get("request") {
                    let text = line(request.clone(), "request");
                    waits_for = asked;
                    text
                } else if let Some(requests) = step["together"].as_array() {
                    let all = requests.iter().map(|one| line(one.clone(), "request"));
                    let text = all.collect();
                    waits_for = asked;
                    text
                } else if let Some(request) = step.get("open") {
                    let text = line(request.clone(), "request");
                    steps.push_front(json!({ "opened": asked - first }));
                    text
                } else if let Some(opened) = step["opened"].as_u64() {
                    let places = world.input["concurrency"].as_u64().unwrap_or(4);
                    world.until("the open requests", |it| {
                        it.count("createScriptWorkflowActivity") as u64 >= opened
                            && it.count("turn") as u64 >= opened.min(places)
                    });
                    String::new()
                } else {
                    assert_eq!(step["cancel"], true, "a step that is known");
                    world.cancel.cancel(CancelReason::User);
                    world.until("the kill", |it| it.killed);
                    String::new()
                };
                Some(ChildEvent::Stdout(text.into_bytes()))
            };
            Ok(StartedScriptWorkflowChild {
                input: Box::new(Input {
                    world: input,
                    line: Vec::new(),
                    directory: directory.to_string(),
                    started: false,
                }),
                next_event: Box::new(next_event),
                kill: Arc::new(move || killed.change(|ledger| ledger.killed = true)),
            })
        }
    }

    fn world(input: &Value) -> Arc<World> {
        let options = SqliteSessionStoreOptions {
            db_path: Some(":memory:".to_string()),
            ..Default::default()
        };
        let sessions = SqliteSessionStore::open(&options, None).expect("the store opens");
        let seeded = |name: &str| {
            let seed = input["seed"][name].as_array();
            seed.cloned().unwrap_or_default()
        };
        Arc::new(World {
            input: input.clone(),
            op: Mutex::new(Value::Null),
            ledger: Mutex::new(Ledger {
                runs: seeded("runs"),
                activities: seeded("activities"),
                ..Ledger::default()
            }),
            changed: Condvar::new(),
            cancel: CancelToken::new(),
            sessions: Arc::new(sessions),
            in_store: Mutex::new(None),
        })
    }

    fn runtime(world: &Arc<World>) -> ScriptWorkflowRuntime {
        let double = Double(world.clone());
        let (boundary, ids) = (world.clone(), world.clone());
        let concurrency = world.input["concurrency"].as_u64().unwrap_or(4) as usize;
        ScriptWorkflowRuntime {
            shared: Arc::new(Shared {
                host: Box::new(double.clone()),
                boundary: Arc::new(move |options| {
                    let told = options.map_or(json!("no options"), |options| {
                        let mut told = json!({ "signal": options.abort_signal.is_some() });
                        if let Some(trace) = &options.trace_context {
                            told["trace"] = json!(trace.trace_id);
                        }
                        told
                    });
                    boundary.tell("boundary", told);
                    fails(&boundary.input, "boundaryThrows")
                }),
                trace_context: typed(json!({
                    "traceId": "trace_deps", "spanId": "0000000000000001", "turnId": "turn_deps",
                })),
                starter: Arc::new(double.clone()),
                evaluator: Arc::new(double.clone()),
                clock: Arc::new(FakeClock::new(5000)),
                random_uuid: Arc::new(move || {
                    let count = ids.change(|ledger| {
                        ledger.uuids += 1;
                        ledger.uuids
                    });
                    format!("00000000-0000-4000-8000-{count:012}")
                }),
                process_cwd: "/work/elsewhere".to_string(),
                home: "/user".to_string(),
                file_system: Arc::new(double.clone()),
                session_id: "sess_parent".to_string(),
                session_store: world.sessions.clone(),
                workflow_store: (world.input["store"] != "none")
                    .then(|| Arc::new(double) as Arc<dyn ScriptWorkflowStorePort>),
                working_directory: "/work/project".to_string(),
                limiter: WorkflowLimiter::new(concurrency),
                call_index: AtomicI64::new(0),
                statistics: Mutex::new(()),
            }),
        }
    }

    /// Plays one operation of a row; the answer has the form of the row's.
    fn operate(world: &Arc<World>, runtime: &ScriptWorkflowRuntime, op: &Value) -> Value {
        *world.op.lock().expect("the op") = op.clone();
        world.change(|ledger| ledger.killed = false);
        let options = op.get("options").map(|options| ScriptWorkflowRunOptions {
            boundary: PromptBoundaryOptions {
                abort_signal: options.get("signal").map(|_| world.cancel.clone()),
                trace_context: options
                    .get("trace")
                    .map(|trace| typed(json!({ "traceId": trace, "spanId": "0000000000000002" }))),
            },
            on_event: options
                .get("onEvent")
                .map(|_| Arc::new(Double(world.clone())) as Arc<dyn SessionEventSink>),
        });
        if op["options"]["signal"] == "cancelled" {
            world.cancel.cancel(CancelReason::User);
        }
        let argument = &op["argument"];
        let text = |name: &str| argument[name].as_str();
        let short = |answer: ScriptWorkflowResponse| json!({ "response": answer.response, "traceId": answer.trace_id });
        let long = |answer: ScriptWorkflowRunResponse| {
            json!({
                "response": answer.response, "runId": answer.run_id, "status": answer.status,
                "traceId": answer.trace_id,
            })
        };
        let answer = match op["method"].as_str().expect("a method") {
            "validate" => runtime
                .validate(text("scriptPath").expect("a path"), &world.cancel)
                .map(short),
            "list" => runtime.list(argument["limit"].as_i64()).map(short),
            "status" => runtime.status(text("runId")).map(|answer| {
                let mut told = json!({ "response": answer.response, "traceId": answer.trace_id });
                if let (Some(id), Some(status)) = (answer.run_id, answer.status) {
                    told["runId"] = json!(id);
                    told["status"] = json!(status);
                }
                told
            }),
            "run" => {
                let input = ScriptWorkflowRunInput {
                    args: match argument.get("args") {
                        None => Maybe::Absent,
                        Some(Value::Null) => Maybe::Null,
                        Some(args) => Maybe::Value(args.clone()),
                    },
                    resume_from_run_id: text("resumeFromRunId").map(str::to_owned),
                    run_id: text("runId").map(str::to_owned),
                    script_path: text("scriptPath").expect("a path").to_string(),
                };
                runtime.run(input, options.as_ref()).map(long)
            }
            _ => runtime
                .resume(text("runId").expect("an id"), options.as_ref())
                .map(long),
        };
        match answer {
            Ok(answer) => json!({ "answer": answer }),
            Err(error) => {
                json!({ "throws": { "name": error.name(), "message": error.message() } })
            }
        }
    }

    /// The rows of the record; those whose case begins with "R" are the ruled differences.
    fn rows(differences: bool) -> Vec<Value> {
        let record = include_str!("../../../../lanes/t23/script_workflow_runtime_probe.out");
        let rows = record.lines().map(|line| {
            // The port has no stack: neither in a stored error nor in the text that shows it.
            let line = line.replace(r#",\"stack\":\"STACK\""#, "");
            serde_json::from_str::<Value>(&line.replace(r#","stack":"STACK""#, ""))
                .expect("a row is JSON")
        });
        let of_kind = |row: &Value| row["case"].as_str().expect("a case").starts_with('R');
        rows.filter(|row| of_kind(row) == differences).collect()
    }

    /// The calls of a row, without what the port has in another place: the default concurrency and
    /// the messages (a store of their own), the names of ports and of members that a type holds.
    fn expected_calls(row: &Value) -> Vec<Value> {
        let calls = row["calls"].as_array().expect("the calls").iter();
        let calls = calls.filter(|call| call[0] != "concurrency" && call[0] != "messages");
        let told = calls.cloned().map(|mut call| {
            let method = call[0].as_str().expect("a method").to_string();
            if let Some(input) = call.get_mut(1).and_then(Value::as_object_mut) {
                let gone: &[&str] = match method.as_str() {
                    "read" => &["fileSystemPort"],
                    "build" => &["deps", "more"],
                    "persist" | "parent persist" => &["options"],
                    "subscribe" => &["sinks"],
                    _ => &[],
                };
                input.retain(|name, _| !gone.contains(&name.as_str()));
                if method == "turn" && input["signal"] == "none" {
                    input.insert("signal".to_string(), json!("open"));
                }
                if method == "child" {
                    let mut payload = Map::new();
                    for name in ["args", "budgetTotal"] {
                        payload.extend(input.remove(name).map(|value| (name.to_string(), value)));
                    }
                    // As the original's reader cuts it (script_workflow_meta_probe.out).
                    payload.insert("scriptBody".to_string(), json!("return 1;"));
                    payload.insert("scriptUrl".to_string(), json!("file:///work/demo.js"));
                    let payload = Value::Object(payload).to_string();
                    let payload = json!(base64url_encode(payload.as_bytes()));
                    let directory = input["workingDirectory"].clone();
                    call[1] = json!({ "payload": payload, "workingDirectory": directory });
                }
            }
            call
        });
        told.collect()
    }

    /// Every row whose requests come one after the other: the calls in their order, the answers
    /// to the child and the answers to the caller. A failure names the case and the part alone.
    #[test]
    fn runs_go_as_in_the_original() {
        let rows = rows(false);
        assert_eq!(rows.len(), 56, "the rows");
        let mut failures = Vec::new();
        for row in &rows {
            let world = world(&row["input"]);
            let runtime = runtime(&world);
            let ops = row["input"]["ops"].as_array().expect("the ops");
            let mut results: Vec<Value> =
                ops.iter().map(|op| operate(&world, &runtime, op)).collect();
            if row["case"] == "a script that cannot be read" {
                // The reader of the port names its error, the double of the probe did not.
                assert_eq!(results[0]["throws"]["name"], "FileSystemPortError");
                results[0]["throws"]["name"] = json!("Error");
            }
            let (calls, replies) = world.change(|ledger| {
                let replies: Vec<Value> = ledger.replies.values().cloned().collect();
                (ledger.calls.clone(), replies)
            });
            let expected = expected_calls(row);
            let first =
                (0..calls.len().max(expected.len())).find(|at| calls.get(*at) != expected.get(*at));
            if let Some(at) = first {
                let method = expected.get(at).map(|call| call[0].clone());
                failures.push(format!("{}: call {at}, {method:?}", row["case"]));
            } else if Value::from(replies) != row["replies"] {
                failures.push(format!("{}: the replies", row["case"]));
            } else if Value::from(results) != row["results"] {
                failures.push(format!("{}: the results", row["case"]));
            }
        }
        let shown: Vec<&String> = failures.iter().take(5).collect();
        assert!(failures.is_empty(), "{} differ: {shown:#?}", failures.len());
    }

    /// The row of a ruled difference, and the world it is played in.
    fn difference(case: &str) -> (Value, Arc<World>) {
        let rows = rows(true);
        assert_eq!(rows.len(), 5, "the ruled differences");
        let row = rows.into_iter().find(|row| row["case"] == case);
        let row = row.expect("the row");
        let world = world(&row["input"]);
        (row, world)
    }

    /// The types of the stored events, in their order.
    fn events(world: &World) -> Vec<String> {
        world.change(|ledger| {
            let calls = ledger.calls.iter();
            let events = calls.filter(|call| call[0] == "appendScriptWorkflowEvent");
            events
                .map(|call| call[1]["type"].as_str().expect("a type").to_string())
                .collect()
        })
    }

    fn records(world: &World) -> (Value, Vec<Value>) {
        world.change(|ledger| (ledger.runs[0].clone(), ledger.activities.clone()))
    }

    /// R1, condition 1. The first agent is held between its read and its write until the second
    /// has ended too; both calls of the store find the mutex taken.
    #[test]
    fn two_agents_that_end_at_once_lose_no_count() {
        let (row, world) = difference("R1: two agents that end together");
        let original = row["results"][0]["answer"]["response"].as_str();
        let original = original.expect("an answer");
        assert!(original.contains("agents: 1 "), "the original loses one");
        let runtime = runtime(&world);
        let held = Arc::new(Mutex::new(Vec::new()));
        let (shared, told) = (Arc::downgrade(&runtime.shared), held.clone());
        let weak = Arc::downgrade(&world);
        *world.in_store.lock().expect("the hook") = Some(Arc::new(move |method, input| {
            let (Some(shared), Some(world)) = (shared.upgrade(), weak.upgrade()) else {
                return;
            };
            if method == "getScriptWorkflowRun" || input.get("stats").is_some() {
                let taken = shared.statistics.try_lock().is_err();
                told.lock().expect("the list").push(taken);
            }
            if method == "getScriptWorkflowRun" {
                world.until("the other agent", |it| {
                    it.count("createSessionTaskLink") == 2
                });
            }
        }));
        let answer = operate(&world, &runtime, &row["input"]["ops"][0]);
        assert_eq!(answer["answer"]["status"], "completed");
        let (run, _) = records(&world);
        assert_eq!(run["stats"]["agentCalls"], 2, "the agents");
        assert_eq!(run["stats"]["tokens"]["total"], 66, "the tokens");
        assert_eq!(run["budgetSpent"], 66, "the budget");
        // The creation of the run carries statistics too, and the last read is the answer's.
        let held = held.lock().expect("the list").clone();
        assert_eq!(held, [false, true, true, true, true, false], "the mutex");
    }

    /// R2, condition 2.
    #[test]
    fn a_waiter_that_is_cancelled_reaches_no_builder() {
        let (row, world) = difference("R2: a waiter that is cancelled");
        let late = row["late"].as_array().expect("the late calls");
        assert!(late.iter().any(|call| call[0] == "build"), "the original");
        let answer = operate(&world, &runtime(&world), &row["input"]["ops"][0]);
        assert_eq!(answer["answer"]["status"], "failed");
        let counts = world.change(|it| [it.count("build"), it.count("persist"), it.count("turn")]);
        assert_eq!(counts, [1, 1, 1], "the runtimes, the sessions, the turns");
        let (run, activities) = records(&world);
        let error = json!({ "message": "cancelled by the user", "name": "AbortError" });
        assert_eq!(activities.len(), 2);
        for activity in &activities {
            assert_eq!(activity["status"], "failed", "the state");
            assert_eq!(activity["error"], error, "the error");
        }
        assert_eq!(run["stats"]["failedAgentCalls"], 2, "the statistics");
        let failed = events(&world);
        let failed = failed.iter().filter(|type_| *type_ == "activity_failed");
        assert_eq!(failed.count(), 2, "the events");
    }

    /// Cancels the caller's token while the parent's session is persisted.
    struct CancellingHost(Double);

    impl WorkflowHost for CancellingHost {
        fn persist_parent(&self, text: &str, trace: &TraceContext) -> Outcome<()> {
            self.0.0.cancel.cancel(CancelReason::User);
            self.0.persist_parent(text, trace)
        }
        fn build_agent(
            &self,
            _: SessionId,
            _: &WorkflowAgentCallInput,
            _: &TraceContext,
        ) -> Outcome<Box<dyn WorkflowAgent>> {
            unreachable!("no agent runs")
        }
    }

    /// R3, condition 3: cancelled before the run, and at the last call before its record.
    #[test]
    fn a_cancel_before_the_record_leaves_none() {
        let (row, world) = difference("R3: cancelled before the run");
        assert_eq!(
            row["results"][0]["answer"]["status"], "failed",
            "the original"
        );
        let thrown =
            json!({ "throws": { "message": "cancelled by the user", "name": "AbortError" } });
        let op = &row["input"]["ops"][0];
        assert_eq!(operate(&world, &runtime(&world), op), thrown, "before");
        let calls = world.change(|ledger| ledger.calls.clone());
        assert_eq!(calls.len(), 1, "the boundary alone");

        let world = self::world(&row["input"]);
        let mut runtime = runtime(&world);
        let shared = Arc::get_mut(&mut runtime.shared).expect("no run holds it");
        shared.host = Box::new(CancellingHost(Double(world.clone())));
        let mut op = op.clone();
        op["options"]["signal"] = json!(true);
        assert_eq!(operate(&world, &runtime, &op), thrown, "while persisting");
        let calls = world.change(|ledger| ledger.calls.clone());
        let last = calls.last().map(|call| call[0].clone());
        assert_eq!(last, Some(json!("parent persist")), "nothing behind it");
        assert!(world.change(|ledger| ledger.runs.is_empty()), "the runs");
    }

    /// R4, condition 4: at the child's end, and on a cancel.
    #[test]
    fn an_agent_the_script_did_not_await_is_stored_as_failed() {
        let cases = [
            ("R4: an agent that is not awaited", "completed", NOT_AWAITED),
            (
                "R4: a cancel while an agent runs",
                "failed",
                "cancelled by the user",
            ),
        ];
        for (case, status, message) in cases {
            let (row, world) = difference(case);
            let answer = operate(&world, &runtime(&world), &row["input"]["ops"][0]);
            assert_eq!(answer["answer"]["status"], status, "{case}");
            let (_, activities) = records(&world);
            assert_eq!(activities[0]["status"], "failed", "{case}");
            let error = json!({ "message": message, "name": "AbortError" });
            assert_eq!(activities[0]["error"], error, "{case}");
            let last = format!("workflow_{status}");
            let expected = [
                "workflow_started",
                "activity_started",
                "activity_failed",
                &last,
            ];
            assert_eq!(events(&world), expected, "{case}");
        }
    }

    /// Condition 5: 1,001 threads ask at once.
    #[test]
    fn the_call_behind_the_limit_is_refused() {
        let world = world(&json!({}));
        let runtime = runtime(&world);
        let barrier = std::sync::Barrier::new(1001);
        let answers: Vec<Outcome<i64>> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..1001)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        runtime.shared.next_call_index()
                    })
                })
                .collect();
            let ended = threads.into_iter().map(|thread| thread.join());
            ended.map(|answer| answer.expect("an answer")).collect()
        });
        let (given, refused): (Vec<_>, Vec<_>) = answers.into_iter().partition(Result::is_ok);
        let mut given: Vec<i64> = given.into_iter().flatten().collect();
        given.sort_unstable();
        let count = given.len();
        assert!(given.into_iter().eq(1..=1000), "each once: {count} given");
        let refused: Vec<String> = refused
            .into_iter()
            .filter_map(Result::err)
            .map(|error| error.message())
            .collect();
        assert_eq!(refused, ["Workflow agent call limit exceeded: 1000"]);
    }

    struct PanickingSink;

    impl SessionEventSink for PanickingSink {
        fn on_session_event(&self, _: &SessionEvent) {
            resume_unwind(Box::new("the sink's panic"));
        }
    }

    /// Condition 6: the panic rises to the caller, and the activity does not stay "running".
    #[test]
    fn a_panic_leaves_no_activity_running() {
        let request = json!({ "type": "agent", "payload": { "prompt": "a" } });
        let world = world(&json!({ "agents": { "a": { "events": 1 } } }));
        *world.op.lock().expect("the op") = json!({
            "steps": [{ "request": request }], "ends": { "value": 7 },
        });
        let runtime = runtime(&world);
        let options = ScriptWorkflowRunOptions {
            boundary: PromptBoundaryOptions::default(),
            on_event: Some(Arc::new(PanickingSink)),
        };
        let input = ScriptWorkflowRunInput {
            script_path: "/work/demo.js".to_string(),
            ..Default::default()
        };
        let ran = catch_unwind(AssertUnwindSafe(|| runtime.run(input, Some(&options))));
        let panic = ran.err().expect("the panic of the sink");
        assert_eq!(panic.downcast_ref::<&str>(), Some(&"the sink's panic"));
        let (run, activities) = records(&world);
        assert_eq!(activities[0]["status"], "failed", "the state");
        let error = json!({ "message": PANICKED, "name": "Error" });
        assert_eq!(activities[0]["error"], error, "the error");
        assert_eq!(run["stats"]["failedAgentCalls"], 1, "the statistics");
        assert_eq!(world.change(|it| it.count("unsubscribe")), 1, "the sink");
        assert_eq!(run["status"], "failed", "the run");
        assert_eq!(events(&world).last().unwrap(), "workflow_failed");
    }

    /// The timeout of a request ends its turn when the clock says so, and the run goes on.
    #[test]
    fn the_timeout_of_a_request_ends_its_turn() {
        let payload = json!({ "prompt": "a", "opts": { "timeoutMs": 10 } });
        let request = json!({ "type": "agent", "payload": payload });
        let world = world(&json!({ "agents": { "a": { "untilCancelled": true } } }));
        let mut runtime = runtime(&world);
        let clock = Arc::new(FakeClock::new(5000));
        let shared = Arc::get_mut(&mut runtime.shared).expect("no run holds it");
        shared.clock = clock.clone();
        let op = json!({
            "method": "run", "argument": { "scriptPath": "/work/demo.js" },
            "steps": [{ "request": request }], "ends": { "value": 7 },
        });
        let answer = std::thread::scope(|scope| {
            let run = scope.spawn(|| operate(&world, &runtime, &op));
            world.until("the turn", |it| it.count("turn") == 1);
            clock.advance(Duration::from_millis(10));
            run.join().expect("an answer")
        });
        assert_eq!(answer["answer"]["status"], "completed");
        let (_, activities) = records(&world);
        let error = json!({ "message": "timed out", "name": "TimeoutError" });
        assert_eq!(activities[0]["error"], error);
    }
}
