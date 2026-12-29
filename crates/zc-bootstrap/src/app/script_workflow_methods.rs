//! Port of `apps/zcode-cli/packages/bootstrap/src/app/script-workflow-methods.ts`: the bridge that
//! hands the app object its five methods for script workflows and the port of the model's Workflow
//! tool. Nothing in this program calls this file yet: the step of the factory that does
//! (create-app.ts 571 to 593) is not ported.
//!
//! THE FIRST USE makes the runtime of script workflows, whichever of the five methods or of the
//! tool port's starts it is; making the bridge makes none. The first use can come from several
//! threads at once: one of them makes, the others wait for that making and get the same runtime.
//! What guards the making is a lock over the cell, held for the making alone, never while a runtime
//! works. A making that fails or panics leaves the cell empty: the error or the panic goes to the
//! caller whose use it was and the next use asks `get_runtime` again, as the original does where
//! its getter throws (rows "the getter fails once" and "the maker fails once"). `get_runtime` must
//! not use the bridge: it would wait for itself for ever, where the original recurses without an
//! end.
//!
//! WHO HOLDS WHOM, the one way that is strong: the bridge, the cell of the first use, the runtime
//! of script workflows in it, the agent's runtime, the tool port that this one was handed. The way
//! back is weak: the tool port's getter holds a `Weak` of the cell, and only the bridge holds the
//! cell. So nothing keeps the bridge and the agent's runtime alive once they are let go; a start
//! through a tool port whose cell is gone is refused with the text of a closed port and stores no
//! launch. TWO THINGS STAY: a start that is refused behind the choice of its script leaves the copy
//! of that script in the session's directory; a run that has started holds the runtime of script
//! workflows, and through it the agent's, until it ends.
//!
//! THE DROP of the bridge closes the tool port with a limit of zero: every open run of the model's
//! tool is cancelled and none is waited for. Whoever closes a session calls
//! [`ScriptWorkflowBridge::close`] with a real limit before that.
//!
//! THE ANSWERS are the app object's `ExpertWorkflowCommandResult`. Of its members `report_path` and
//! `snapshot` stay none always; `run_id` and `status` stay none for a list and a validation, and
//! for a status that finds no run.
//!
//! THE OPTIONS: only `abort_signal`, `trace_context` and `on_event` reach the runtime; no options
//! stay none. PROMISE: the caller's function is called on the threads of the agents, by several at
//! once; the bridge holds no lock, sorts nothing, stores nothing, drops nothing; order holds within
//! one agent at most.
//!
//! RECORDED DEVIATIONS, by the coordinator's rulings:
//! - [`ScriptWorkflowBridge::close`] is one method more than the original's. It ends the runs that
//!   the model's tool started, and those alone: a run through `run_workflow_script` or
//!   `resume_workflow_script` ends by its caller's `abort_signal`, and the five methods still
//!   answer after a close. A close before the first use makes no runtime.
//! - `validate_workflow_script` takes a cancel token, which the original has not.
//! - The dependencies are values from the making of the bridge. The original reads its object at
//!   the first use, so a member that is replaced or changed in place before then is seen by its
//!   runtime (row "the deps change before the first use") and not by this one. ONE IS A GETTER,
//!   `runtime_config`, asked for each agent that is made: a resume writes the session's workspace
//!   identity into the runtime's configuration after the bridge was made, and `run` resumes behind
//!   the first use (read, not probed).
//! - A run through the bridge carries no run id of its own: the app object's input has none, where
//!   the original passes any object through.
//! - `createScriptWorkflowFacade` (lines 57 to 65) is not built: nothing in the original calls it.
//!
//! WHAT THE ORIGINAL TAKES FROM ITS PROCESS is handed in and not settled here: the starter of the
//! child, the evaluator of the meta, the clock, the source of ids, the number of processors, the
//! process's directory and environment, and the home. No program is looked for. The home is one
//! member; an empty text is none for the tool port.
//!
//! No type here has a debug text: they hold an environment and a configuration.
//!
//! Rows: lanes/t23/script_workflow_methods_probe.out, recorded under node; 24.14.0 is not measured.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use zc_adapters::config::config_factory::ConfigResult;
use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::context_source_port::ContextSourcePort;
use zc_contracts::interfaces::file_system_port::FileSystemPort;
use zc_contracts::interfaces::http_client_port::HttpClientPort;
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::mcp_port::McpPort;
use zc_contracts::interfaces::pdf_document_port::PdfDocumentPort;
use zc_contracts::interfaces::session_port::SessionEventSink;
use zc_contracts::interfaces::session_store_port::SessionStorePort;
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::interfaces::workflow_port::WorkflowPort;
use zc_contracts::logging::logger::Logger;
use zc_contracts::skills::index::SkillRoot;
use zc_contracts::telemetry::agent_execution::AgentExecutionTelemetryPort;
use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::workflow::index::WorkflowRunStatus;
use zc_contracts::workflow::script::ScriptWorkflowRunStatus;
use zc_core::permission::service::PermissionService;
use zc_core::runtime::agent_runtime::AgentRuntime;
use zc_core::runtime::types::{AgentRuntimeConfig, RuntimeError, RuntimeModelFactory};
use zc_core::workflow::expert::types::ExpertWorkflowCommandResult;
use zc_json::Maybe;
use zc_rt::{CancelReason, CancelToken, Clock};
use zc_shared::runtime_env::EnvRecord;

use super::script_workflow_child_runtime::ScriptWorkflowAgentRuntimeDeps;
use super::script_workflow_meta::MetaEvaluator;
use super::script_workflow_process::ScriptWorkflowChildStarter;
use super::script_workflow_runtime::{
    ScriptWorkflowResponse, ScriptWorkflowRunInput, ScriptWorkflowRunOptions,
    ScriptWorkflowRunResponse, ScriptWorkflowRuntime, ScriptWorkflowRuntimeDeps,
    ScriptWorkflowStatusResponse,
};
use super::script_workflow_tool_port::{
    CLOSED, ScriptWorkflowToolPort, ScriptWorkflowToolPortDeps,
};
use super::types::{
    PrepareUserExecutionBoundary, PromptBoundaryOptions, RunWorkflowScriptInput,
    SessionEventCallback, SubmitPromptOptions, WorkflowCommandOutcome, ZCodeAppOptions,
};

