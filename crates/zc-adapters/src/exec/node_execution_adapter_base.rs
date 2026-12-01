//! Port of `apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter-base.ts`: the state
//! of the execution adapter (running executions, pending process-tree kills, shell init
//! snapshots), its output paths and limits, and its shutdown.
//!
//! The TypeScript class chain `Base -> Results -> Process -> Run -> Lifecycle` is one struct
//! here, [`NodeExecutionAdapterBase`], with one `impl` block per file of the chain.
//!
//! Differences from the TypeScript:
//! - `outputPathsByRequest` (a `WeakMap` keyed by the request object) has no Rust form: a run
//!   computes its paths once and passes them on.
//! - Waiting is blocking: [`NodeExecutionAdapterBase::close`] stops every running execution,
//!   waits until each has settled and joins the pending kills and the snapshot clean-up.
//! - A background execution runs on its own thread, which must outlive the call that started
//!   it: the adapter keeps a weak reference to itself, set by [`NodeExecutionAdapterBase::new_shared`].
//!   An adapter made with [`NodeExecutionAdapterBase::new`] has none and runs in the foreground
//!   only (its background methods answer `None`).
//! - `close` also cancels the running background tasks (they are running executions) and joins
//!   their threads.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use zc_contracts::interfaces::execution_port::{
    BackgroundExecutionSnapshot, BackgroundExecutionStatus, ExecutionEvent, ExecutionPersistOutput,
    ExecutionRequest, ExecutionResult, ExecutionStatus,
};
use zc_rt::latch::Latch;
use zc_rt::registry::Handle;
use zc_rt::{CancelReason, CancelToken, Clock, SystemClock};
use zc_shared::runtime_env::EnvRecord;

use super::bash_output_policy::resolve_bash_max_output_length;
use super::execution_adapter_types::{
    BackgroundTaskRecord, ExecutionOutputPaths, NodeExecutionAdapterOptions, StopReason,
};
use super::execution_command::current_process_env;
use super::execution_utils::{
    BASH_RUNTIME_OUTPUT_LIMIT_BYTES, DEFAULT_INLINE_OUTPUT_BYTES,
    DEFAULT_MAX_PERSISTED_OUTPUT_BYTES, DEFAULT_PROGRESS_INTERVAL_MS, DEFAULT_PROGRESS_TAIL_BYTES,
    DEFAULT_PROGRESS_THRESHOLD_MS, is_bash_merged_output_request, node_tmpdir,
    resolve_default_output_root_dir, sanitize_path_segment,
};
use super::output_collector::{
    AggregatePersistedOutputBudget, OutputCollector, OutputCollectorOptions,
};
use super::shell_init_snapshot::{ShellInitSnapshotManager, cleanup_stale_shell_init_snapshots};
use crate::network::subprocess_env::node_platform;

/// Stops a running execution.
pub(crate) type StopFn = Arc<dyn Fn(StopReason) + Send + Sync>;

/// A running execution: how to stop it and when it has settled.
pub(crate) struct ActiveExecutionRecord {
    pub(crate) stop: StopFn,
    pub(crate) completion: Arc<Latch>,
}

