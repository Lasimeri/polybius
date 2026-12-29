//! Port of `apps/zcode-cli/packages/bootstrap/src/app/script-workflow-tool-port.ts`: the port
//! through which the model's Workflow tool starts a script workflow in the background and through
//! which its task is looked at. The original's list of built-in tools does not register that tool
//! (core/src/tool/handlers/index.ts 74 and 147 are comments). Its caller,
//! script_workflow_methods.rs, is called by the step of the factory (`ZCodeAppScriptWorkflows` in
//! create_app.rs), which nothing calls yet.
//!
//! THE GETTER OF THE RUNTIME CAN FAIL and holds nothing alive (the header of
//! script_workflow_methods.rs says who holds whom). Its error is the start's: no launch is stored
//! and no run stays open. The copy of the script is written by then and stays.
//!
//! WHICH SCRIPT IS STARTED, word for word as the original: the first of path, script, name and run
//! to resume that is not empty.
//! - A path is read against the directory of the request; it may lie anywhere, only a script with a
//!   valid meta is taken. The copy in the session's directory runs, never the source.
//! - A name holds letters, digits, dot, dash and underscore, so it cannot leave its directory.
//! - A run to resume is started from its stored path, in place. Read: this file does not check
//!   whose session that run was.
//! - The same name in one session overwrites the copy before it; the form of an id to resume is
//!   checked only behind the writing.
//! - The call's token is looked at before the launch, behind each check of a script and behind the
//!   whole choice: a cancelled look for a name that is nowhere is "not found".
//! - A run that answers "paused" becomes a task that is "running", with a time of its end and an
//!   output that says "failed".
//!
//! THE DIRECTORIES OF NAMES (the owner's ruling on the data root): the project's own directory of
//! this program, then the original's; then the data root of this program in the home, never the
//! original's. Where the project is the home, where no home is handed in, or where that cannot be
//! told, the original's name is not read. The two paths are compared by their texts: links are not
//! followed.
//!
//! THREADS. `start` answers at once; the run goes on, on a thread of the registry named
//! "script-workflow-run", under a token of its own. The call's token ends the launch alone; a
//! waiter's token ends its wait alone. ONE LOCK, `Shared::state`: each step over the maps is one
//! step under it, and it is not held while a script runs, a file or the store is read or written,
//! a line is logged, a token is cancelled or a waiter waits. The end of a run is stored first, then
//! told to its waiters, then logged. One id started twice while the first still runs: the end of
//! the first takes the second's completion away, and a later waiter gets "running" at once, as in
//! the original; a waiter that already waits is woken by the run that it waits for. A waiter that
//! wakes behind both a cancel and the end of its run answers the task, where the original answers
//! whichever came first.
//!
//! RECORDED DEVIATIONS, by the coordinator's rulings:
//! - [`ScriptWorkflowToolPort::close`]: in the original the end of the process ends the runs.
//! - A thread that cannot start and a panic of the run give a failed task with a fixed text; the
//!   panic's payload goes no further than the process's own panic hook. A run that close cancelled is a cancelled task, not logged.
//! - A launch that is cancelled is `PortError::Cancelled`; the original's text "Workflow launch
//!   cancelled" is lost. The reader of a script takes the call's token too.
//! - The log line of a failed run holds the error's name, not its message.
//! - `runtime.resume` (lines 87 to 88) is not built: every source has a path, so no row reaches it.
//! - `args: null` is no arguments here: `WorkflowInput` of zc-contracts tools/workflow.rs does not
//!   tell them apart.
//!
//! The home, the process's directory, the clock and the source of ids are handed in. No type here
//! has a debug text. `get_task` takes no cancel token: the contract has none.
//!
//! Rows: lanes/t23/script_workflow_tool_port_probe.out, recorded under node; 24.14.0 is not
//! measured. The start of a run on the real runtime is read, not tested.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemNodeKind, FileSystemOperationOptions, FileSystemPort,
    FileSystemPortError, FileSystemReadTextRequest, FileSystemStatRequest,
    FileSystemWriteTextRequest,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::SessionStorePort;