/// `ScriptWorkflowBridgeDeps`: the dependencies of the runtime of script workflows without the
/// agent's runtime, a getter in its place, and what the original takes from its process.
pub struct ScriptWorkflowBridgeDeps {
    pub agent_telemetry: Option<Arc<dyn AgentExecutionTelemetryPort>>,
    pub app_options: ZCodeAppOptions,
    pub app_version: String,
    pub artifact_store: Option<Arc<dyn ToolArtifactStorePort>>,
    pub config_result: Arc<ConfigResult>,
    pub context_source_port: Option<Arc<dyn ContextSourcePort>>,
    pub file_system_port: Arc<dyn FileSystemPort>,
    pub http_client_port: Option<Arc<dyn HttpClientPort>>,
    pub image_processor_port: Arc<dyn ImageProcessorPort>,
    pub pdf_document_port: Option<Arc<dyn PdfDocumentPort>>,
    pub logger: Arc<dyn Logger>,
    pub mcp_port: Option<Arc<dyn McpPort>>,
    pub model_factory: RuntimeModelFactory,
    pub permission_service: Arc<PermissionService>,
    pub plugin_skill_roots: Vec<SkillRoot>,
    /// Answers the configuration of the agent's runtime as it is now: asked once for each agent
    /// that a workflow makes, on the thread that makes it.
    pub runtime_config: Arc<dyn Fn() -> AgentRuntimeConfig + Send + Sync>,
    pub session_id: SessionId,
    pub session_store: Arc<dyn SessionStorePort>,
    pub storage_root: String,
    pub working_directory: String,
    pub prepare_user_execution_boundary: PrepareUserExecutionBoundary,
    pub trace_context: TraceContext,
    /// `getRuntime`: the agent's runtime, asked once for each making. Its error is the error of the
    /// use that asked, and the next use asks again. It must not use the bridge.
    pub get_runtime: Arc<dyn Fn() -> Result<Arc<AgentRuntime>, RuntimeError> + Send + Sync>,
    /// Starts the child of a run.
    pub starter: Arc<dyn ScriptWorkflowChildStarter>,
    /// Evaluates the meta of a script.
    pub evaluator: Arc<dyn MetaEvaluator>,
    pub clock: Arc<dyn Clock>,
    /// Answers a new UUID.
    pub random_uuid: Arc<dyn Fn() -> String + Send + Sync>,
    /// The number of processors.
    pub available_parallelism: i64,
    /// The directory of the process.
    pub process_cwd: String,
    /// The process's environment as it was handed to the program.
    pub process_env: EnvRecord,
    /// The user's home directory; empty where there is none.
    pub home_directory: String,
}

/// `createScriptWorkflowBridge(deps)`.
pub struct ScriptWorkflowBridge {
    facade: Facade<ScriptWorkflowRuntime>,
    workflow_port: Arc<ScriptWorkflowToolPort>,
}

impl ScriptWorkflowBridge {
    pub fn new(deps: ScriptWorkflowBridgeDeps) -> ScriptWorkflowBridge {
        let deps = Arc::new(deps);
        let made_of = deps.clone();
        let facade = Facade::new(move || {
            let agent_runtime = (made_of.get_runtime)()?;
            Ok(ScriptWorkflowRuntime::new(runtime_deps(
                &made_of,
                agent_runtime,
            )))
        });
        let port_deps = tool_port_deps(&deps, facade.getter());
        ScriptWorkflowBridge {
            facade,
            workflow_port: Arc::new(ScriptWorkflowToolPort::new(port_deps)),
        }
    }

    /// `listScriptWorkflows({ limit? })`.
    pub fn list_script_workflows(&self, limit: Option<i64>) -> WorkflowCommandOutcome {
        self.facade.list(limit)
    }

    /// `resumeWorkflowScript({ runId }, options?)`: blocks until the run ends.
    pub fn resume_workflow_script(
        &self,
        run_id: &str,
        options: Option<&SubmitPromptOptions>,
    ) -> WorkflowCommandOutcome {
        self.facade.resume(run_id, options)
    }

    /// `runWorkflowScript(input, options?)`: blocks until the run ends.
    pub fn run_workflow_script(
        &self,
        input: &RunWorkflowScriptInput,
        options: Option<&SubmitPromptOptions>,
    ) -> WorkflowCommandOutcome {
        self.facade.run(input, options)
    }

    /// `scriptWorkflowStatus({ runId? })`.
    pub fn script_workflow_status(&self, run_id: Option<&str>) -> WorkflowCommandOutcome {
        self.facade.status(run_id)
    }

    /// `validateWorkflowScript({ scriptPath })`.
    pub fn validate_workflow_script(
        &self,
        script_path: &str,
        cancel: &CancelToken,
    ) -> WorkflowCommandOutcome {
        self.facade.validate(script_path, cancel)
    }

    /// `workflowPort`.
    pub fn workflow_port(&self) -> Arc<dyn WorkflowPort> {
        self.workflow_port.clone()
    }

    /// Ends the runs that the model's tool started, waits for them up to `limit` and answers how
    /// many had not ended. From here on the tool starts none.
    pub fn close(&self, reason: CancelReason, limit: Duration) -> usize {
        self.workflow_port.close(reason, limit)
    }
}

/// Cancels the runs that the model's tool started and waits for none of them.
impl Drop for ScriptWorkflowBridge {
    fn drop(&mut self) {
        self.close(CancelReason::Shutdown, Duration::ZERO);
    }
}

/// The dependencies of the runtime of script workflows.
fn runtime_deps(
    deps: &ScriptWorkflowBridgeDeps,
    runtime: Arc<AgentRuntime>,
) -> ScriptWorkflowRuntimeDeps {
    ScriptWorkflowRuntimeDeps {
        agent: ScriptWorkflowAgentRuntimeDeps {
            agent_telemetry: deps.agent_telemetry.clone(),
            app_options: deps.app_options.clone(),
            app_version: deps.app_version.clone(),
            artifact_store: deps.artifact_store.clone(),
            config_result: deps.config_result.clone(),
            context_source_port: deps.context_source_port.clone(),
            file_system_port: deps.file_system_port.clone(),
            http_client_port: deps.http_client_port.clone(),
            image_processor_port: deps.image_processor_port.clone(),
            pdf_document_port: deps.pdf_document_port.clone(),
            logger: deps.logger.clone(),
            mcp_port: deps.mcp_port.clone(),
            model_factory: deps.model_factory.clone(),
            permission_service: deps.permission_service.clone(),
            plugin_skill_roots: deps.plugin_skill_roots.clone(),
            runtime,
            runtime_config: deps.runtime_config.clone(),
            session_id: deps.session_id.clone(),
            session_store: deps.session_store.clone(),
            storage_root: deps.storage_root.clone(),
            working_directory: deps.working_directory.clone(),
            process_env: deps.process_env.clone(),
            home_directory: deps.home_directory.clone(),
        },
        prepare_user_execution_boundary: deps.prepare_user_execution_boundary.clone(),
        trace_context: deps.trace_context.clone(),
        starter: deps.starter.clone(),
        evaluator: deps.evaluator.clone(),
        clock: deps.clock.clone(),
        random_uuid: deps.random_uuid.clone(),
        available_parallelism: deps.available_parallelism,
        process_cwd: deps.process_cwd.clone(),
    }
}

/// The dependencies of the tool port.
fn tool_port_deps(
    deps: &ScriptWorkflowBridgeDeps,
    get_runtime: Arc<dyn Fn() -> Result<Arc<ScriptWorkflowRuntime>, RuntimeError> + Send + Sync>,
) -> ScriptWorkflowToolPortDeps {
    ScriptWorkflowToolPortDeps {
        file_system: deps.file_system_port.clone(),
        get_runtime,
        logger: Some(deps.logger.clone()),
        session_id: deps.session_id.clone(),
        session_store: deps.session_store.clone(),
        storage_root: deps.storage_root.clone(),
        trace_context: deps.trace_context.clone(),
        working_directory: deps.working_directory.clone(),
        evaluator: deps.evaluator.clone(),
        clock: deps.clock.clone(),
        random_uuid: deps.random_uuid.clone(),
        home: Some(deps.home_directory.clone()).filter(|home| !home.is_empty()),
        process_cwd: deps.process_cwd.clone(),
    }
}

/// What the facade asks of the runtime of script workflows.
trait Workflows: Send + Sync {
    fn list(&self, limit: Option<i64>) -> Result<ScriptWorkflowResponse, RuntimeError>;
    fn resume(
        &self,
        run_id: &str,
        options: Option<&ScriptWorkflowRunOptions>,
    ) -> Result<ScriptWorkflowRunResponse, RuntimeError>;
    fn run(
        &self,
        input: ScriptWorkflowRunInput,
        options: Option<&ScriptWorkflowRunOptions>,
    ) -> Result<ScriptWorkflowRunResponse, RuntimeError>;
    fn status(&self, run_id: Option<&str>) -> Result<ScriptWorkflowStatusResponse, RuntimeError>;
    fn validate(
        &self,
        script_path: &str,
        cancel: &CancelToken,
    ) -> Result<ScriptWorkflowResponse, RuntimeError>;
}