/// The execution adapter (see the module text).
pub struct NodeExecutionAdapterBase {
    pub(crate) options: NodeExecutionAdapterOptions,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) process_env: EnvRecord,
    pub(crate) active_executions: Mutex<HashMap<u64, ActiveExecutionRecord>>,
    next_execution_id: AtomicU64,
    pub(crate) pending_bash_process_tree_kills: Mutex<Vec<Handle<()>>>,
    shell_init_retention_cleanup: Mutex<Option<Handle<()>>>,
    pub(crate) shell_init_snapshots: ShellInitSnapshotManager,
    pub(crate) closing: AtomicBool,
    pub(crate) bash_temp_root: Mutex<Option<String>>,
    /// `backgroundTasks`.
    pub(crate) background_tasks: Mutex<HashMap<String, Arc<BackgroundTaskRecord>>>,
    /// The threads of background executions, joined by `close`.
    pub(crate) background_threads: Mutex<Vec<Handle<()>>>,
    /// This adapter, when it is shared (see the module text).
    pub(crate) self_ref: Weak<NodeExecutionAdapterBase>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl NodeExecutionAdapterBase {
    /// An adapter with `options`; starts the removal of shell snapshots older than 30 days.
    pub fn new(options: NodeExecutionAdapterOptions) -> NodeExecutionAdapterBase {
        let clock: Arc<dyn Clock> = options
            .clock
            .clone()
            .unwrap_or_else(|| Arc::new(SystemClock::new()));
        let process_env = options
            .process_env
            .clone()
            .unwrap_or_else(current_process_env);
        let root_dir = options
            .output_root_dir
            .clone()
            .unwrap_or_else(|| resolve_default_output_root_dir(&process_env));
        let now_ms = clock.wall_ms();
        let cleanup = zc_rt::registry::spawn("zc-exec-snapshot-retention", move || {
            cleanup_stale_shell_init_snapshots(&root_dir, now_ms, None);
        });
        NodeExecutionAdapterBase {
            options,
            clock,
            process_env,
            active_executions: Mutex::new(HashMap::new()),
            next_execution_id: AtomicU64::new(1),
            pending_bash_process_tree_kills: Mutex::new(Vec::new()),
            shell_init_retention_cleanup: Mutex::new(Some(cleanup)),
            shell_init_snapshots: ShellInitSnapshotManager::default(),
            closing: AtomicBool::new(false),
            bash_temp_root: Mutex::new(None),
            background_tasks: Mutex::new(HashMap::new()),
            background_threads: Mutex::new(Vec::new()),
            self_ref: Weak::new(),
        }
    }

    /// A shared adapter, which can also run executions in the background.
    pub fn new_shared(options: NodeExecutionAdapterOptions) -> Arc<NodeExecutionAdapterBase> {
        Arc::new_cyclic(|self_ref| {
            let mut adapter = NodeExecutionAdapterBase::new(options);
            adapter.self_ref = self_ref.clone();
            adapter
        })
    }

    /// `createBackgroundTaskRecord`.
    pub(crate) fn create_background_task_record(
        &self,
        controller: CancelToken,
        paths: &ExecutionOutputPaths,
        started_at: i64,
        task_id: &str,
        request: &ExecutionRequest,
    ) -> Arc<BackgroundTaskRecord> {
        Arc::new(BackgroundTaskRecord {
            snapshot: Mutex::new(BackgroundExecutionSnapshot {
                task_id: task_id.to_string(),
                status: BackgroundExecutionStatus::Running,
                started_at,
                completed_at: None,
                pid: None,
                stderr_bytes: None,
                stderr_tail: None,
                stdout_bytes: None,
                stdout_tail: None,
                output_path: paths.output_path.clone(),
                stderr_persisted_output_path: paths.stderr_persisted_output_path.clone(),
                stdout_persisted_output_path: paths.stdout_persisted_output_path.clone(),
                result: None,
                error: None,
            }),
            session_id: request
                .trace
                .as_ref()
                .and_then(|trace| trace.session_id.clone()),
            is_bash: is_bash_merged_output_request(request),
            completion: Latch::new(),
            controller,
            external_abort: Mutex::new(None),
        })
    }

    /// `updateBackgroundTaskRecordFromEvent`: the pid, and the sizes and tails of a progress.
    pub(crate) fn update_background_task_record_from_event(
        record: &BackgroundTaskRecord,
        event: &ExecutionEvent,
    ) {
        let mut snapshot = lock(&record.snapshot);
        match event {
            ExecutionEvent::Started { pid, .. } => snapshot.pid = *pid,
            ExecutionEvent::Progress {
                pid,
                stdout_bytes,
                stderr_bytes,
                stdout_tail,
                stderr_tail,
                ..
            } => {
                snapshot.pid = pid.or(snapshot.pid);
                snapshot.stderr_bytes = Some(*stderr_bytes);
                snapshot.stderr_tail = stderr_tail.clone();
                snapshot.stdout_bytes = Some(*stdout_bytes);
                snapshot.stdout_tail = stdout_tail.clone();
            }
            _ => {}
        }
    }

    /// `finalizeBackgroundTaskRecord`: the result goes into the record and its completion is set.
    pub(crate) fn finalize_background_task_record(
        &self,
        record: &BackgroundTaskRecord,
        result: ExecutionResult,
    ) {
        {
            let mut snapshot = lock(&record.snapshot);
            snapshot.status = background_status(result.status);
            snapshot.completed_at = Some(result.completed_at);
            snapshot.pid = result.pid.or(snapshot.pid);
            snapshot.error = result.error.clone();
            snapshot.result = Some(result);
        }
        record.completion.set();
    }

    /// `snapshot`.
    pub(crate) fn snapshot(&self, record: &BackgroundTaskRecord) -> BackgroundExecutionSnapshot {
        lock(&record.snapshot).clone()
    }

    /// The output root of this adapter.
    pub(crate) fn output_root_dir(&self) -> String {
        self.options
            .output_root_dir
            .clone()
            .unwrap_or_else(|| resolve_default_output_root_dir(&self.process_env))
    }

    /// Where working-directory capture files go.
    pub(crate) fn cwd_capture_dir(&self) -> String {
        self.options
            .cwd_capture_dir
            .clone()
            .unwrap_or_else(|| node_tmpdir(&self.process_env))
    }

    /// A collector for one piped stream of a generic execution.
    pub(crate) fn create_output_collector(
        &self,
        request: &ExecutionRequest,
        output_path: Option<String>,
        legacy_output_encoding: Option<String>,
        on_persisted_limit: Option<Box<dyn FnOnce() + Send>>,
        aggregate_persisted_budget: Option<Arc<Mutex<AggregatePersistedOutputBudget>>>,
    ) -> OutputCollector {
        OutputCollector::new(OutputCollectorOptions {
            max_inline_bytes: self.inline_limit(request),
            max_persisted_bytes: self.persisted_output_limit(request),
            legacy_output_encoding,
            max_tail_bytes: self.progress_tail_bytes() as i64,
            on_persisted_limit,
            output_path,
            persist_output: persist_output_of(request),
            aggregate_persisted_budget,
        })
    }

    /// The output files of a request: one file for a Bash command, a stdout and a stderr file
    /// for a persisted generic execution, none otherwise.
    pub(crate) fn output_paths_for_request(
        &self,
        request: &ExecutionRequest,
    ) -> ExecutionOutputPaths {
        let uses_bash_merged_output = is_bash_merged_output_request(request);
        if persist_output_of(request) == ExecutionPersistOutput::None && !uses_bash_merged_output {
            return ExecutionOutputPaths::default();
        }
        let root_dir = self.output_root_dir();
        let trace = request.trace.as_ref();
        let session_id = sanitize_path_segment(
            trace
                .and_then(|trace| trace.session_id.as_deref())
                .unwrap_or("unknown-session"),
        );
        let tool_call_id = sanitize_path_segment(
            &trace
                .and_then(|trace| trace.attributes.as_ref())
                .and_then(|attributes| attributes.get("toolCallId"))
                .map(|value| match value {
                    serde_json::Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .unwrap_or_else(zc_libs::ids::uuid_v4),
        );
        let session_dir = Path::new(&root_dir).join(session_id);
        let stdout = session_dir
            .join(format!("{tool_call_id}-stdout.log"))
            .to_string_lossy()
            .into_owned();
        if uses_bash_merged_output {
            return ExecutionOutputPaths {
                output_path: Some(stdout.clone()),
                stderr_persisted_output_path: None,
                stdout_persisted_output_path: Some(stdout),
            };
        }
        let stderr = session_dir
            .join(format!("{tool_call_id}-stderr.log"))
            .to_string_lossy()
            .into_owned();
        ExecutionOutputPaths {
            output_path: Some(stdout.clone()),
            stderr_persisted_output_path: Some(stderr),
            stdout_persisted_output_path: Some(stdout),
        }
    }

    /// The inline output limit of a request.
    pub(crate) fn inline_limit(&self, request: &ExecutionRequest) -> i64 {
        let limit = request.output_limit.as_ref();
        limit
            .and_then(|limit| limit.max_inline_bytes)
            .or_else(|| limit.and_then(|limit| limit.max_buffer_bytes))
            .unwrap_or(DEFAULT_INLINE_OUTPUT_BYTES)
    }

    /// The inline output limit of a Bash command (`BASH_MAX_OUTPUT_LENGTH` may set it).
    pub(crate) fn bash_inline_limit(&self, request: &ExecutionRequest) -> i64 {
        resolve_bash_max_output_length(
            self.process_env
                .get("BASH_MAX_OUTPUT_LENGTH")
                .map(String::as_str),
            Some(self.inline_limit(request) as f64),
        ) as i64
    }

    /// The artifact limit of a request.
    pub(crate) fn persisted_output_limit(&self, request: &ExecutionRequest) -> i64 {
        request
            .output_limit
            .as_ref()
            .and_then(|limit| limit.max_persisted_bytes)
            .or(self.options.max_persisted_output_bytes)
            .unwrap_or(if is_bash_merged_output_request(request) {
                BASH_RUNTIME_OUTPUT_LIMIT_BYTES
            } else {
                DEFAULT_MAX_PERSISTED_OUTPUT_BYTES
            })
    }

    /// The Node platform name.
    pub(crate) fn platform(&self) -> String {
        self.options
            .platform
            .clone()
            .unwrap_or_else(|| node_platform().to_string())
    }

    /// How often progress events come.
    pub(crate) fn progress_interval_ms(&self) -> u64 {
        self.options
            .progress_interval_ms
            .unwrap_or(DEFAULT_PROGRESS_INTERVAL_MS)
            .max(1)
    }

    /// How much output a progress event carries.
    pub(crate) fn progress_tail_bytes(&self) -> u64 {
        self.options
            .progress_tail_bytes
            .unwrap_or(DEFAULT_PROGRESS_TAIL_BYTES)
    }

    /// When progress events start.
    pub(crate) fn progress_threshold_ms(&self) -> u64 {
        self.options
            .progress_threshold_ms
            .unwrap_or(DEFAULT_PROGRESS_THRESHOLD_MS)
    }

    /// Settles a running execution.
    pub(crate) fn complete_active_execution(&self, execution_id: u64) {
        if let Some(record) = lock(&self.active_executions).remove(&execution_id) {
            record.completion.set();
        }
    }

    /// Registers a running execution; `stop` is called when the adapter closes.
    pub(crate) fn register_active_execution(&self, stop: StopFn) -> u64 {
        let execution_id = self.next_execution_id.fetch_add(1, Ordering::Relaxed);
        lock(&self.active_executions).insert(
            execution_id,
            ActiveExecutionRecord {
                stop,
                completion: Arc::new(Latch::new()),
            },
        );
        execution_id
    }

    /// Stops every running execution, waits until each has settled, waits for the pending
    /// process-tree kills and removes this adapter's shell snapshots. Later runs are refused.
    pub fn close(&self) {
        if self.closing.swap(true, Ordering::SeqCst) {
            return;
        }
        let active: Vec<(StopFn, Arc<Latch>)> = lock(&self.active_executions)
            .values()
            .map(|record| (record.stop.clone(), record.completion.clone()))
            .collect();
        for (stop, _) in &active {
            stop(StopReason::Cancelled);
        }
        // A background task may sit between its start and its run's registration.
        let records: Vec<Arc<BackgroundTaskRecord>> =
            lock(&self.background_tasks).values().cloned().collect();
        for record in &records {
            record.controller.cancel(CancelReason::Shutdown);
        }
        let never = CancelToken::new();
        for (_, completion) in &active {
            // A settled execution sets its latch; waiting cannot be cancelled.
            let _ = completion.wait(&never);
        }
        let threads = std::mem::take(&mut *lock(&self.background_threads));
        for thread in threads {
            let _ = thread.join();
        }
        let kills = std::mem::take(&mut *lock(&self.pending_bash_process_tree_kills));
        for kill in kills {
            let _ = kill.join();
        }
        if let Some(cleanup) = lock(&self.shell_init_retention_cleanup).take() {
            let _ = cleanup.join();
        }
        self.shell_init_snapshots.cleanup();
    }
}

/// The background status of a finished execution.
pub(crate) fn background_status(status: ExecutionStatus) -> BackgroundExecutionStatus {
    match status {
        ExecutionStatus::Completed => BackgroundExecutionStatus::Completed,
        ExecutionStatus::Failed => BackgroundExecutionStatus::Failed,
        ExecutionStatus::TimedOut => BackgroundExecutionStatus::TimedOut,
        ExecutionStatus::Cancelled => BackgroundExecutionStatus::Cancelled,
        ExecutionStatus::SpawnError => BackgroundExecutionStatus::SpawnError,
    }
}

/// `request.outputLimit?.persistOutput ?? "none"`.
pub(crate) fn persist_output_of(request: &ExecutionRequest) -> ExecutionPersistOutput {
    request
        .output_limit
        .as_ref()
        .and_then(|limit| limit.persist_output)
        .unwrap_or(ExecutionPersistOutput::None)
}