use zc_contracts::interfaces::shared::SessionId;
use zc_contracts::interfaces::workflow_port::{
    WorkflowOptionalMethod, WorkflowPort, WorkflowStartRequest, WorkflowTaskSnapshot,
    WorkflowTaskStatus,
};
use zc_contracts::logging::logger::{LogContext, LogStatus, Logger};
use zc_contracts::tools::workflow::{
    WORKFLOW_RUN_ID_PATTERN, WorkflowOutput, WorkflowOutputStatus,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::workflow::script::{ScriptWorkflowRunStatus, ScriptWorkflowStorePort};
use zc_core::runtime::types::RuntimeError;
use zc_json::Maybe;
use zc_libs::posix_path;
use zc_rt::registry::Registry;
use zc_rt::{CancelReason, CancelToken, Clock, RtResult};
use zc_shared::data_root::ZCODE_DATA_ROOT_DIR_NAME;
use zc_shared::project_names::{ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME};

use super::script_workflow_meta::{MetaEvaluator, read_workflow_script_document};
use super::script_workflow_runtime::{
    ScriptWorkflowRunInput, ScriptWorkflowRunOptions, ScriptWorkflowRunResponse,
    ScriptWorkflowRuntime,
};
use super::script_workflow_utils::as_script_workflow_store;
use super::types::PromptBoundaryOptions;

const WORKFLOW_SCRIPT_SUFFIX: &str = ".workflow.js";
const THREAD_NAME: &str = "script-workflow-run";
/// What a start answers where the port is closed or its bridge is gone.
pub(super) const CLOSED: &str = "Workflows can no longer be started: the session is closed.";
const NOT_STARTED: &str = "The workflow run could not be started";
const PANICKED: &str = "The workflow run ended in an internal error";
/// How long a waiter sleeps before it looks again; it is woken by its tokens.
const WAIT_STEP: Duration = Duration::from_secs(3_600);

/// `ScriptWorkflowToolPortDeps`, with what the original takes from its process.
pub struct ScriptWorkflowToolPortDeps {
    pub file_system: Arc<dyn FileSystemPort>,
    /// `getRuntime`: asked once for each start, on the thread of the call. Its error ends that
    /// start before a launch is stored.
    pub get_runtime:
        Arc<dyn Fn() -> Result<Arc<ScriptWorkflowRuntime>, RuntimeError> + Send + Sync>,
    pub logger: Option<Arc<dyn Logger>>,
    pub session_id: SessionId,
    pub session_store: Arc<dyn SessionStorePort>,
    pub storage_root: String,
    pub trace_context: TraceContext,
    pub working_directory: String,
    /// Evaluates the meta of a script.
    pub evaluator: Arc<dyn MetaEvaluator>,
    pub clock: Arc<dyn Clock>,
    /// Answers a new UUID.
    pub random_uuid: Arc<dyn Fn() -> String + Send + Sync>,
    /// The user's home; without one the names of the user are not looked for.
    pub home: Option<String>,
    /// The directory of the process.
    pub process_cwd: String,
}

type RunResult = Result<ScriptWorkflowRunResponse, RuntimeError>;
/// Runs one script to its end.
type Runner =
    Box<dyn FnOnce(ScriptWorkflowRunInput, &ScriptWorkflowRunOptions) -> RunResult + Send>;
/// Starts the thread of a run.
type Spawn = Arc<dyn Fn(Box<dyn FnOnce() + Send>) -> RtResult<()> + Send + Sync>;

/// The end of one run, for its waiters.
struct Completion {
    ended: CancelToken,
    snapshot: OnceLock<WorkflowTaskSnapshot>,
}

/// A run that was started.
struct Launch {
    number: u64,
    run_id: String,
    name: Option<String>,
    script_path: String,
    started_at: i64,
    completion: Arc<Completion>,
}

#[derive(Default)]
struct State {
    /// `launchSnapshots`, by the id of the run.
    launches: HashMap<String, WorkflowTaskSnapshot>,
    /// `completionSnapshots`, by the id of the run.
    completions: HashMap<String, Arc<Completion>>,
    /// The tokens of the runs that have not ended, by the number of the launch.
    open: HashMap<u64, CancelToken>,
    launched: u64,
    closed: bool,
}

/// What a run's thread needs behind the call that started it.
struct Shared {
    clock: Arc<dyn Clock>,
    logger: Option<Arc<dyn Logger>>,
    /// `deps.traceContext.traceId`.
    trace_id: String,
    state: Mutex<State>,
    /// Fires when the port is closed and no run is open.
    idle: CancelToken,
}

/// `createScriptWorkflowToolPort(deps)`.
pub struct ScriptWorkflowToolPort {
    shared: Arc<Shared>,
    file_system: Arc<dyn FileSystemPort>,
    evaluator: Arc<dyn MetaEvaluator>,
    store: Option<Arc<dyn ScriptWorkflowStorePort>>,
    get_runner: Box<dyn Fn() -> Result<Runner, RuntimeError> + Send + Sync>,
    spawn: Spawn,
    random_uuid: Arc<dyn Fn() -> String + Send + Sync>,
    session_id: SessionId,
    storage_root: String,
    working_directory: String,
    home: Option<String>,
    process_cwd: String,
}

/// `ResolvedWorkflowSource`; the path is always there.
struct Source {
    name: Option<String>,
    script_path: String,
}

fn spawn_run(job: Box<dyn FnOnce() + Send>) -> RtResult<()> {
    Registry::global().try_spawn(THREAD_NAME, job).map(drop)
}

impl ScriptWorkflowToolPort {
    pub fn new(deps: ScriptWorkflowToolPortDeps) -> ScriptWorkflowToolPort {
        let get_runtime = deps.get_runtime;
        ScriptWorkflowToolPort {
            shared: Arc::new(Shared {
                clock: deps.clock,
                logger: deps.logger,
                trace_id: deps.trace_context.trace_id.to_string(),
                state: Mutex::default(),
                idle: CancelToken::new(),
            }),
            file_system: deps.file_system,
            evaluator: deps.evaluator,
            store: as_script_workflow_store(&deps.session_store),
            get_runner: Box::new(move || {
                let runtime = get_runtime()?;
                Ok(Box::new(move |input, options| {
                    runtime.run(input, Some(options))
                }))
            }),
            spawn: Arc::new(spawn_run),
            random_uuid: deps.random_uuid,
            session_id: deps.session_id,
            storage_root: deps.storage_root,
            working_directory: deps.working_directory,
            home: deps.home,
            process_cwd: deps.process_cwd,
        }
    }

    /// Cancels every open run, waits for their ends up to `limit` on the clock that was handed in,
    /// and answers how many had not ended. From here on [`WorkflowPort::start`] is refused.
    pub fn close(&self, reason: CancelReason, limit: Duration) -> usize {
        let shared = &self.shared;
        let open: Vec<CancelToken> = {
            let mut state = shared.state();
            state.closed = true;
            state.open.values().cloned().collect()
        };
        if open.is_empty() {
            return 0;
        }
        for token in open {
            token.cancel(reason.clone());
        }
        // An error is the end of the last run, no error the end of the limit.
        let _ = shared.clock.sleep(limit, &shared.idle);
        shared.state().open.len()
    }

    /// `resolveWorkflowToolSource`.
    fn source(
        &self,
        request: &WorkflowStartRequest,
        cancel: &CancelToken,
    ) -> Result<Source, PortError> {
        let input = &request.input;
        if let Some(path) = given(&input.script_path) {
            let path = posix_path::resolve(
                &self.process_cwd,
                &[request.working_directory.as_str(), path],
            );
            self.validate(&path, request, cancel)?;
            let script_path = self.persist_copy(request, &path, cancel)?;
            self.validate(&script_path, request, cancel)?;
            return Ok(Source {
                name: None,
                script_path,
            });
        }
        if let Some(script) = given(&input.script) {
            let script_path = self.persist(request, script.to_string(), cancel)?;
            self.validate(&script_path, request, cancel)?;
            return Ok(Source {
                name: None,
                script_path,
            });
        }
        if let Some(name) = given(&input.name) {
            let path = self.named_path(name, &request.trace, cancel)?;
            let script_path = self.persist_copy(request, &path, cancel)?;
            self.validate(&script_path, request, cancel)?;
            return Ok(Source {
                name: Some(name.to_string()),
                script_path,
            });
        }
        if let Some(run_id) = given(&input.resume_from_run_id) {
            return self.stored_source(run_id);
        }
        Err(PortError::failed(
            "Workflow requires scriptPath, script, name, or resumeFromRunId.",
        ))
    }

    /// `persistScriptCopy`.
    fn persist_copy(
        &self,
        request: &WorkflowStartRequest,
        source: &str,
        cancel: &CancelToken,
    ) -> Result<String, PortError> {
        let read = FileSystemReadTextRequest {
            path: source.to_string(),
            encoding: None,
            max_bytes: None,
            trace: Some(request.trace.clone()),
        };
        let options = FileSystemOperationOptions::default();
        let script = self.file_system.read_text_file(&read, &options, cancel);
        let script = script.map_err(|error| file_error(error, cancel))?;
        self.persist(request, script.content, cancel)
    }

    /// `persistInlineScript`, and the writing of a copy.
    fn persist(
        &self,
        request: &WorkflowStartRequest,
        content: String,
        cancel: &CancelToken,
    ) -> Result<String, PortError> {
        let path = self.session_script_path(request)?;
        let write = FileSystemWriteTextRequest {
            path: path.clone(),
            content,
            encoding: None,
            line_endings: None,
            create_parents: Some(true),
            atomic: Some(true),
            expected_revision: None,
            trace: Some(request.trace.clone()),
        };
        let options = FileSystemOperationOptions::default();
        let written = self.file_system.write_text_file(&write, &options, cancel);
        written.map_err(|error| file_error(error, cancel))?;
        Ok(path)
    }

    /// `sessionWorkflowScriptPath`.
    fn session_script_path(&self, request: &WorkflowStartRequest) -> Result<String, PortError> {
        let file = match given(&request.input.name) {
            Some(name) => workflow_file_name(name)?,
            None => format!(
                "{}{WORKFLOW_SCRIPT_SUFFIX}",
                safe_id(&request.parent_tool_call_id)
            ),
        };
        let root = self.storage_root.as_str();
        let session = self.session_id.as_str();
        Ok(posix_path::join(&[
            root,
            "cli",
            "sessions",
            session,
            "workflows",
            &file,
        ]))
    }

    /// `resolveNamedWorkflowPath`. The original's list of built-in workflows is empty.
    fn named_path(
        &self,
        name: &str,
        trace: &TraceContext,
        cancel: &CancelToken,
    ) -> Result<String, PortError> {
        let file = workflow_file_name(name)?;
        let project = self.working_directory.as_str();
        let home = self.home.as_deref();
        let mut candidates = vec![posix_path::join(&[
            project,
            PROJECT_DIR_NAME,
            "workflows",
            &file,
        ])];
        if home.and_then(|home| is_same_directory(project, home)) == Some(false) {
            let original = [project, ORIGINAL_PROJECT_DIR_NAME, "workflows", &file];
            candidates.push(posix_path::join(&original));
        }
        if let Some(home) = home.filter(|home| posix_path::is_absolute(home)) {
            let user = [home, ZCODE_DATA_ROOT_DIR_NAME, "workflows", &file];
            candidates.push(posix_path::join(&user));
        }
        for path in candidates {
            if self.is_readable_file(&path, trace, cancel)? {
                return Ok(path);
            }
        }
        Err(PortError::failed(format!("Workflow not found: {name}")))
    }

    /// `isReadableFile`: whether a file stands there; only "not found" is no.
    fn is_readable_file(
        &self,
        path: &str,
        trace: &TraceContext,
        cancel: &CancelToken,
    ) -> Result<bool, PortError> {
        let request = FileSystemStatRequest {
            path: path.to_string(),
            trace: Some(trace.clone()),
        };
        let options = FileSystemOperationOptions::default();
        match self.file_system.stat(&request, &options, cancel) {
            Ok(stat) => Ok(stat.kind == FileSystemNodeKind::File),
            Err(error) if error.code == FileSystemErrorCode::NotFound => Ok(false),
            Err(error) => Err(file_error(error, cancel)),
        }
    }

    /// `findResumeSource`.
    fn stored_source(&self, run_id: &str) -> Result<Source, PortError> {
        let store = self.store.as_ref().ok_or_else(|| {
            PortError::failed("Script workflow store is not available for this session store.")
        })?;
        let run = store.get_script_workflow_run(run_id)?;
        let run =
            run.ok_or_else(|| PortError::failed(format!("Workflow run not found: {run_id}")))?;
        let script_path = run.script_path.filter(|path| !path.is_empty());
        let script_path = script_path.ok_or_else(|| {
            PortError::failed(format!("Workflow run has no script path: {run_id}"))
        })?;
        Ok(Source {
            name: Some(run.name),
            script_path,
        })
    }

    /// `validateScriptPath`.
    fn validate(
        &self,
        path: &str,
        request: &WorkflowStartRequest,
        cancel: &CancelToken,
    ) -> Result<(), PortError> {
        read_workflow_script_document(
            self.file_system.as_ref(),
            self.evaluator.as_ref(),
            path,
            &self.process_cwd,
            &request.trace,
            cancel,
        )?;
        Ok(cancel.check()?)
    }

    /// The task by its store's record, else as the launch left it.
    fn current(&self, task_id: &str) -> Result<Option<WorkflowTaskSnapshot>, PortError> {
        let stored = self.stored_snapshot(task_id)?;
        Ok(stored.or_else(|| self.shared.state().launches.get(task_id).cloned()))
    }

    /// `getWorkflowTaskSnapshot`.
    fn stored_snapshot(&self, task_id: &str) -> Result<Option<WorkflowTaskSnapshot>, PortError> {
        let Some(store) = &self.store else {
            return Ok(None);
        };
        let Some(run) = store.get_script_workflow_run(task_id)? else {
            return Ok(None);
        };
        let status = workflow_task_status(run.status);
        let output = (status != WorkflowTaskStatus::Running).then(|| WorkflowOutput {
            background_task_id: run.id.clone(),
            name: Some(run.name.clone()),
            response: format!(
                "Workflow {}: {}",
                json!(status).as_str().unwrap_or(""),
                run.id
            ),
            run_id: run.id.clone(),
            script_path: run.script_path,
            status: output_status(run.status),
            trace_id: self.shared.trace_id.clone(),
        });
        Ok(Some(WorkflowTaskSnapshot {
            completed_at: run.completed_at.filter(|at| *at != 0),
            description: Some(run.name.clone()),
            error: run.failure.value_ref().and_then(failure_message),
            name: Some(run.name),
            output,
            run_id: run.id.clone(),
            started_at: run.started_at.unwrap_or(run.created_at),
            status,
            task_id: run.id,
        }))
    }
}

impl WorkflowPort for ScriptWorkflowToolPort {
    fn implements(&self, method: WorkflowOptionalMethod) -> bool {
        match method {
            WorkflowOptionalMethod::GetTask | WorkflowOptionalMethod::WaitForTask => true,
        }
    }

    fn start(
        &self,
        request: &WorkflowStartRequest,
        cancel: &CancelToken,
    ) -> Result<WorkflowOutput, PortError> {
        if self.shared.state().closed {
            return Err(PortError::failed(CLOSED));
        }
        cancel.check()?;
        let source = self.source(request, cancel)?;
        cancel.check()?;
        let resumed = request.input.resume_from_run_id.clone();
        let run_id = resumed
            .clone()
            .unwrap_or_else(|| format!("wf_{}", (self.random_uuid)()));
        if !WORKFLOW_RUN_ID_PATTERN.is_match(&run_id) {
            let message = format!("Invalid workflow run id: {run_id}");
            return Err(PortError::failed(message));
        }
        let token = CancelToken::new();
        // Before the launch is stored: an error or a panic here leaves no run open.
        let runner = (self.get_runner)()
            .map_err(|error| super::script_workflow_runtime::port_error(&error))?;
        let launch = self.shared.open(&run_id, &source, &token)?;
        let input = ScriptWorkflowRunInput {
            args: request
                .input
                .args
                .clone()
                .map_or(Maybe::Absent, Maybe::Value),
            resume_from_run_id: resumed,
            run_id: Some(run_id.clone()),
            script_path: source.script_path.clone(),
        };
        let options = ScriptWorkflowRunOptions {
            boundary: PromptBoundaryOptions {
                abort_signal: Some(token),
                trace_context: None,
            },
            on_event: None,
        };
        let launch = Arc::new(launch);
        let (shared, run) = (self.shared.clone(), launch.clone());
        let started = (self.spawn)(Box::new(move || {
            let ended = catch_unwind(AssertUnwindSafe(|| runner(input, &options)));
            shared.end(
                &run,
                ended.unwrap_or_else(|_| Err(RuntimeError::new(PANICKED))),
            );
        }));
        if started.is_err() {
            self.shared
                .end(&launch, Err(RuntimeError::new(NOT_STARTED)));
        }
        Ok(WorkflowOutput {
            background_task_id: run_id.clone(),
            name: source.name,
            response: format!(
                "Workflow started as {run_id}. Use /workflows {run_id} to watch progress."
            ),
            run_id,
            script_path: Some(source.script_path),
            status: WorkflowOutputStatus::Backgrounded,
            trace_id: request.trace.trace_id.to_string(),
        })
    }

    fn get_task(&self, task_id: &str) -> Result<Option<WorkflowTaskSnapshot>, PortError> {
        self.current(task_id)
    }

    fn wait_for_task(
        &self,
        task_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<WorkflowTaskSnapshot>, PortError> {
        let current = self.current(task_id)?;
        if !matches!(&current, Some(task) if task.status == WorkflowTaskStatus::Running) {
            return Ok(current);
        }
        let completion = self.shared.state().completions.get(task_id).cloned();
        let Some(completion) = completion else {
            return Ok(current);
        };
        let either = CancelToken::any(&[completion.ended.clone(), cancel.clone()]);
        loop {
            if let Some(snapshot) = completion.snapshot.get() {
                return Ok(Some(snapshot.clone()));
            }
            cancel.check()?;
            either.wait(WAIT_STEP);
        }
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stores a run as started, in one step; refused where the port was closed meanwhile.
    fn open(
        &self,
        run_id: &str,
        source: &Source,
        token: &CancelToken,
    ) -> Result<Launch, PortError> {
        let started_at = self.clock.wall_ms();
        let completion = Arc::new(Completion {
            ended: CancelToken::new(),
            snapshot: OnceLock::new(),
        });
        let mut state = self.state();
        if state.closed {
            return Err(PortError::failed(CLOSED));
        }
        state.launched += 1;
        let launch = Launch {
            number: state.launched,
            run_id: run_id.to_string(),
            name: source.name.clone(),
            script_path: source.script_path.clone(),
            started_at,
            completion: completion.clone(),
        };
        let snapshot = launch.snapshot(WorkflowTaskStatus::Running);
        state.launches.insert(launch.run_id.clone(), snapshot);
        state.completions.insert(launch.run_id.clone(), completion);
        state.open.insert(launch.number, token.clone());
        Ok(launch)
    }

    /// Stores the end of a run, wakes its waiters, then logs a failure.
    fn end(&self, launch: &Launch, result: RunResult) {
        let mut failed = None;
        let mut snapshot = match result {
            Ok(result) => WorkflowTaskSnapshot {
                description: Some(launch.name.clone().unwrap_or_else(|| result.run_id.clone())),
                output: Some(WorkflowOutput {
                    background_task_id: result.run_id.clone(),
                    name: launch.name.clone(),
                    response: result.response,
                    run_id: result.run_id,
                    script_path: Some(launch.script_path.clone()),
                    status: output_status(result.status),
                    trace_id: self.trace_id.clone(),
                }),
                ..launch.snapshot(workflow_task_status(result.status))
            },
            Err(RuntimeError::Cancelled(_)) => launch.snapshot(WorkflowTaskStatus::Cancelled),
            Err(error) => {
                failed = Some(error.name().to_string());
                WorkflowTaskSnapshot {
                    error: Some(error.message()),
                    ..launch.snapshot(WorkflowTaskStatus::Failed)
                }
            }
        };
        snapshot.completed_at = Some(self.clock.wall_ms());
        let _ = launch.completion.snapshot.set(snapshot.clone());
        let idle = {
            let mut state = self.state();
            state.launches.insert(launch.run_id.clone(), snapshot);
            state.completions.remove(&launch.run_id);
            state.open.remove(&launch.number);
            state.closed && state.open.is_empty()
        };
        launch.completion.ended.cancel(CancelReason::Superseded);
        if idle {
            self.idle.cancel(CancelReason::Superseded);
        }
        if let (Some(name), Some(logger)) = (failed, &self.logger) {
            let mut context = LogContext {
                event: Some("workflow.tool.background_failed".to_string()),
                module: Some("bootstrap.workflow".to_string()),
                status: Some(LogStatus::Failed),
                ..LogContext::default()
            };
            context
                .extra
                .insert("runId".to_string(), json!(launch.run_id));
            context.extra.insert("errorName".to_string(), json!(name));
            let message = "Background workflow failed before status was persisted";
            logger.error(message, None, Some(&context));
        }
    }
}

impl Launch {
    /// The task without an end, an error or an output.
    fn snapshot(&self, status: WorkflowTaskStatus) -> WorkflowTaskSnapshot {
        WorkflowTaskSnapshot {
            completed_at: None,
            description: Some(self.name.clone().unwrap_or_else(|| self.run_id.clone())),
            error: None,
            name: self.name.clone(),
            output: None,
            run_id: self.run_id.clone(),
            started_at: self.started_at,
            status,
            task_id: self.run_id.clone(),
        }
    }
}

/// A text that is there and not empty.
fn given(text: &Option<String>) -> Option<&str> {
    text.as_deref().filter(|text| !text.is_empty())
}

/// A failure of the file system, or the cancel that it observed.
fn file_error(error: FileSystemPortError, cancel: &CancelToken) -> PortError {
    match cancel.reason() {
        Some(reason) if error.code == FileSystemErrorCode::Cancelled => {
            PortError::Cancelled(reason)
        }
        _ => PortError::named(FileSystemPortError::NAME, error.message),
    }
}

/// Whether two paths name one directory, by their texts behind a cleaning of `.`, `..` and a
/// closing separator; none where a path is not absolute, so that it cannot be told.
fn is_same_directory(one: &str, other: &str) -> Option<bool> {
    let clean = |path: &str| {
        let path = posix_path::is_absolute(path).then(|| posix_path::normalize(path))?;
        Some(path.trim_end_matches('/').to_string())
    };
    Some(clean(one)? == clean(other)?)
}

/// `workflowFileName`.
fn workflow_file_name(name: &str) -> Result<String, PortError> {
    if name.is_empty() || !name.chars().all(is_plain) {
        return Err(PortError::failed(
            "Workflow name must contain only letters, numbers, dot, dash, or underscore.",
        ));
    }
    if name.ends_with(WORKFLOW_SCRIPT_SUFFIX) {
        return Ok(name.to_string());
    }
    Ok(format!("{name}{WORKFLOW_SCRIPT_SUFFIX}"))
}

fn is_plain(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, '_' | '.' | '-')
}

/// `safeId`: one underscore for each UTF-16 unit of another character.
fn safe_id(value: &str) -> String {
    let safe = |letter: char| match is_plain(letter) {
        true => letter.to_string(),
        false => "_".repeat(letter.len_utf16()),
    };
    value.chars().map(safe).collect()
}

/// `workflowTaskStatus`; its "lost" is for a status that the port's type does not have.
fn workflow_task_status(status: ScriptWorkflowRunStatus) -> WorkflowTaskStatus {
    match status {
        ScriptWorkflowRunStatus::Completed => WorkflowTaskStatus::Completed,
        ScriptWorkflowRunStatus::Failed => WorkflowTaskStatus::Failed,
        ScriptWorkflowRunStatus::Cancelled => WorkflowTaskStatus::Cancelled,
        ScriptWorkflowRunStatus::Pending
        | ScriptWorkflowRunStatus::Running
        | ScriptWorkflowRunStatus::Paused => WorkflowTaskStatus::Running,
    }
}

fn output_status(status: ScriptWorkflowRunStatus) -> WorkflowOutputStatus {
    match status {
        ScriptWorkflowRunStatus::Completed => WorkflowOutputStatus::Completed,
        _ => WorkflowOutputStatus::Failed,
    }
}

/// `failureMessage`.
fn failure_message(failure: &Value) -> Option<String> {
    match failure {
        Value::Null | Value::Bool(false) => None,
        Value::String(text) => (!text.is_empty()).then(|| text.clone()),
        Value::Number(number) if number.as_f64() == Some(0.0) => None,
        Value::Object(failure) => match failure.get("message") {
            Some(message) => message.as_str().map(str::to_string),
            None => Some(js_text(&json!({}))),
        },
        other => Some(js_text(other)),
    }
}

/// JavaScript's `String(value)`; in a list, nothing stands for `null`.
fn js_text(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => zc_json::number::to_js_string(number.as_f64().unwrap_or(f64::NAN)),
        Value::String(text) => text.clone(),
        Value::Array(items) => {
            let text = |item: &Value| match item {
                Value::Null => String::new(),
                item => js_text(item),
            };
            items.iter().map(text).collect::<Vec<_>>().join(",")
        }
        Value::Object(_) => "[object Object]".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, Sender, channel};

    use serde_json::Map;
    use zc_contracts::interfaces::file_system_port::*;
    use zc_contracts::workflow::script::*;
    use zc_rt::FakeClock;
    use zc_rt::child::ChildOutput;
    use zc_shared::data_root::ORIGINAL_DATA_ROOT_DIR_NAME;

    use super::*;

    const ROWS: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../lanes/t23/script_workflow_tool_port_probe.out"
    );
    /// The longest wait of a test.
    const LIMIT: Duration = Duration::from_secs(20);

    fn typed<T: serde::de::DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).expect("a value of the type")
    }

    /// The doubles of one case.
    struct World {
        input: Value,
        calls: Mutex<Vec<Value>>,
        files: Mutex<Map<String, Value>>,
        runs: Mutex<Value>,
        /// The calls of the file system, the one that cancels, and what it cancels.
        abort: Mutex<(u64, Option<u64>, CancelToken)>,
        tokens: Mutex<Vec<CancelToken>>,
        held: Mutex<Vec<Sender<RunResult>>>,
        running: Sender<()>,
    }

    impl World {
        fn tell(&self, call: Value) {
            self.calls.lock().expect("the calls").push(call);
        }

        fn file_call<T>(
            &self,
            method: &str,
            request: Value,
            cancel: &CancelToken,
            answer: impl FnOnce() -> Option<T>,
        ) -> Result<T, FileSystemPortError> {
            let failed = |code: Value, message: String| {
                Err(create_file_system_error(FileSystemErrorDetails {
                    code: typed(code),
                    path: None,
                    message,
                    cause: None,
                }))
            };
            let mut request = request;
            let path = request["path"].as_str().expect("a path").to_string();
            if path.contains(ORIGINAL_PROJECT_DIR_NAME) && self.input["both"].is_null() {
                // The look that the original does not do: it knows one name for the project.
                return failed(json!("not_found"), String::new());
            }
            let trace = request.as_object_mut().expect("a request").remove("trace");
            let signal = match request.get("maxBytes") {
                Some(_) => "not compared",
                None if cancel.is_cancelled() => "aborted",
                None => "open",
            };
            let trace = &trace.expect("a trace")["traceId"];
            self.tell(json!([method, request, { "trace": trace, "signal": signal }]));
            {
                let mut abort = self.abort.lock().expect("the abort");
                abort.0 += 1;
                if abort.1 == Some(abort.0) {
                    abort.2.cancel(CancelReason::User);
                }
            }
            let error = &self.input["errors"][format!("{method} {path}")];
            if let Some(plain) = error["plain"].as_str() {
                return failed(json!("io_error"), plain.to_string());
            }
            if let Some(message) = error["message"].as_str() {
                return failed(error["code"].clone(), message.to_string());
            }
            match answer() {
                Some(answer) => Ok(answer),
                None => failed(json!("not_found"), format!("File not found: {path}")),
            }
        }

        fn file(&self, path: &str) -> Option<String> {
            let files = self.files.lock().expect("the files");
            files
                .get(path)
                .map(|text| text.as_str().expect("a text").to_string())
        }
    }

    macro_rules! no_call {
        ($($name:ident($($request:ty),*) -> $answer:ty;)*) => {$(
            fn $name(&self, $(_: $request),*) -> $answer {
                unreachable!("this file does not call it")
            }
        )*};
    }

    type Options<'a> = &'a FileSystemOperationOptions;
    type Io<T> = Result<T, FileSystemPortError>;
    type Stored<T> = Result<T, PortError>;

    impl FileSystemPort for World {
        fn stat(
            &self,
            request: &FileSystemStatRequest,
            _: Options<'_>,
            cancel: &CancelToken,
        ) -> Io<FileSystemStatResult> {
            let path = &request.path;
            self.file_call("stat", json!(request), cancel, || {
                let kind = self.input["kinds"].get(path).cloned();
                let kind = kind.or_else(|| self.file(path).map(|_| json!("file")))?;
                Some(typed(json!({ "path": path, "kind": kind, "sizeBytes": 0 })))
            })
        }
        fn read_text_file(
            &self,
            request: &FileSystemReadTextRequest,
            _: Options<'_>,
            cancel: &CancelToken,
        ) -> Io<FileSystemReadTextResult> {
            self.file_call("readTextFile", json!(request), cancel, || {
                Some(FileSystemReadTextResult {
                    path: request.path.clone(),
                    content: self.file(&request.path)?,
                    encoding: FileSystemTextEncoding::Utf8,
                    line_endings: None,
                    bytes_read: 0,
                    size_bytes: 0,
                    truncated: self.input["truncated"] == json!(true),
                    revision: None,
                })
            })
        }
        fn write_text_file(
            &self,
            request: &FileSystemWriteTextRequest,
            _: Options<'_>,
            cancel: &CancelToken,
        ) -> Io<FileSystemWriteTextResult> {
            self.file_call("writeTextFile", json!(request), cancel, || {
                let mut files = self.files.lock().expect("the files");
                files.insert(request.path.clone(), json!(request.content));
                Some(typed(json!({ "path": request.path, "bytesWritten": 0 })))
            })
        }
        no_call! {
            read_binary_file(&FileSystemReadBytesRequest, Options<'_>, &CancelToken) -> Io<FileSystemReadBytesResult>;
            create_directory(&FileSystemCreateDirectoryRequest, Options<'_>, &CancelToken) -> Io<FileSystemCreateDirectoryResult>;
            read_text_file_range(&FileSystemReadTextRangeRequest, Options<'_>, &CancelToken) -> Io<FileSystemReadTextRangeResult>;
            remove_file(&FileSystemRemoveFileRequest, Options<'_>, &CancelToken) -> Io<FileSystemRemoveFileResult>;
            list_directory(&FileSystemListDirectoryRequest, Options<'_>, &CancelToken) -> Io<FileSystemListDirectoryResult>;
            search_files(&FileSystemSearchFilesRequest, Options<'_>, &CancelToken) -> Io<FileSystemSearchFilesResult>;
            search_text(&FileSystemSearchTextRequest, Options<'_>, &CancelToken) -> Io<FileSystemSearchTextResult>;
        }
    }

    impl ScriptWorkflowStorePort for World {
        fn get_script_workflow_run(&self, id: &str) -> Stored<Option<ScriptWorkflowRunRecord>> {
            self.tell(json!(["getScriptWorkflowRun", id]));
            if self.input["store"] == json!("fails") {
                return Err(PortError::failed("disk"));
            }
            let runs = self.runs.lock().expect("the runs");
            Ok(runs.get(id).map(|run| {
                let mut run = run.clone();
                for (name, value) in [
                    ("budgetSpent", json!(0)),
                    ("kind", json!("script")),
                    ("scriptHash", json!("h")),
                ] {
                    run[name] = value;
                }
                typed(run)
            }))
        }
        no_call! {
            append_script_workflow_event(AppendScriptWorkflowEventInput) -> Stored<ScriptWorkflowEventRecord>;
            create_script_workflow_activity(CreateScriptWorkflowActivityInput) -> Stored<ScriptWorkflowActivityRecord>;
            create_script_workflow_run(CreateScriptWorkflowRunInput) -> Stored<ScriptWorkflowRunRecord>;
            create_session_task_link(CreateSessionTaskLinkInput) -> Stored<SessionTaskLinkRecord>;
            find_cached_script_workflow_activity(FindCachedScriptWorkflowActivityInput) -> Stored<Option<ScriptWorkflowActivityRecord>>;
            list_script_workflow_activities(ListScriptWorkflowActivitiesInput) -> Stored<Vec<ScriptWorkflowActivityRecord>>;
            list_script_workflow_events(ListScriptWorkflowEventsInput) -> Stored<Vec<ScriptWorkflowEventRecord>>;
            list_script_workflow_runs(Option<ListScriptWorkflowRunsInput>) -> Stored<Vec<ScriptWorkflowRunRecord>>;
            upsert_script_workflow_definition(UpsertScriptWorkflowDefinitionInput) -> Stored<ScriptWorkflowDefinitionRecord>;
            update_script_workflow_activity(UpdateScriptWorkflowActivityInput) -> Stored<ScriptWorkflowActivityRecord>;
            update_script_workflow_run(UpdateScriptWorkflowRunInput) -> Stored<ScriptWorkflowRunRecord>;
        }
    }

    impl MetaEvaluator for World {
        fn evaluate(&self, input: Vec<u8>, _: &CancelToken) -> RtResult<ChildOutput> {
            let input: Value = serde_json::from_slice(&input).expect("the evaluator's input");
            let expression = input["expression"].as_str().expect("an expression");
            self.tell(json!(["meta", expression]));
            let answer = match serde_json::from_str::<Value>(expression) {
                Ok(value) => json!({ "ok": true, "value": value }),
                Err(_) => json!({ "ok": false, "error": "the meta is refused" }),
            };
            Ok(ChildOutput {
                status: Some(0),
                signal: None,
                stdout: answer.to_string().into_bytes(),
                stderr: Vec::new(),
                truncated: false,
                timed_out: false,
            })
        }
    }

    impl Logger for World {
        fn error(
            &self,
            message: &str,
            error: Option<&(dyn std::error::Error + 'static)>,
            context: Option<&LogContext>,
        ) {
            assert!(error.is_none(), "the log gets the error's name alone");
            self.tell(json!(["log", message, context]));
        }
        no_call! {
            debug(&str, Option<&LogContext>) -> ();
            info(&str, Option<&LogContext>) -> ();
            warn(&str, Option<&LogContext>) -> ();
            child(&LogContext) -> Arc<dyn Logger>;
        }
    }

    /// The port over the doubles, and what tells that a run is there and that its thread is done.
    struct Stage {
        world: Arc<World>,
        port: Arc<ScriptWorkflowToolPort>,
        clock: FakeClock,
        running: Receiver<()>,
        done: Receiver<()>,
    }

    fn stage(input: Value, home: Option<&str>) -> Stage {
        let (running_sender, running) = channel();
        let (done_sender, done) = channel();
        let world = Arc::new(World {
            calls: Mutex::default(),
            files: Mutex::new(input["files"].as_object().cloned().unwrap_or_default()),
            runs: Mutex::new(input["runs"].clone()),
            abort: Mutex::new((0, None, CancelToken::new())),
            tokens: Mutex::default(),
            held: Mutex::default(),
            running: running_sender,
            input,
        });
        let clock = FakeClock::new(1000);
        let store = world.input["store"] != json!("none");
        let logger = world.input["logger"] != json!("none");
        let (runtime, ids) = (world.clone(), world.clone());
        let next = Mutex::new(0);
        let port = Arc::new(ScriptWorkflowToolPort {
            shared: Arc::new(Shared {
                clock: Arc::new(clock.clone()),
                logger: logger.then(|| world.clone() as Arc<dyn Logger>),
                trace_id: "trace_deps".to_string(),
                state: Mutex::default(),
                idle: CancelToken::new(),
            }),
            file_system: world.clone(),
            evaluator: world.clone(),
            store: store.then(|| world.clone() as Arc<dyn ScriptWorkflowStorePort>),
            get_runner: Box::new(move || {
                runtime.tell(json!(["getRuntime"]));
                let world = runtime.clone();
                Ok(Box::new(move |input, options| world.run(input, options)))
            }),
            spawn: Arc::new(move |job| {
                let done = done_sender.clone();
                let job = move || {
                    job();
                    let _ = done.send(());
                };
                Registry::global().try_spawn(THREAD_NAME, job).map(drop)
            }),
            random_uuid: Arc::new(move || {
                ids.tell(json!(["randomUUID"]));
                let mut next = next.lock().expect("the ids");
                *next += 1;
                format!("00000000-0000-4000-8000-{:012}", *next)
            }),
            session_id: typed(json!("sess_deps")),
            storage_root: "/store".to_string(),
            working_directory: "/work/project".to_string(),
            home: home.map(str::to_string),
            process_cwd: "/process".to_string(),
        });
        Stage {
            world,
            port,
            clock,
            running,
            done,
        }
    }

    impl World {
        /// The runtime's `run`: told, then held until the test ends it.
        fn run(
            &self,
            input: ScriptWorkflowRunInput,
            options: &ScriptWorkflowRunOptions,
        ) -> RunResult {
            let mut told = json!({ "runId": input.run_id, "scriptPath": input.script_path });
            if !input.args.is_absent() {
                told["args"] = json!(input.args);
            }
            if let Some(id) = input.resume_from_run_id {
                told["resumeFromRunId"] = json!(id);
            }
            let token = options.boundary.abort_signal.clone().expect("a token");
            assert!(options.on_event.is_none() && options.boundary.trace_context.is_none());
            self.tell(json!(["run", told]));
            self.tokens.lock().expect("the tokens").push(token);
            let (sender, end) = channel();
            self.held.lock().expect("the held runs").push(sender);
            let _ = self.running.send(());
            end.recv_timeout(LIMIT)
                .unwrap_or_else(|_| Err(RuntimeError::new("never ended")))
        }
    }

    fn told<T: serde::Serialize>(result: Result<Option<T>, PortError>) -> Value {
        match result {
            Ok(Some(value)) => json!({ "value": value }),
            Ok(None) => json!({ "none": true }),
            Err(PortError::Cancelled(_)) => json!({ "cancelled": true }),
            Err(PortError::Failed { name, message }) => {
                json!({ "throws": { "name": name, "message": message } })
            }
            Err(PortError::Unsupported { method }) => json!({ "unsupported": method }),
        }
    }

    fn request(start: &Value, directory: Option<&Value>) -> WorkflowStartRequest {
        let mut request = json!({
            "parentToolCallId": "call_1", "sessionId": "sess_request",
            "trace": { "traceId": "trace_request" },
            "workingDirectory": "/work/project/sub", "workspaceRoot": "/work/project",
        });
        if let Some(directory) = directory {
            request["workingDirectory"] = directory.clone();
        }
        for (name, value) in start.as_object().expect("a start") {
            request[name] = value.clone();
        }
        typed(request)
    }

    impl Stage {
        /// Asks on a thread; the answer comes over the channel.
        fn wait(&self, id: &str, cancel: &CancelToken) -> Receiver<Value> {
            let (sender, answer) = channel();
            let (port, id, cancel) = (self.port.clone(), id.to_string(), cancel.clone());
            let ask = move || {
                let _ = sender.send(told(port.wait_for_task(&id, &cancel)));
            };
            drop(Registry::global().spawn("a-waiter", ask));
            answer
        }

        /// As [`Stage::wait`], and comes back when the waiter holds the run's completion.
        fn wait_until_held(&self, id: &str, cancel: &CancelToken) -> Receiver<Value> {
            let holders = || Arc::strong_count(&self.port.shared.state().completions[id]);
            let before = holders();
            let answer = self.wait(id, cancel);
            let limit = std::time::Instant::now() + LIMIT;
            while holders() == before {
                assert!(
                    std::time::Instant::now() < limit,
                    "the waiter does not wait"
                );
                std::thread::yield_now();
            }
            answer
        }

        fn end(&self, run: usize, result: RunResult) {
            let sender = self.world.held.lock().expect("the held runs")[run].clone();
            sender.send(result).expect("the run is held");
            self.done
                .recv_timeout(LIMIT)
                .expect("the run's thread ends");
        }

        fn is_open(&self, id: &str) -> bool {
            self.port.shared.state().completions.contains_key(id)
        }

        /// Plays the steps of a row and answers what the original's answers are compared with.
        fn play(&self) -> Vec<Value> {
            let mut answers = Vec::new();
            let mut waiting: Vec<(usize, CancelToken, Receiver<Value>)> = Vec::new();
            let mut cancel = CancelToken::new();
            for op in self.world.input["ops"]
                .as_array()
                .expect("the steps")
                .clone()
            {
                if op
                    .get("start")
                    .or(op.get("getTask"))
                    .or(op.get("wait"))
                    .is_some()
                {
                    cancel = CancelToken::new();
                    if op["abort"] == json!("before") {
                        cancel.cancel(CancelReason::User);
                    }
                }
                if let Some(start) = op.get("start") {
                    let abort = (0, op["abort"].as_u64(), cancel.clone());
                    *self.world.abort.lock().expect("the abort") = abort;
                    let request = request(start, op.get("workingDirectory"));
                    let answer = self.port.start(&request, &cancel);
                    if answer.is_ok() {
                        self.running.recv_timeout(LIMIT).expect("the run begins");
                    }
                    answers.push(told(answer.map(Some)));
                } else if let Some(id) = op["getTask"].as_str() {
                    answers.push(told(self.port.get_task(id)));
                } else if let Some(id) = op["wait"].as_str() {
                    let held = self.is_open(id) && !cancel.is_cancelled();
                    let stored = self.world.runs.lock().expect("the runs")[id]["status"].clone();
                    if held && (stored.is_null() || stored == json!("running")) {
                        let answer = self.wait_until_held(id, &cancel);
                        waiting.push((answers.len(), cancel.clone(), answer));
                        answers.push(json!({ "open": true }));
                    } else {
                        let answer = self.wait(id, &cancel).recv_timeout(LIMIT);
                        answers.push(answer.expect("a waiter hangs"));
                    }
                } else if let Some(run) = op["end"].as_u64() {
                    let result = match op.get("result") {
                        Some(result) => {
                            let response = result["response"].as_str().unwrap_or("Workflow done.");
                            let status = result.get("status").cloned();
                            Ok(ScriptWorkflowRunResponse {
                                response: response.to_string(),
                                run_id: "wf_result".to_string(),
                                status: typed(status.unwrap_or(json!("completed"))),
                                trace_id: typed(json!("trace_run")),
                            })
                        }
                        None => {
                            let text = op.get("throws").or(op.get("throwsText"));
                            let text = text.and_then(Value::as_str).expect("a text");
                            Err(RuntimeError::new(text))
                        }
                    };
                    self.end(run as usize, result);
                } else if let Some(to) = op["clock"].as_i64() {
                    let by = (to - self.clock.wall_ms()) as u64;
                    self.clock.advance(Duration::from_millis(by));
                } else if let Some(runs) = op.get("runs") {
                    *self.world.runs.lock().expect("the runs") = runs.clone();
                } else {
                    assert_eq!(op["abort"], json!(true), "an unknown step");
                    cancel.cancel(CancelReason::User);
                    // The original answers a cancelled waiter within this step; a thread that has
                    // not woken yet would meet the end of the run that a later step brings.
                    waiting.retain(|(at, cancel, answer)| {
                        if cancel.is_cancelled() {
                            answers[*at] = answer.recv_timeout(LIMIT).expect("a waiter hangs");
                        }
                        !cancel.is_cancelled()
                    });
                }
            }
            for (at, _, answer) in waiting {
                answers[at] = answer.recv_timeout(LIMIT).expect("a waiter hangs");
            }
            answers
        }
    }

    /// The original's calls and answers as this file's are told, by the recorded deviations.
    fn wanted(row: &Value) -> (Vec<Value>, Vec<Value>) {
        let calls = row["calls"]
            .as_array()
            .expect("the calls")
            .iter()
            .map(|call| {
                let mut call = call.clone();
                match call[0].as_str().expect("a name") {
                    "stat" | "writeTextFile" | "readTextFile" => {
                        let checked = call[1].get("maxBytes").is_some();
                        if checked {
                            call[2]["signal"] = json!("not compared");
                        } else if call[2]["signal"] == json!("none") {
                            call[2]["signal"] = json!("open");
                        }
                    }
                    "run" => {
                        if call[1].get("args") == Some(&Value::Null) {
                            call[1].as_object_mut().expect("an input").remove("args");
                        }
                        call.as_array_mut().expect("a call").pop();
                    }
                    "log" => {
                        let mut context = call[3].clone();
                        context["errorName"] = call[2]["name"].clone();
                        call = json!(["log", call[1], context]);
                    }
                    _ => {}
                }
                call
            });
        let plain = row["input"]["errors"].as_object();
        let plain = plain.is_some_and(|all| all.values().any(|error| error.get("plain").is_some()));
        let answers = row["answers"]
            .as_array()
            .expect("the answers")
            .iter()
            .map(|answer| {
                let mut answer = answer.clone();
                if let Some(throws) = answer.get("throws") {
                    if throws.get("type") == Some(&json!("tool_cancelled"))
                        || throws["name"] == json!("AbortError")
                        || throws["message"] == json!("enough")
                    {
                        return json!({ "cancelled": true });
                    }
                    if plain {
                        // The port's file system has no other error.
                        answer["throws"]["name"] = json!(FileSystemPortError::NAME);
                    }
                }
                answer
            });
        (calls.collect(), answers.collect())
    }

    #[test]
    fn every_row_of_the_original_is_answered_alike() {
        let text = std::fs::read_to_string(ROWS).expect("the record");
        let text = text
            .replace(ORIGINAL_DATA_ROOT_DIR_NAME, ZCODE_DATA_ROOT_DIR_NAME)
            .replace(ORIGINAL_PROJECT_DIR_NAME, PROJECT_DIR_NAME);
        let (mut compared, mut different) = (0, Vec::new());
        for line in text.lines() {
            let row: Value = serde_json::from_str(line).expect("a row");
            let case = row["case"].as_str().expect("a case");
            if case == "stored with a status that nobody knows" {
                continue; // The contract's type has no such status.
            }
            compared += 1;
            let stage = stage(row["input"].clone(), Some("/user"));
            let answers = stage.play();
            let (calls, wanted) = wanted(&row);
            let got = stage.world.calls.lock().expect("the calls").clone();
            for (what, same) in [("calls", got == calls), ("answers", answers == wanted)] {
                if !same {
                    different.push(format!("{case}: {what}"));
                }
            }
            let tokens = stage.world.tokens.lock().expect("the tokens");
            assert!(
                tokens.iter().all(|token| !token.is_cancelled()),
                "{case}: a run's token"
            );
            stage.world.held.lock().expect("the held runs").clear();
        }
        assert_eq!(compared, 93);
        let first = &different[..different.len().min(5)];
        assert!(
            different.is_empty(),
            "{} differ, first: {first:?}",
            different.len()
        );
    }

    const SCRIPT: &str = "export const meta = {\"name\":\"Demo\",\"description\":\"A demo\"};\n";
    const HOUR: Duration = Duration::from_secs(3_600);

    impl Stage {
        /// Starts an inline script under the call's token and answers the run's id.
        fn start(&self, cancel: &CancelToken) -> Result<String, PortError> {
            let request = request(&json!({ "script": SCRIPT }), None);
            Ok(self.port.start(&request, cancel)?.run_id)
        }

        fn started(&self) -> String {
            let id = self.start(&CancelToken::new()).expect("a start");
            self.running.recv_timeout(LIMIT).expect("the run begins");
            id
        }

        /// Puts another run in the place of the held one.
        fn runs(&mut self, run: fn(CancelToken) -> RunResult) {
            let port = Arc::get_mut(&mut self.port).expect("the port has one holder");
            port.get_runner = Box::new(move || {
                Ok(Box::new(move |_, options| {
                    run(options.boundary.abort_signal.clone().expect("a token"))
                }))
            });
        }

        fn status(&self, id: &str) -> (WorkflowTaskStatus, Option<String>) {
            let task = self.port.get_task(id).expect("a look").expect("a task");
            (task.status, task.error)
        }

        fn logged(&self) -> Vec<Value> {
            let calls = self.world.calls.lock().expect("the calls");
            calls
                .iter()
                .filter(|call| call[0] == json!("log"))
                .cloned()
                .collect()
        }

        fn close(&self, limit: Duration) -> Receiver<usize> {
            let (sender, left) = channel();
            let port = self.port.clone();
            let close = move || {
                let _ = sender.send(port.close(CancelReason::Shutdown, limit));
            };
            drop(Registry::global().spawn("a-close", close));
            left
        }
    }

    /// A run that ends when its token fires.
    fn obeys(token: CancelToken) -> RunResult {
        assert!(token.wait(LIMIT), "the run is not cancelled");
        Err(RuntimeError::Cancelled(token.reason().expect("a reason")))
    }

    #[test]
    fn a_start_answers_while_its_run_goes_on_under_a_token_of_its_own() {
        let stage = stage(json!({}), None);
        let call = CancelToken::new();
        let id = stage.start(&call).expect("a start");
        stage.running.recv_timeout(LIMIT).expect("the run begins");
        assert!(
            stage.port.shared.state.try_lock().is_ok(),
            "a lock is held while a run runs"
        );
        call.cancel(CancelReason::User);
        let waits = CancelToken::new();
        let (one, other) = (
            stage.wait_until_held(&id, &waits),
            stage.wait_until_held(&id, &CancelToken::new()),
        );
        assert!(
            stage.port.shared.state.try_lock().is_ok(),
            "a lock is held while a waiter waits"
        );
        waits.cancel(CancelReason::User);
        let one = one.recv_timeout(LIMIT).expect("a cancelled waiter hangs");
        assert_eq!(one, json!({ "cancelled": true }));
        assert!(!stage.world.tokens.lock().expect("the tokens")[0].is_cancelled());
        assert_eq!(stage.status(&id), (WorkflowTaskStatus::Running, None));
        stage.end(0, Err(RuntimeError::new("it broke")));
        let other = other.recv_timeout(LIMIT).expect("the other waiter hangs");
        assert_eq!(other["value"]["error"], json!("it broke"));
    }

    /// The getter fails once: that start is refused with the getter's own error and leaves nothing,
    /// the next one asks again and starts.
    #[test]
    fn a_getter_that_fails_ends_the_start_before_its_launch() {
        let mut stage = stage(json!({}), None);
        let port = Arc::get_mut(&mut stage.port).expect("the port has one holder");
        let asked = AtomicUsize::new(0);
        port.get_runner = Box::new(move || match asked.fetch_add(1, Ordering::SeqCst) {
            0 => Err(RuntimeError::named("TypeError", "no runtime yet")),
            _ => Ok(Box::new(|_, options| {
                obeys(options.boundary.abort_signal.clone().expect("a token"))
            })),
        });
        let refused = stage.start(&CancelToken::new());
        assert_eq!(
            refused,
            Err(PortError::named("TypeError", "no runtime yet")),
            "the getter's own error"
        );
        {
            let state = stage.port.shared.state();
            assert!(state.launches.is_empty(), "a launch is stored");
            assert!(state.completions.is_empty(), "a completion is stored");
            assert!(state.open.is_empty(), "a run stays open");
        }
        let id = stage.start(&CancelToken::new()).expect("the next start");
        assert_eq!(stage.status(&id), (WorkflowTaskStatus::Running, None));
        assert_eq!(stage.close(HOUR).recv_timeout(LIMIT).expect("a close"), 0);
    }

    #[test]
    fn close_ends_the_runs_that_obey_before_its_limit() {
        let mut stage = stage(json!({}), None);
        stage.runs(obeys);
        let ids = [(); 2].map(|()| stage.start(&CancelToken::new()).expect("a start"));
        // The clock does not move: only the ends of the runs can end the wait.
        let left = stage.close(HOUR).recv_timeout(LIMIT);
        assert_eq!(left.expect("close waits longer than the runs"), 0);
        for id in ids {
            assert_eq!(stage.status(&id), (WorkflowTaskStatus::Cancelled, None));
        }
        assert_eq!(
            stage.logged(),
            Vec::<Value>::new(),
            "a cancel is no failure"
        );
        assert_eq!(
            stage.start(&CancelToken::new()),
            Err(PortError::failed(CLOSED))
        );
        assert_eq!(
            stage.port.close(CancelReason::Shutdown, HOUR),
            0,
            "a second close"
        );
    }

    #[test]
    fn close_counts_the_runs_that_do_not_obey_at_its_limit() {
        let stage = stage(json!({}), None);
        let ids = [(); 2].map(|()| stage.started());
        let left = stage.close(HOUR);
        for token in stage.world.tokens.lock().expect("the tokens").iter() {
            assert!(token.wait(LIMIT), "close does not cancel a run");
        }
        stage.end(
            1,
            Ok(ScriptWorkflowRunResponse {
                response: String::new(),
                run_id: ids[1].clone(),
                status: ScriptWorkflowRunStatus::Completed,
                trace_id: typed(json!("trace_run")),
            }),
        );
        assert!(
            left.try_recv().is_err(),
            "close does not wait for the other run"
        );
        let limit = std::time::Instant::now() + LIMIT;
        let left = loop {
            // Again, in case that close did not sleep yet.
            stage.clock.advance(HOUR);
            if let Ok(left) = left.try_recv() {
                break left;
            }
            assert!(
                std::time::Instant::now() < limit,
                "close waits longer than its limit"
            );
            std::thread::yield_now();
        };
        assert_eq!(left, 1);
        let calls = stage.world.calls.lock().expect("the calls").len();
        assert_eq!(
            stage.start(&CancelToken::new()),
            Err(PortError::failed(CLOSED))
        );
        let after = stage.world.calls.lock().expect("the calls").len();
        assert_eq!(after, calls, "a refused start writes a script");
        stage.world.held.lock().expect("the held runs").clear();
    }

    #[test]
    fn a_panic_of_a_run_is_a_failed_task_and_wakes_its_waiter() {
        let mut stage = stage(json!({}), None);
        stage.runs(|token| {
            assert!(token.wait(LIMIT), "the test lets the run go on");
            panic!("a text of the script");
        });
        let id = stage.start(&CancelToken::new()).expect("a start");
        let waiter = stage.wait_until_held(&id, &CancelToken::new());
        let tokens: Vec<_> = stage.port.shared.state().open.values().cloned().collect();
        tokens[0].cancel(CancelReason::User);
        let answer = waiter
            .recv_timeout(LIMIT)
            .expect("a waiter hangs behind a panic");
        assert_eq!(answer["value"]["error"], json!(PANICKED));
        stage
            .done
            .recv_timeout(LIMIT)
            .expect("the run's thread ends");
        assert_eq!(
            stage.status(&id),
            (WorkflowTaskStatus::Failed, Some(PANICKED.to_string()))
        );
        assert!(
            stage.port.shared.state().open.is_empty(),
            "the run stays open"
        );
        let logged = json!(stage.logged()).to_string();
        assert!(logged.contains(&id) && !logged.contains("a text of the script"));
    }

    #[test]
    fn a_thread_that_does_not_start_is_a_failed_task() {
        let mut stage = stage(json!({}), None);
        let port = Arc::get_mut(&mut stage.port).expect("the port has one holder");
        port.spawn = Arc::new(|_| Err(zc_rt::RtError::Cancelled(CancelReason::Shutdown)));
        let id = stage.start(&CancelToken::new()).expect("a start");
        assert_eq!(
            stage.status(&id),
            (WorkflowTaskStatus::Failed, Some(NOT_STARTED.to_string()))
        );
        assert_eq!(
            stage.port.close(CancelReason::Shutdown, HOUR),
            0,
            "the run stays open"
        );
    }

    #[test]
    fn no_waiter_hangs_where_one_id_is_started_twice() {
        let runs = json!({ "wf_earlier": {
            "id": "wf_earlier", "name": "Stored", "scriptPath": "/old/a.js", "cwd": "/w",
            "status": "running", "createdAt": 1, "updatedAt": 2,
        } });
        let stage = stage(json!({ "runs": runs }), None);
        let again = request(&json!({ "resumeFromRunId": "wf_earlier" }), None);
        let mut waiters = Vec::new();
        for _ in 0..2 {
            stage
                .port
                .start(&again, &CancelToken::new())
                .expect("a start");
            stage.running.recv_timeout(LIMIT).expect("the run begins");
            waiters.push(stage.wait_until_held("wf_earlier", &CancelToken::new()));
        }
        for (run, waiter) in waiters.iter().enumerate() {
            stage.end(run, Err(RuntimeError::new(format!("end {run}"))));
            let answer = waiter.recv_timeout(LIMIT).expect("a waiter hangs");
            assert_eq!(answer["value"]["error"], json!(format!("end {run}")));
            let later = stage
                .wait("wf_earlier", &CancelToken::new())
                .recv_timeout(LIMIT);
            let later = later.expect("a later waiter hangs");
            assert_eq!(later["value"]["status"], json!("running"));
        }
    }

    #[test]
    fn a_name_is_looked_for_in_the_ruled_directories_in_order() {
        let file = |root: &str, name: &str| format!("{root}/{name}/workflows/review.workflow.js");
        let own = file("/work/project", PROJECT_DIR_NAME);
        let original = file("/work/project", ORIGINAL_PROJECT_DIR_NAME);
        let user = file("/user", ZCODE_DATA_ROOT_DIR_NAME);
        let in_project = file("/work/project", ZCODE_DATA_ROOT_DIR_NAME);
        let cases = [
            (Some("/user"), vec![&own, &original, &user]),
            (Some("/work/project"), vec![&own, &in_project]),
            (Some("/work/./project/"), vec![&own, &in_project]),
            (Some("user"), vec![&own]),
            (Some(""), vec![&own]),
            (None, vec![&own]),
        ];
        let named = request(&json!({ "name": "review" }), None);
        for (home, wanted) in cases {
            let stage = stage(json!({ "both": true }), home);
            let answer = stage.port.start(&named, &CancelToken::new());
            assert_eq!(answer, Err(PortError::failed("Workflow not found: review")));
            let calls = stage.world.calls.lock().expect("the calls").clone();
            let looked: Vec<_> = calls.iter().map(|call| call[1]["path"].clone()).collect();
            assert_eq!(json!(looked), json!(wanted), "home {home:?}");
        }
        let files = json!({ original.clone(): SCRIPT, user: SCRIPT });
        let stage = stage(json!({ "both": true, "files": files }), Some("/user"));
        stage
            .port
            .start(&named, &CancelToken::new())
            .expect("a start");
        stage.running.recv_timeout(LIMIT).expect("the run begins");
        let calls = stage.world.calls.lock().expect("the calls").clone();
        let read = calls.iter().find(|call| call[0] == json!("readTextFile"));
        assert_eq!(read.expect("a read")[1]["path"], json!(original));
        stage.world.held.lock().expect("the held runs").clear();
    }

    #[test]
    fn the_project_is_the_home_by_the_texts_of_both() {
        let cases = [
            ("/user", "/user", Some(true)),
            ("/user/", "/user", Some(true)),
            ("/user", "/user//", Some(true)),
            ("/user/a/..", "/user", Some(true)),
            ("/user/./", "/a/../user", Some(true)),
            ("/", "/a/..", Some(true)),
            ("/user/a", "/user", Some(false)),
            ("/users", "/user", Some(false)),
            ("user", "/user", None),
            ("/user", "", None),
            ("/user", "../user", None),
        ];
        for (project, home, wanted) in cases {
            let got = is_same_directory(project, home);
            assert_eq!(got, wanted, "{project} and {home}");
        }
    }
}