impl Workflows for ScriptWorkflowRuntime {
    fn list(&self, limit: Option<i64>) -> Result<ScriptWorkflowResponse, RuntimeError> {
        ScriptWorkflowRuntime::list(self, limit)
    }

    fn resume(
        &self,
        run_id: &str,
        options: Option<&ScriptWorkflowRunOptions>,
    ) -> Result<ScriptWorkflowRunResponse, RuntimeError> {
        ScriptWorkflowRuntime::resume(self, run_id, options)
    }

    fn run(
        &self,
        input: ScriptWorkflowRunInput,
        options: Option<&ScriptWorkflowRunOptions>,
    ) -> Result<ScriptWorkflowRunResponse, RuntimeError> {
        ScriptWorkflowRuntime::run(self, input, options)
    }

    fn status(&self, run_id: Option<&str>) -> Result<ScriptWorkflowStatusResponse, RuntimeError> {
        ScriptWorkflowRuntime::status(self, run_id)
    }

    fn validate(
        &self,
        script_path: &str,
        cancel: &CancelToken,
    ) -> Result<ScriptWorkflowResponse, RuntimeError> {
        ScriptWorkflowRuntime::validate(self, script_path, cancel)
    }
}

/// The cell of the first use.
struct FirstUse<R> {
    /// None until a making has succeeded. Held for the making alone.
    made: Mutex<Option<Arc<R>>>,
    make: Box<dyn Fn() -> Result<R, RuntimeError> + Send + Sync>,
}

impl<R> FirstUse<R> {
    fn get(&self) -> Result<Arc<R>, RuntimeError> {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(runtime) = made.as_ref() {
            return Ok(runtime.clone());
        }
        let runtime = Arc::new((self.make)()?);
        *made = Some(runtime.clone());
        Ok(runtime)
    }
}

/// The five methods over a runtime that the first use makes.
struct Facade<R> {
    first_use: Arc<FirstUse<R>>,
}

impl<R: Workflows + 'static> Facade<R> {
    fn new(make: impl Fn() -> Result<R, RuntimeError> + Send + Sync + 'static) -> Facade<R> {
        Facade {
            first_use: Arc::new(FirstUse {
                made: Mutex::new(None),
                make: Box::new(make),
            }),
        }
    }

    /// `getRuntime`, as the tool port gets it. It keeps nothing alive: once the facade is gone it
    /// answers the text of a closed port.
    fn getter(&self) -> Arc<dyn Fn() -> Result<Arc<R>, RuntimeError> + Send + Sync> {
        let first_use = Arc::downgrade(&self.first_use);
        Arc::new(move || match first_use.upgrade() {
            Some(first_use) => first_use.get(),
            None => Err(RuntimeError::new(CLOSED)),
        })
    }

    fn list(&self, limit: Option<i64>) -> WorkflowCommandOutcome {
        self.first_use.get()?.list(limit).map(answered)
    }

    fn resume(
        &self,
        run_id: &str,
        options: Option<&SubmitPromptOptions>,
    ) -> WorkflowCommandOutcome {
        let runtime = self.first_use.get()?;
        let options = options.map(runtime_options);
        runtime.resume(run_id, options.as_ref()).map(ran)
    }

    fn run(
        &self,
        input: &RunWorkflowScriptInput,
        options: Option<&SubmitPromptOptions>,
    ) -> WorkflowCommandOutcome {
        let runtime = self.first_use.get()?;
        let options = options.map(runtime_options);
        runtime.run(run_input(input), options.as_ref()).map(ran)
    }

    fn status(&self, run_id: Option<&str>) -> WorkflowCommandOutcome {
        self.first_use.get()?.status(run_id).map(looked_up)
    }

    fn validate(&self, script_path: &str, cancel: &CancelToken) -> WorkflowCommandOutcome {
        let runtime = self.first_use.get()?;
        runtime.validate(script_path, cancel).map(answered)
    }
}

/// `null` as arguments goes on as null, none as no arguments.
fn run_input(input: &RunWorkflowScriptInput) -> ScriptWorkflowRunInput {
    ScriptWorkflowRunInput {
        args: match &input.args {
            None => Maybe::Absent,
            Some(args) if args.is_null() => Maybe::Null,
            Some(args) => Maybe::Value(args.clone()),
        },
        resume_from_run_id: input.resume_from_run_id.clone(),
        run_id: None,
        script_path: input.script_path.clone(),
    }
}

/// `toRuntimeOptions(options)`, for options that are there.
fn runtime_options(options: &SubmitPromptOptions) -> ScriptWorkflowRunOptions {
    ScriptWorkflowRunOptions {
        boundary: PromptBoundaryOptions {
            abort_signal: options.abort_signal.clone(),
            trace_context: options.trace_context.clone(),
        },
        on_event: options
            .on_event
            .clone()
            .map(|callback| Arc::new(CallerEvents(callback)) as Arc<dyn SessionEventSink>),
    }
}

/// The caller's function as a sink of events.
struct CallerEvents(SessionEventCallback);

impl SessionEventSink for CallerEvents {
    fn on_session_event(&self, event: &SessionEvent) {
        (self.0)(event);
    }
}

fn answered(answer: ScriptWorkflowResponse) -> ExpertWorkflowCommandResult {
    ExpertWorkflowCommandResult {
        response: answer.response,
        trace_id: Some(answer.trace_id),
        ..ExpertWorkflowCommandResult::default()
    }
}

fn ran(answer: ScriptWorkflowRunResponse) -> ExpertWorkflowCommandResult {
    ExpertWorkflowCommandResult {
        response: answer.response,
        run_id: Some(answer.run_id),
        status: Some(command_status(answer.status)),
        trace_id: Some(answer.trace_id),
        ..ExpertWorkflowCommandResult::default()
    }
}

fn looked_up(answer: ScriptWorkflowStatusResponse) -> ExpertWorkflowCommandResult {
    ExpertWorkflowCommandResult {
        response: answer.response,
        run_id: answer.run_id,
        status: answer.status.map(command_status),
        trace_id: Some(answer.trace_id),
        ..ExpertWorkflowCommandResult::default()
    }
}

fn command_status(status: ScriptWorkflowRunStatus) -> WorkflowRunStatus {
    match status {
        ScriptWorkflowRunStatus::Pending => WorkflowRunStatus::Pending,
        ScriptWorkflowRunStatus::Running => WorkflowRunStatus::Running,
        ScriptWorkflowRunStatus::Paused => WorkflowRunStatus::Paused,
        ScriptWorkflowRunStatus::Completed => WorkflowRunStatus::Completed,
        ScriptWorkflowRunStatus::Failed => WorkflowRunStatus::Failed,
        ScriptWorkflowRunStatus::Cancelled => WorkflowRunStatus::Cancelled,
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex};

    use serde_json::{Value, json};
    use zc_contracts::events::session_events::SessionEventType;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(20);
    const TRACE: &str = "trace_deps";

    /// Counts who has come, and wakes those who wait for a number.
    #[derive(Default)]
    struct Latch {
        count: Mutex<usize>,
        changed: Condvar,
    }

    impl Latch {
        fn arrive(&self) {
            *self.count.lock().expect("the count") += 1;
            self.changed.notify_all();
        }

        /// False where the limit came first.
        fn wait_for(&self, number: usize) -> bool {
            let count = self.count.lock().expect("the count");
            let waited = self
                .changed
                .wait_timeout_while(count, LIMIT, |count| *count < number)
                .expect("the count");
            !waited.1.timed_out()
        }
    }

    /// What a row's caller, getter and runtime share.
    #[derive(Default)]
    struct World {
        calls: Mutex<Vec<Value>>,
        op: Mutex<Value>,
        getter_fails: AtomicBool,
        maker_fails: AtomicBool,
        asked: AtomicUsize,
        made: AtomicUsize,
        /// What a run does while it runs.
        during: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    }

    impl World {
        fn tell(&self, what: &str, value: Value) {
            self.calls
                .lock()
                .expect("the calls")
                .push(json!([what, value]));
        }

        fn op(&self) -> Value {
            self.op.lock().expect("the op").clone()
        }
    }

    /// The runtime's place: it tells what reaches it and answers what the row says.
    struct Recorder {
        world: Arc<World>,
        number: usize,
    }

    impl Recorder {
        fn answer(&self, method: &str) -> Result<Value, RuntimeError> {
            let op = self.world.op();
            if let Some(message) = op["fails"].as_str() {
                return Err(RuntimeError::new(message));
            }
            Ok(op.get("answer").cloned().unwrap_or_else(|| {
                json!({
                    "response": format!("answer of {method}"), "runId": "run_of_the_answer",
                    "status": "completed", "traceId": TRACE,
                })
            }))
        }

        fn response(&self, method: &str) -> Result<ScriptWorkflowResponse, RuntimeError> {
            let answer = self.answer(method)?;
            Ok(ScriptWorkflowResponse {
                response: text(&answer["response"]),
                trace_id: text(&answer["traceId"]),
            })
        }

        fn ran(
            &self,
            method: &str,
            input: Value,
            options: Option<&ScriptWorkflowRunOptions>,
        ) -> Result<ScriptWorkflowRunResponse, RuntimeError> {
            let told = options.map_or(json!("no options"), |options| {
                let boundary = &options.boundary;
                let given = |there: bool| if there { "the caller's" } else { "none" };
                let trace = boundary.trace_context.as_ref();
                json!({
                    "signal": given(boundary.abort_signal.is_some()),
                    "event": given(options.on_event.is_some()),
                    "trace": trace.map_or("none", |trace| trace.trace_id.as_str()),
                })
            });
            let told = json!({ "runtime": self.number, "input": input, "options": told });
            self.world.tell(method, told);
            if let Some(sink) = options.and_then(|options| options.on_event.as_ref()) {
                sink.on_session_event(&event("event_1"));
            }
            let during = self.world.during.lock().expect("the work").clone();
            if let Some(during) = during {
                during();
            }
            let answer = self.answer(method)?;
            Ok(ScriptWorkflowRunResponse {
                response: text(&answer["response"]),
                run_id: text(&answer["runId"]),
                status: status(&answer),
                trace_id: text(&answer["traceId"]),
            })
        }
    }

    impl Workflows for Recorder {
        fn list(&self, limit: Option<i64>) -> Result<ScriptWorkflowResponse, RuntimeError> {
            let told = json!({ "runtime": self.number, "input": limit });
            self.world.tell("list", told);
            self.response("list")
        }

        fn resume(
            &self,
            run_id: &str,
            options: Option<&ScriptWorkflowRunOptions>,
        ) -> Result<ScriptWorkflowRunResponse, RuntimeError> {
            self.ran("resume", json!(run_id), options)
        }

        fn run(
            &self,
            input: ScriptWorkflowRunInput,
            options: Option<&ScriptWorkflowRunOptions>,
        ) -> Result<ScriptWorkflowRunResponse, RuntimeError> {
            let mut told = json!({ "scriptPath": input.script_path });
            match input.args {
                Maybe::Absent => {}
                Maybe::Null => told["args"] = Value::Null,
                Maybe::Value(args) => told["args"] = args,
            }
            for (name, id) in [
                ("resumeFromRunId", input.resume_from_run_id),
                ("runId", input.run_id),
            ] {
                if let Some(id) = id {
                    told[name] = json!(id);
                }
            }
            self.ran("run", told, options)
        }

        fn status(
            &self,
            run_id: Option<&str>,
        ) -> Result<ScriptWorkflowStatusResponse, RuntimeError> {
            let told = json!({ "runtime": self.number, "input": run_id });
            self.world.tell("status", told);
            let answer = self.answer("status")?;
            let found = self.world.op()["answer"].get("runId").is_some();
            Ok(ScriptWorkflowStatusResponse {
                response: text(&answer["response"]),
                run_id: found.then(|| text(&answer["runId"])),
                status: found.then(|| status(&answer)),
                trace_id: text(&answer["traceId"]),
            })
        }

        fn validate(
            &self,
            script_path: &str,
            _cancel: &CancelToken,
        ) -> Result<ScriptWorkflowResponse, RuntimeError> {
            let told = json!({ "runtime": self.number, "input": script_path });
            self.world.tell("validate", told);
            self.response("validate")
        }
    }

    fn text(value: &Value) -> String {
        value.as_str().expect("a text").to_string()
    }

    fn status(answer: &Value) -> ScriptWorkflowRunStatus {
        serde_json::from_value(answer["status"].clone()).expect("a status")
    }

    fn event(id: &str) -> SessionEvent {
        SessionEvent {
            id: id.to_string(),
            session_id: "sess_child".to_string(),
            turn_id: None,
            type_: SessionEventType::PermissionRequested,
            timestamp: 7,
            trace_id: "trace_1".to_string(),
            sequence_number: 3,
            payload: json!({ "of": id }),
        }
    }

    /// The facade over recorders; its getter and its maker fail once where the world says so.
    fn facade(world: &Arc<World>) -> Facade<Recorder> {
        let world = world.clone();
        Facade::new(move || {
            let asked = world.asked.fetch_add(1, Ordering::SeqCst) + 1;
            world.tell("getter", json!(asked));
            if world.getter_fails.swap(false, Ordering::SeqCst) {
                return Err(RuntimeError::new("the getter fails"));
            }
            world.tell("runtime made", Value::Null);
            if world.maker_fails.swap(false, Ordering::SeqCst) {
                panic!("the maker fails");
            }
            Ok(Recorder {
                world: world.clone(),
                number: world.made.fetch_add(1, Ordering::SeqCst) + 1,
            })
        })
    }

    /// The options of a row by their name.
    fn options(world: &Arc<World>, name: &str) -> Option<SubmitPromptOptions> {
        let all = name == "all";
        let told = world.clone();
        let on_event: SessionEventCallback =
            Arc::new(move |_| told.tell("event reached the caller", json!("none")));
        (name != "none").then(|| SubmitPromptOptions {
            abort_signal: (all || name == "signal").then(CancelToken::new),
            trace_context: (all || name == "trace").then(|| TraceContext::new("trace_call")),
            on_event: (all || name == "event").then_some(on_event),
            input_id: all.then(|| "input_1".to_string()),
            query_id: all.then(|| "query_1".to_string()),
            ..SubmitPromptOptions::default()
        })
    }

    /// The answer as the original spells it. The members that no script workflow fills are none.
    fn shown(answer: ExpertWorkflowCommandResult) -> Value {
        assert!(answer.report_path.is_none() && answer.snapshot.is_none());
        let mut shown = json!({ "response": answer.response, "traceId": answer.trace_id });
        if let Some(run_id) = answer.run_id {
            shown["runId"] = json!(run_id);
        }
        if let Some(status) = answer.status {
            shown["status"] = serde_json::to_value(status).expect("a status");
        }
        shown
    }

    /// One op of a row; none for an op that asks for nothing.
    fn play(world: &Arc<World>, facade: &Facade<Recorder>, op: &Value) -> Option<Value> {
        *world.op.lock().expect("the op") = op.clone();
        let input = &op["input"];
        let options = options(world, op["options"].as_str().unwrap_or("none"));
        let options = options.as_ref();
        let asked = || match op["do"].as_str().expect("an op") {
            "list" => facade.list(input["limit"].as_i64()),
            "resume" => facade.resume(&text(&input["runId"]), options),
            "run" => {
                let input = RunWorkflowScriptInput {
                    args: input.get("args").cloned(),
                    resume_from_run_id: input.get("resumeFromRunId").map(text),
                    script_path: text(&input["scriptPath"]),
                };
                facade.run(&input, options)
            }
            "status" => facade.status(input["runId"].as_str()),
            "validate" => facade.validate(&text(&input["scriptPath"]), &CancelToken::new()),
            other => panic!("an op that is not known: {other}"),
        };
        let answer = match op["do"].as_str().expect("an op") {
            "getter fails" => {
                world.getter_fails.store(true, Ordering::SeqCst);
                return None;
            }
            "maker fails" => {
                world.maker_fails.store(true, Ordering::SeqCst);
                return None;
            }
            "change" => return None,
            "port" => catch_unwind(AssertUnwindSafe(|| {
                facade.getter()().map(|runtime| json!({ "runtime": runtime.number }))
            })),
            _ => catch_unwind(AssertUnwindSafe(|| asked().map(shown))),
        };
        Some(match answer {
            Ok(Ok(answer)) => json!({ "answer": answer }),
            Ok(Err(error)) => json!({ "throws": error.to_string() }),
            Err(panic) => json!({ "throws": panic.downcast_ref::<&str>().expect("a text") }),
        })
    }

    /// A call of the record in the shape of [`Recorder`]'s; none for the making of the bridge.
    fn expected(call: &Value) -> Option<Value> {
        let what = text(&call[0]);
        let mut value = call[1].clone();
        match what.as_str() {
            "port made" | "bridge" => return None,
            "runtime made" => value = Value::Null,
            "list" => value["input"] = value["input"]["limit"].clone(),
            "status" | "resume" => value["input"] = value["input"]["runId"].clone(),
            "validate" => value["input"] = value["input"]["scriptPath"].clone(),
            _ => {}
        }
        if let Some(options) = value.pointer_mut("/options").and_then(Value::as_object_mut) {
            options.remove("members");
        }
        Some(json!([what, value]))
    }

    #[test]
    fn every_row_of_the_original_is_met() {
        let record = include_str!("../../../../lanes/t23/script_workflow_methods_probe.out");
        let mut failures = Vec::new();
        let mut rows = 0;
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            rows += 1;
            let world = Arc::new(World::default());
            let facade = facade(&world);
            let ops = row["input"]["ops"].as_array().expect("the ops");
            let results: Vec<Value> = ops
                .iter()
                .filter_map(|op| play(&world, &facade, op))
                .collect();
            let calls = world.calls.lock().expect("the calls").clone();
            let told = row["calls"].as_array().expect("the calls");
            let told: Vec<Value> = told.iter().filter_map(expected).collect();
            let answers = row["results"].as_array().expect("the results").iter();
            let answers: Vec<Value> = answers
                .map(|result| match result.get("throws") {
                    Some(error) => json!({ "throws": error["message"] }),
                    None => result.clone(),
                })
                .collect();
            for (what, same) in [("calls", calls == told), ("results", results == answers)] {
                if !same {
                    failures.push(format!("{}: {what}", text(&row["case"])));
                }
            }
        }
        assert_eq!(rows, 48);
        assert!(
            failures.is_empty(),
            "{} differences, the first: {:?}",
            failures.len(),
            &failures[..failures.len().min(5)]
        );
    }

    #[test]
    fn many_threads_at_the_first_use_get_one_runtime() {
        const THREADS: usize = 32;
        let world = Arc::new(World::default());
        let latch = Arc::new(Latch::default());
        let (making, come) = (world.clone(), latch.clone());
        let facade = Facade::new(move || {
            making.asked.fetch_add(1, Ordering::SeqCst);
            // The making lasts until every thread stands before its first use.
            assert!(come.wait_for(THREADS), "not every thread came");
            Ok(Recorder {
                world: making.clone(),
                number: making.made.fetch_add(1, Ordering::SeqCst) + 1,
            })
        });
        let input = RunWorkflowScriptInput::default();
        let of_the_port: Vec<Arc<Recorder>> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..THREADS)
                .map(|at| {
                    let (facade, latch, input) = (&facade, &latch, &input);
                    scope.spawn(move || {
                        let getter = facade.getter();
                        latch.arrive();
                        let answer = match at % 6 {
                            0 => return Some(getter().expect("a runtime")),
                            1 => facade.list(None),
                            2 => facade.resume("run_1", None),
                            3 => facade.run(input, None),
                            4 => facade.status(None),
                            _ => facade.validate("/work/a.workflow.js", &CancelToken::new()),
                        };
                        assert!(answer.is_ok(), "a method failed");
                        None
                    })
                })
                .collect();
            let ends = threads.into_iter().map(|thread| thread.join());
            ends.filter_map(|end| end.expect("a thread ends")).collect()
        });
        assert_eq!(world.asked.load(Ordering::SeqCst), 1, "the getter");
        assert_eq!(world.made.load(Ordering::SeqCst), 1, "the runtimes");
        let one = facade.first_use.get().expect("a runtime");
        assert_eq!(of_the_port.len(), 6);
        for runtime in &of_the_port {
            assert!(Arc::ptr_eq(runtime, &one), "another runtime");
        }
        let calls = world.calls.lock().expect("the calls").clone();
        assert_eq!(calls.len(), THREADS - 6);
        assert!(calls.iter().all(|call| call[1]["runtime"] == 1));
    }

    #[test]
    fn nothing_is_held_while_a_run_runs() {
        let world = Arc::new(World::default());
        let facade = facade(&world);
        let (runs, may_end) = (Arc::new(Latch::default()), Arc::new(Latch::default()));
        let (at_work, waits) = (runs.clone(), may_end.clone());
        *world.during.lock().expect("the work") = Some(Arc::new(move || {
            at_work.arrive();
            assert!(waits.wait_for(1), "the run was held up to its limit");
        }));
        std::thread::scope(|scope| {
            let run = scope.spawn(|| facade.run(&RunWorkflowScriptInput::default(), None).is_ok());
            assert!(runs.wait_for(1), "the run did not begin");
            assert!(facade.list(None).is_ok());
            assert_eq!(facade.getter()().expect("a runtime").number, 1);
            may_end.arrive();
            assert!(run.join().expect("the run ends"));
        });
    }

    /// The tool port's getter outlives the bridge: it answers the closed port's text and makes
    /// nothing, whether a runtime had been made or not.
    #[test]
    fn a_getter_whose_bridge_is_gone_answers_the_closed_text() {
        for used in [false, true] {
            let world = Arc::new(World::default());
            let facade = facade(&world);
            let getter = facade.getter();
            if used {
                assert!(getter().is_ok(), "the bridge is there");
            }
            drop(facade);
            let error = getter().err().map(|error| error.to_string());
            assert_eq!(error.as_deref(), Some(CLOSED), "used before: {used}");
            let made = world.made.load(Ordering::SeqCst);
            assert_eq!(made, usize::from(used), "the runtimes");
        }
    }

    /// Each use in turn meets a getter that fails once: the error is that use's, the cell stays
    /// empty and unpoisoned, and the same use asks again and makes the one runtime.
    #[test]
    fn a_getter_that_fails_is_asked_again_by_the_next_use() {
        type Use = fn(&Facade<Recorder>) -> Result<(), RuntimeError>;
        let uses: [(&str, Use); 6] = [
            ("list", |facade| facade.list(None).map(drop)),
            ("resume", |facade| facade.resume("run_1", None).map(drop)),
            ("run", |facade| {
                let input = RunWorkflowScriptInput::default();
                facade.run(&input, None).map(drop)
            }),
            ("status", |facade| facade.status(None).map(drop)),
            ("validate", |facade| {
                let cancel = CancelToken::new();
                facade.validate("/work/a.workflow.js", &cancel).map(drop)
            }),
            ("the tool port's getter", |facade| {
                facade.getter()().map(drop)
            }),
        ];
        let mut failures = Vec::new();
        for (name, using) in uses {
            let world = Arc::new(World::default());
            let facade = facade(&world);
            world.getter_fails.store(true, Ordering::SeqCst);
            let first = catch_unwind(AssertUnwindSafe(|| using(&facade)));
            let refused =
                matches!(&first, Ok(Err(error)) if error.to_string() == "the getter fails");
            let empty = facade
                .first_use
                .made
                .lock()
                .is_ok_and(|made| made.is_none());
            let next = using(&facade).is_ok();
            let asked = world.asked.load(Ordering::SeqCst) == 2;
            let made = world.made.load(Ordering::SeqCst) == 1;
            for (what, holds) in [
                ("the getter's own error", refused),
                ("an empty cell", empty),
                ("the next use", next),
                ("two questions", asked),
                ("one runtime", made),
            ] {
                if !holds {
                    failures.push(format!("{name}: {what}"));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} differences, the first: {:?}",
            failures.len(),
            &failures[..failures.len().min(5)]
        );
    }

    #[test]
    fn the_options_are_the_callers_own() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let heard = told.clone();
        let cancel = CancelToken::new();
        let options = runtime_options(&SubmitPromptOptions {
            abort_signal: Some(cancel.clone()),
            on_event: Some(Arc::new(move |event: &SessionEvent| {
                let event = serde_json::to_value(event).expect("an event");
                heard.lock().expect("the events").push(event);
            })),
            ..SubmitPromptOptions::default()
        });
        let signal = options.boundary.abort_signal.expect("a token");
        assert!(!signal.is_cancelled());
        cancel.cancel(CancelReason::User);
        assert!(signal.is_cancelled(), "another token");
        let sink = options.on_event.expect("a sink");
        let events = [event("event_1"), event("event_2")];
        for event in &events {
            sink.on_session_event(event);
        }
        let events = events.map(|event| serde_json::to_value(event).expect("an event"));
        assert_eq!(*told.lock().expect("the events"), events);
    }

    /// The bridge over the real runtime of script workflows and a real agent's runtime without a
    /// model: no script runs and no program starts.
    mod real {
        use std::error::Error;
        use std::sync::Weak;

        use zc_adapters::config::config_factory::{ConfigFactoryOptions, create_config};
        use zc_adapters::fs::index::{
            NodeFileSystemAdapterOptions, create_node_file_system_adapter,
        };
        use zc_adapters::image::index::create_jimp_image_processor_adapter;
        use zc_adapters::pdf::index::{
            PopplerPdfDocumentAdapterOptions, create_poppler_pdf_document_adapter,
        };
        use zc_adapters::storage::index::{
            NodeToolArtifactStoreOptions, create_node_tool_artifact_store,
        };
        use zc_adapters::storage::session_store::session_store::SqliteSessionStoreOptions;
        use zc_adapters::storage::session_store::sqlite_session_store::SqliteSessionStore;
        use zc_contracts::interfaces::execution_port::{
            ExecutionPort, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
        };
        use zc_contracts::interfaces::session_port::PortError;
        use zc_contracts::logging::logger::LogContext;
        use zc_core::permission::service::PermissionConfig;
        use zc_core::runtime::types::{
            ProviderRuntimeHeadersPort, ProviderRuntimeHeadersRefreshInput,
            ProviderRuntimeHeadersRefreshResult,
        };
        use zc_rt::child::ChildOutput;
        use zc_rt::{FakeClock, RtResult};

        use super::*;
        use crate::app::create_app::{CreateAgentRuntimeInput, assemble_agent_runtime_deps};
        use crate::app::runtime_config::tests::{options, scratch};
        use crate::app::script_workflow_process::StartedScriptWorkflowChild;

        /// Every port that nothing may ask here.
        struct Double;

        impl Logger for Double {
            fn child(&self, _: &LogContext) -> Arc<dyn Logger> {
                Arc::new(Double)
            }
            fn debug(&self, _: &str, _: Option<&LogContext>) {}
            fn info(&self, _: &str, _: Option<&LogContext>) {}
            fn warn(&self, _: &str, _: Option<&LogContext>) {}
            fn error(&self, _: &str, _: Option<&(dyn Error + 'static)>, _: Option<&LogContext>) {}
        }

        impl ExecutionPort for Double {
            fn run(
                &self,
                _: &ExecutionRequest,
                _: &ExecutionRunOptions,
                _: &CancelToken,
            ) -> Result<ExecutionResult, PortError> {
                Err(PortError::failed("nothing asks this port"))
            }
        }

        impl ProviderRuntimeHeadersPort for Double {
            fn refresh_before_model_request(
                &self,
                _: ProviderRuntimeHeadersRefreshInput,
            ) -> Result<ProviderRuntimeHeadersRefreshResult, RuntimeError> {
                Err(RuntimeError::new("nothing asks this port"))
            }
        }

        impl ScriptWorkflowChildStarter for Double {
            fn start(&self, _: &str) -> RtResult<StartedScriptWorkflowChild> {
                panic!("a child is started");
            }
        }

        impl MetaEvaluator for Double {
            fn evaluate(&self, _: Vec<u8>, _: &CancelToken) -> RtResult<ChildOutput> {
                panic!("a meta is evaluated");
            }
        }

        fn session_store() -> Arc<dyn SessionStorePort> {
            let options = SqliteSessionStoreOptions {
                db_path: Some(":memory:".to_string()),
                ..Default::default()
            };
            Arc::new(SqliteSessionStore::open(&options, None).expect("the store opens"))
        }

        fn config_result(place: &str) -> Arc<ConfigResult> {
            Arc::new(create_config(&ConfigFactoryOptions {
                skip_user_config: true,
                working_directory: Some(place.to_string()),
                home: place.to_string(),
                ..ConfigFactoryOptions::default()
            }))
        }

        fn agent_runtime(
            place: &str,
            workflow_port: Option<Arc<dyn WorkflowPort>>,
        ) -> Arc<AgentRuntime> {
            let input = CreateAgentRuntimeInput {
                session_id: "sess_parent".to_string(),
                runtime_config: AgentRuntimeConfig {
                    working_directory: Some(place.to_string()),
                    ..AgentRuntimeConfig::default()
                },
                options: ZCodeAppOptions {
                    provider_runtime_headers_port: Some(Arc::new(Double)),
                    ..options(false)
                },
                config_result: config_result(place),
                session_store: Some(session_store()),
                session_mailbox_port: None,
                logger: None,
                execution_port: Some(Arc::new(Double)),
                workspace_hook_admission: None,
                workspace_hook_snapshot: None,
                file_system_port: None,
                http_client_port: None,
                image_processor_port: None,
                pdf_document_port: None,
                artifact_store: None,
                mcp_port: None,
                model_factory: Arc::new(|_| Err(RuntimeError::new("no model"))),
                model_io_dir: None,
                permission_service: None,
                app_version: None,
                trace_context: TraceContext::new("trace_parent"),
                home_directory: Some(place.to_string()),
                extra_resolved_skill_roots: Vec::new(),
                disabled_skill_paths: Vec::new(),
                workflow_port: None,
            };
            let mut deps = assemble_agent_runtime_deps(&input);
            deps.workflow_port = workflow_port;
            AgentRuntime::new(input.session_id, input.runtime_config, deps)
                .expect("the agent's runtime constructs")
        }

        /// The dependencies; the getter counts its questions, the boundary refuses a call that
        /// carries a trace, with that trace in its text.
        fn deps(place: &str, asked: &Arc<AtomicUsize>) -> ScriptWorkflowBridgeDeps {
            let (runtime, asked) = (agent_runtime(place, None), asked.clone());
            ScriptWorkflowBridgeDeps {
                agent_telemetry: None,
                app_options: options(false),
                app_version: "1.2.3".to_string(),
                artifact_store: Some(Arc::new(create_node_tool_artifact_store(
                    &NodeToolArtifactStoreOptions {
                        image_cache_root_dir: format!("{place}/image-cache"),
                        pdf_cache_root_dir: None,
                        root_dir: format!("{place}/artifacts"),
                        video_cache_root_dir: format!("{place}/video-cache"),
                    },
                ))),
                config_result: config_result(place),
                context_source_port: None,
                file_system_port: Arc::new(create_node_file_system_adapter(
                    NodeFileSystemAdapterOptions::default(),
                )),
                http_client_port: None,
                image_processor_port: Arc::new(create_jimp_image_processor_adapter()),
                pdf_document_port: Some(Arc::new(create_poppler_pdf_document_adapter(
                    PopplerPdfDocumentAdapterOptions {
                        execution_port: Arc::new(Double),
                        temp_root: None,
                    },
                ))),
                logger: Arc::new(Double),
                mcp_port: None,
                model_factory: Arc::new(|_| Err(RuntimeError::new("no model"))),
                permission_service: Arc::new(PermissionService::new(PermissionConfig {
                    allowed_tools: Default::default(),
                    auto_approve_high_risk: false,
                    disallowed_tools: Default::default(),
                    allow_medium_risk_in_auto_mode: false,
                })),
                plugin_skill_roots: Vec::new(),
                runtime_config: Arc::new(|| AgentRuntimeConfig {
                    working_directory: Some("/work/of-the-config".to_string()),
                    ..AgentRuntimeConfig::default()
                }),
                session_id: "sess_parent".to_string(),
                session_store: session_store(),
                storage_root: "/work/storage".to_string(),
                working_directory: place.to_string(),
                prepare_user_execution_boundary: Arc::new(|options| {
                    match options.and_then(|options| options.trace_context.as_ref()) {
                        Some(trace) => Err(RuntimeError::new(format!("met {}", trace.trace_id))),
                        None => Ok(()),
                    }
                }),
                trace_context: TraceContext::new(TRACE),
                get_runtime: Arc::new(move || {
                    asked.fetch_add(1, Ordering::SeqCst);
                    Ok(runtime.clone())
                }),
                starter: Arc::new(Double),
                evaluator: Arc::new(Double),
                clock: Arc::new(FakeClock::new(5000)),
                random_uuid: Arc::new(|| "00000000-0000-4000-8000-000000000001".to_string()),
                available_parallelism: 6,
                process_cwd: "/work/process".to_string(),
                process_env: serde_json::from_value(json!({ "THE": "PROCESS'S" }))
                    .expect("an environment"),
                home_directory: "/work/home".to_string(),
            }
        }

        fn some_same<T: ?Sized>(one: &Option<Arc<T>>, other: &Option<Arc<T>>) -> bool {
            matches!((one, other), (Some(one), Some(other)) if Arc::ptr_eq(one, other))
        }

        #[test]
        fn the_deps_reach_their_places() {
            let place = scratch("script-workflow-methods-deps");
            let mut deps = deps(&place, &Arc::default());
            let agent_runtime = (deps.get_runtime)().expect("the agent's runtime");
            let made = runtime_deps(&deps, agent_runtime.clone());
            let agent = &made.agent;
            for (name, same) in [
                ("runtime", Arc::ptr_eq(&agent.runtime, &agent_runtime)),
                (
                    "artifact_store",
                    some_same(&agent.artifact_store, &deps.artifact_store),
                ),
                (
                    "pdf_document_port",
                    some_same(&agent.pdf_document_port, &deps.pdf_document_port),
                ),
                (
                    "config_result",
                    Arc::ptr_eq(&agent.config_result, &deps.config_result),
                ),
                (
                    "session_store",
                    Arc::ptr_eq(&agent.session_store, &deps.session_store),
                ),
                (
                    "permission_service",
                    Arc::ptr_eq(&agent.permission_service, &deps.permission_service),
                ),
                ("app_version", agent.app_version == "1.2.3"),
                (
                    "runtime_config",
                    (agent.runtime_config)().working_directory.as_deref()
                        == Some("/work/of-the-config"),
                ),
                ("session_id", agent.session_id == "sess_parent"),
                ("storage_root", agent.storage_root == "/work/storage"),
                ("working_directory", agent.working_directory == place),
                ("process_env", agent.process_env == deps.process_env),
                ("home_directory", agent.home_directory == "/work/home"),
                ("trace_context", made.trace_context.trace_id == TRACE),
                ("available_parallelism", made.available_parallelism == 6),
                ("process_cwd", made.process_cwd == "/work/process"),
                (
                    "random_uuid",
                    Arc::ptr_eq(&made.random_uuid, &deps.random_uuid),
                ),
            ] {
                assert!(same, "{name} of the runtime");
            }
            type Getter =
                Arc<dyn Fn() -> Result<Arc<ScriptWorkflowRuntime>, RuntimeError> + Send + Sync>;
            let getter = || -> Getter { Arc::new(|| panic!("nothing asks here")) };
            let port = tool_port_deps(&deps, getter());
            for (name, same) in [
                ("session_id", port.session_id == "sess_parent"),
                (
                    "session_store",
                    Arc::ptr_eq(&port.session_store, &deps.session_store),
                ),
                ("storage_root", port.storage_root == "/work/storage"),
                ("trace_context", port.trace_context.trace_id == TRACE),
                ("working_directory", port.working_directory == place),
                ("logger", port.logger.is_some()),
                ("home", port.home.as_deref() == Some("/work/home")),
                ("process_cwd", port.process_cwd == "/work/process"),
            ] {
                assert!(same, "{name} of the tool port");
            }
            deps.home_directory.clear();
            assert!(tool_port_deps(&deps, getter()).home.is_none());
        }

        /// The agent's runtime holds the tool port, as the factory hands it in. Once the bridge
        /// and that runtime are let go nothing keeps them, before a first use and after one.
        #[test]
        fn a_dropped_bridge_and_its_agent_leave_no_ring() {
            let mut kept = Vec::new();
            for used in [false, true] {
                let place = scratch("script-workflow-methods-ring");
                let agent: Arc<Mutex<Weak<AgentRuntime>>> = Arc::default();
                let mut deps = deps(&place, &Arc::default());
                let asked = agent.clone();
                deps.get_runtime = Arc::new(move || {
                    let agent = asked.lock().expect("the agent").upgrade();
                    agent.ok_or_else(|| RuntimeError::new("no agent"))
                });
                let bridge = ScriptWorkflowBridge::new(deps);
                let runtime = agent_runtime(&place, Some(bridge.workflow_port()));
                let watched = Arc::downgrade(&runtime);
                *agent.lock().expect("the agent") = watched.clone();
                if used {
                    bridge.list_script_workflows(None).expect("a list");
                }
                drop(bridge);
                drop(runtime);
                if watched.upgrade().is_some() {
                    kept.push(if used { "after a use" } else { "without a use" });
                }
            }
            assert!(kept.is_empty(), "the agent's runtime is kept: {kept:?}");
        }

        /// Answers a meta that is plain JSON.
        struct PlainMetas;

        impl MetaEvaluator for PlainMetas {
            fn evaluate(&self, input: Vec<u8>, _: &CancelToken) -> RtResult<ChildOutput> {
                let input: Value = serde_json::from_slice(&input).expect("the input");
                let meta: Value = serde_json::from_str(&text(&input["expression"])).expect("JSON");
                Ok(ChildOutput {
                    status: Some(0),
                    signal: None,
                    stdout: json!({ "ok": true, "value": meta })
                        .to_string()
                        .into_bytes(),
                    stderr: Vec::new(),
                    truncated: false,
                    timed_out: false,
                })
            }
        }

        /// The model's tool has started a run, which stands at the boundary and ends only when the
        /// test lets it: the drop cancels it, does not wait for it, and no start follows.
        #[test]
        fn a_dropped_bridge_cancels_the_runs_of_its_tool_port() {
            let place = scratch("script-workflow-methods-drop");
            let (told, tokens) = std::sync::mpsc::channel();
            let (may_end, ended) = (Arc::new(Latch::default()), Arc::new(Latch::default()));
            let (waits, ends) = (may_end.clone(), ended.clone());
            let mut deps = deps(&place, &Arc::default());
            deps.storage_root = format!("{place}/storage");
            deps.evaluator = Arc::new(PlainMetas);
            deps.prepare_user_execution_boundary = Arc::new(move |options| {
                let token = options.and_then(|options| options.abort_signal.clone());
                let token = token.expect("the run's token");
                let _ = told.send(token.clone());
                waits.wait_for(1);
                ends.arrive();
                Err(RuntimeError::new("the run ends"))
            });
            let bridge = ScriptWorkflowBridge::new(deps);
            let port = bridge.workflow_port();
            let request = serde_json::from_value(json!({
                "script": "export const meta = {\"name\":\"A\",\"description\":\"B\"};\n",
                "parentToolCallId": "call_1", "sessionId": "sess_parent",
                "trace": { "traceId": "trace_request" },
                "workingDirectory": place, "workspaceRoot": place,
            }))
            .expect("a request");
            port.start(&request, &CancelToken::new()).expect("a start");
            let token = tokens.recv_timeout(LIMIT).expect("the run begins");
            assert!(!token.is_cancelled(), "cancelled before the drop");
            drop(bridge);
            assert_eq!(*ended.count.lock().expect("the end"), 0, "the drop waited");
            assert!(token.is_cancelled(), "the run goes on");
            may_end.arrive();
            assert!(ended.wait_for(1), "the run does not end");
            let refused = port.start(&request, &CancelToken::new()).err();
            assert_eq!(refused, Some(PortError::failed(CLOSED)));
        }

        /// The configuration changes between two agents: each is made of the one that stands then.
        #[test]
        fn each_agent_is_made_of_the_configuration_of_its_moment() {
            use zc_core::runtime::methods::config::on_runtime;

            use crate::app::script_workflow_child_runtime::{
                CreateScriptWorkflowAgentRuntimeInput, create_script_workflow_agent_runtime,
            };

            let place = scratch("script-workflow-methods-config");
            let mut deps = deps(&place, &Arc::default());
            let plan = Arc::new(AtomicBool::new(false));
            let asked = Arc::new(AtomicUsize::new(0));
            let (now, count) = (plan.clone(), asked.clone());
            deps.runtime_config = Arc::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
                AgentRuntimeConfig {
                    plan_enabled: Some(now.load(Ordering::SeqCst)),
                    ..AgentRuntimeConfig::default()
                }
            });
            let agent_runtime = (deps.get_runtime)().expect("the agent's runtime");
            let made = runtime_deps(&deps, agent_runtime);
            let request = serde_json::from_value(json!({ "prompt": "do it" })).expect("a request");
            let agent = |id: &str| {
                let child =
                    create_script_workflow_agent_runtime(CreateScriptWorkflowAgentRuntimeInput {
                        child_session_id: id.to_string(),
                        deps: &made.agent,
                        request: &request,
                        trace_context: TraceContext::new(TRACE),
                        config_overrides: None,
                        workflow_submit_port: None,
                        workflow_submit_schema: None,
                        workflow_escalate_port: None,
                        model_request_admission: None,
                        interaction_description: None,
                        browser_control_port: None,
                    });
                on_runtime::get_plan_enabled(&child.expect("an agent"))
            };
            let first = agent("sess_child_1");
            plan.store(true, Ordering::SeqCst);
            let second = agent("sess_child_2");
            assert_eq!([first, second], [false, true], "the two agents");
            assert_eq!(asked.load(Ordering::SeqCst), 2, "once for each agent");
        }

        #[test]
        fn the_bridge_answers_through_the_real_runtime() {
            let place = scratch("script-workflow-methods-bridge");
            let asked = Arc::new(AtomicUsize::new(0));
            let bridge = ScriptWorkflowBridge::new(deps(&place, &asked));
            let _port: Arc<dyn WorkflowPort> = bridge.workflow_port();
            assert_eq!(bridge.close(CancelReason::User, LIMIT), 0);
            assert_eq!(asked.load(Ordering::SeqCst), 0, "a close made a runtime");

            let list = bridge.list_script_workflows(None).expect("a list");
            assert_eq!(list.trace_id.as_deref(), Some(TRACE));
            assert!(list.run_id.is_none() && list.status.is_none());
            let status = bridge.script_workflow_status(None).expect("a status");
            assert_eq!(status.response, "No workflow run found.");
            assert!(status.run_id.is_none() && status.status.is_none());
            let error = bridge.resume_workflow_script("run_x", None).err();
            let error = error.expect("no such run").to_string();
            assert_eq!(error, "Workflow run not found: run_x");
            let options = SubmitPromptOptions {
                trace_context: Some(TraceContext::new("trace_call")),
                ..SubmitPromptOptions::default()
            };
            let input = RunWorkflowScriptInput {
                script_path: format!("{place}/none.workflow.js"),
                ..RunWorkflowScriptInput::default()
            };
            let error = bridge.run_workflow_script(&input, Some(&options)).err();
            assert_eq!(error.expect("a refusal").to_string(), "met trace_call");
            let cancel = CancelToken::new();
            let validated = bridge.validate_workflow_script(&input.script_path, &cancel);
            assert!(validated.is_err(), "a script that is not there");
            assert_eq!(asked.load(Ordering::SeqCst), 1, "the getter");
        }
    }
}
