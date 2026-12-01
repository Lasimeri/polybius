//! Port of `apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter-lifecycle.ts`:
//! background executions (`start`, `getBackgroundTask`, `waitForBackgroundTask`,
//! `cancelBackgroundTask`, `readBackgroundBashOutput`) and the Bash background lifecycle
//! (`runBashWithBackgroundLifecycle`: an explicit background run, and the move to the background
//! of a command that overruns its time).
//!
//! Differences from the TypeScript:
//! - A background execution runs on a thread of the registry (`zc-exec-background`); it needs a
//!   shared adapter (`NodeExecutionAdapterBase::new_shared`). An adapter that is not shared
//!   answers `Err` for `start` and the lifecycle (the original has no such case).
//! - `runBashWithBackgroundLifecycle` blocks until the outcome (the original's promise): the
//!   foreground result, or the start of the background task.
//! - Added (no counterpart in this file of the original): [`NodeExecutionAdapterBase::cancel_all_background_tasks`],
//!   which stops every running background task of the adapter; the screen calls it on Escape and
//!   on exit (the original's runtime stops its tasks through `cancelRunningRuntimeBackgroundTasks`).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use zc_contracts::interfaces::execution_port::{
    BackgroundExecutionRunning, BackgroundExecutionSnapshot, BackgroundExecutionStartResult,
    BackgroundExecutionStatus, ExecutionEvent, ExecutionOutputLimit, ExecutionPersistOutput,
    ExecutionRequest, ExecutionResult, ExecutionRunOptions,
};
use zc_rt::latch::Latch;
use zc_rt::{CancelReason, CancelToken, Scheduled};
use zc_shared::background_bash_output::{
    BACKGROUND_BASH_OUTPUT_MAX_BYTES, BackgroundBashOutput, BackgroundBashOutputKind,
    BackgroundBashOutputResult, BackgroundBashOutputStatus, BackgroundBashOutputUnavailable,
    BackgroundBashOutputUnavailableKind,
};

use super::bash_file_output::read_bash_output;
use super::execution_adapter_types::{
    BackgroundTaskRecord, BashBackgroundLifecycleMode, BashBackgroundLifecycleResult,
    ExecutionOutputPaths, PreparedBashOutput, RunHooks,
};
use super::execution_utils::{
    BASH_RUNTIME_OUTPUT_LIMIT_BYTES, DEFAULT_TIMEOUT_MS, is_bash_merged_output_request,
};
use super::node_execution_adapter_base::{NodeExecutionAdapterBase, persist_output_of};

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Why a background method could not run on this adapter.
const NOT_SHARED: &str = "Background executions need a shared execution adapter";

/// The state of one lifecycle run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LifecycleState {
    Preparing,
    Foreground,
    Backgrounded,
    Settling,
    Terminal,
}

struct Lifecycle {
    state: LifecycleState,
    deadline: Option<Scheduled>,
    outcome: Option<BashBackgroundLifecycleResult>,
}

/// What every callback of one lifecycle run shares.
struct LifecycleShared {
    adapter: Arc<NodeExecutionAdapterBase>,
    record: Arc<BackgroundTaskRecord>,
    mode: BashBackgroundLifecycleMode,
    timeout_ms: i64,
    task_id: String,
    started_at: i64,
    paths: ExecutionOutputPaths,
    lifecycle: Mutex<Lifecycle>,
    outcome_ready: Latch,
}

impl LifecycleShared {
    fn state(&self) -> LifecycleState {
        lock(&self.lifecycle).state
    }

    fn remove_external_abort(&self) {
        let guard = lock(&self.record.external_abort).take();
        drop(guard);
    }

    fn resolve(&self, outcome: BashBackgroundLifecycleResult) {
        lock(&self.lifecycle).outcome = Some(outcome);
        self.outcome_ready.set();
    }

    /// `commitBackground`: the task moves to the background (the state first, then the
    /// deadline and the caller's cancellation are dropped and the task is registered).
    fn commit_background(self: &Arc<Self>) -> bool {
        let deadline = {
            let mut lifecycle = lock(&self.lifecycle);
            if lifecycle.state != LifecycleState::Foreground
                || self.record.controller.is_cancelled()
            {
                return false;
            }
            lifecycle.state = LifecycleState::Backgrounded;
            lifecycle.deadline.take()
        };
        drop(deadline);
        self.remove_external_abort();
        lock(&self.adapter.background_tasks).insert(self.task_id.clone(), self.record.clone());
        let pid = lock(&self.record.snapshot).pid;
        self.resolve(BashBackgroundLifecycleResult::Backgrounded(start_result(
            &self.task_id,
            self.started_at,
            pid,
            &self.paths,
        )));
        true
    }

    /// `armForegroundDeadline`: in `auto_on_timeout` mode the command moves to the background
    /// when its time limit passes.
    fn arm_foreground_deadline(self: &Arc<Self>) {
        let mut lifecycle = lock(&self.lifecycle);
        if self.mode != BashBackgroundLifecycleMode::AutoOnTimeout
            || lifecycle.deadline.is_some()
            || lifecycle.state != LifecycleState::Foreground
        {
            return;
        }
        let shared = Arc::clone(self);
        lifecycle.deadline = Some(self.adapter.clock.schedule(
            Duration::from_millis(self.timeout_ms.max(0) as u64),
            Box::new(move || {
                shared.commit_background();
            }),
        ));
    }

    /// `settleExecution`.
    fn settle(
        self: &Arc<Self>,
        result: ExecutionResult,
        original_max_artifact_bytes: Option<i64>,
        original_persist_output: ExecutionPersistOutput,
    ) {
        let (state, deadline) = {
            let mut lifecycle = lock(&self.lifecycle);
            (lifecycle.state, lifecycle.deadline.take())
        };
        drop(deadline);
        if state == LifecycleState::Backgrounded {
            // `onPersistedLimit` acts on piped executions only (see execution_adapter_types).
            let result = self
                .adapter
                .normalize_bash_background_output_limit_result(result, false);
            self.adapter
                .finalize_background_task_record(&self.record, result);
            return;
        }
        if state == LifecycleState::Terminal {
            return;
        }
        lock(&self.lifecycle).state = LifecycleState::Terminal;
        self.remove_external_abort();
        let result = self
            .adapter
            .normalize_bash_background_lifecycle_foreground_result(
                result,
                &self.paths,
                original_max_artifact_bytes,
                original_persist_output,
            );
        // A foreground finish still settles the record, or its completion would stay open.
        self.adapter
            .finalize_background_task_record(&self.record, result.clone());
        self.resolve(BashBackgroundLifecycleResult::Foreground(Box::new(result)));
    }
}

fn start_result(
    task_id: &str,
    started_at: i64,
    pid: Option<i64>,
    paths: &ExecutionOutputPaths,
) -> BackgroundExecutionStartResult {
    BackgroundExecutionStartResult {
        task_id: task_id.to_string(),
        status: BackgroundExecutionRunning::Running,
        started_at,
        pid,
        output_path: paths.output_path.clone(),
        stderr_persisted_output_path: paths.stderr_persisted_output_path.clone(),
        stdout_persisted_output_path: paths.stdout_persisted_output_path.clone(),
    }
}

fn new_task_id() -> String {
    format!("exec_{}", zc_libs::ids::uuid_v4())
}

/// The paths of a prepared Bash output file.
fn prepared_paths(prepared: &PreparedBashOutput) -> ExecutionOutputPaths {
    ExecutionOutputPaths {
        output_path: Some(prepared.file.path.clone()),
        stderr_persisted_output_path: None,
        stdout_persisted_output_path: Some(prepared.file.path.clone()),
    }
}

impl NodeExecutionAdapterBase {
    fn shared(&self) -> Result<Arc<NodeExecutionAdapterBase>, String> {
        self.self_ref
            .upgrade()
            .ok_or_else(|| NOT_SHARED.to_string())
    }

    /// Links `record` to the caller's cancellation (`externalAbort`); `extra` decides whether a
    /// cancellation still applies.
    fn link_external_abort(
        record: &Arc<BackgroundTaskRecord>,
        cancel: &CancelToken,
        applies: Arc<dyn Fn() -> bool + Send + Sync>,
    ) {
        if cancel.is_cancelled() {
            record.controller.cancel(CancelReason::User);
            return;
        }
        let controller = record.controller.clone();
        let guard = cancel.on_cancel(move |_| {
            if applies() {
                controller.cancel(CancelReason::User);
            }
        });
        *lock(&record.external_abort) = Some(guard);
    }

    /// `start`: runs `request` in the background and returns at once.
    pub fn start(
        &self,
        request: &ExecutionRequest,
        options: &ExecutionRunOptions,
        cancel: &CancelToken,
    ) -> Result<BackgroundExecutionStartResult, String> {
        if self.closing.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("Execution adapter is shutting down".to_string());
        }
        let adapter = self.shared()?;
        let task_id = new_task_id();
        let controller = CancelToken::new();
        let started_at = self.clock.wall_ms();
        let mut paths = self.output_paths_for_request(request);
        let mut prepared = None;
        let mut prepared_result = None;
        if self.uses_bash_temp_output(request) {
            match self.prepare_bash_output(&paths, cancel, started_at) {
                Ok(output) => {
                    paths = prepared_paths(&output);
                    prepared = Some(output);
                }
                Err(result) => {
                    paths = ExecutionOutputPaths::default();
                    prepared_result = Some(*result);
                }
            }
        }
        let mut run_request = request.clone();
        run_request.capture_cwd_after_success = None;
        if !is_bash_merged_output_request(&run_request) {
            self.ensure_background_output_files(&paths)
                .map_err(|error| error.to_string())?;
        }
        let record =
            self.create_background_task_record(controller, &paths, started_at, &task_id, request);
        lock(&self.background_tasks).insert(task_id.clone(), record.clone());
        Self::link_external_abort(&record, cancel, Arc::new(|| true));

        if let Some(result) = prepared_result {
            self.emit_result(options, &result);
            self.finalize_background_task_record(&record, result);
            drop(lock(&record.external_abort).take());
        } else {
            let options = self.recording_options(options, &record, None);
            let is_bash = record.is_bash;
            let thread_record = record.clone();
            let run_paths = paths.clone();
            let handle = zc_rt::registry::spawn("zc-exec-background", move || {
                let hooks = RunHooks {
                    // A started background Bash run shows no progress.
                    is_backgrounded: is_bash.then(|| {
                        let always: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(|| true);
                        always
                    }),
                    on_exit: None,
                };
                let result = adapter.run_with_hooks(
                    &run_request,
                    &options,
                    &thread_record.controller.clone(),
                    &hooks,
                    prepared,
                    Some(run_paths),
                );
                adapter.finalize_background_task_record(&thread_record, result);
                drop(lock(&thread_record.external_abort).take());
            });
            lock(&self.background_threads).push(handle);
        }
        let pid = lock(&record.snapshot).pid;
        Ok(start_result(&task_id, started_at, pid, &paths))
    }

    /// The caller's options with every event also recorded in `record`; with a lifecycle,
    /// events of a task in the background stop at the record.
    fn recording_options(
        &self,
        options: &ExecutionRunOptions,
        record: &Arc<BackgroundTaskRecord>,
        lifecycle: Option<Arc<LifecycleShared>>,
    ) -> ExecutionRunOptions {
        let forward = options.on_event.clone();
        let record = record.clone();
        let mut wrapped = options.clone();
        wrapped.on_event = Some(Arc::new(move |event: &ExecutionEvent| {
            NodeExecutionAdapterBase::update_background_task_record_from_event(&record, event);
            if let Some(shared) = &lifecycle {
                if let ExecutionEvent::Started { pid: Some(_), .. } = event {
                    let started = {
                        let mut state = lock(&shared.lifecycle);
                        let ready = state.state == LifecycleState::Preparing
                            && !shared.record.controller.is_cancelled();
                        if ready {
                            state.state = LifecycleState::Foreground;
                        }
                        ready
                    };
                    if started {
                        if shared.mode == BashBackgroundLifecycleMode::Explicit {
                            shared.commit_background();
                        } else {
                            shared.arm_foreground_deadline();
                        }
                    }
                }
                if shared.state() == LifecycleState::Backgrounded {
                    return;
                }
            }
            if let Some(forward) = &forward {
                forward(event);
            }
        }));
        wrapped
    }

    /// `runBashWithBackgroundLifecycle`: runs the command; `explicit` moves it to the
    /// background once it has started, `auto_on_timeout` when its time limit passes. Blocks
    /// until the outcome: the foreground result, or the background task.
    pub fn run_bash_with_background_lifecycle(
        &self,
        request: &ExecutionRequest,
        mode: BashBackgroundLifecycleMode,
        options: &ExecutionRunOptions,
        cancel: &CancelToken,
    ) -> Result<BashBackgroundLifecycleResult, String> {
        let use_bash_file = is_bash_merged_output_request(request);
        let timeout_ms = request.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS);
        if mode == BashBackgroundLifecycleMode::AutoOnTimeout && timeout_ms <= 0 {
            return Ok(BashBackgroundLifecycleResult::Foreground(Box::new(
                self.run(request, options, cancel),
            )));
        }
        let adapter = self.shared()?;
        let task_id = new_task_id();
        let started_at = self.clock.wall_ms();
        let controller = CancelToken::new();
        let original_persist_output = persist_output_of(request);
        let original_max_artifact_bytes = if use_bash_file {
            None
        } else {
            Some(
                request
                    .output_limit
                    .as_ref()
                    .and_then(|limit| limit.max_artifact_bytes)
                    .unwrap_or_else(|| self.persisted_output_limit(request)),
            )
        };
        let mut run_request = request.clone();
        run_request.timeout_ms = Some(0);
        let limit = request.output_limit.clone().unwrap_or_default();
        run_request.output_limit = Some(ExecutionOutputLimit {
            kill_process_on_persisted_limit: Some(false),
            max_persisted_bytes: Some(BASH_RUNTIME_OUTPUT_LIMIT_BYTES),
            persist_output: Some(ExecutionPersistOutput::Always),
            ..limit
        });
        let mut paths = self.output_paths_for_request(&run_request);
        let mut prepared = None;
        if self.uses_bash_temp_output(&run_request) {
            match self.prepare_bash_output(&paths, cancel, started_at) {
                Ok(output) => {
                    paths = prepared_paths(&output);
                    prepared = Some(output);
                }
                Err(result) => {
                    self.emit_result(options, &result);
                    return Ok(BashBackgroundLifecycleResult::Foreground(result));
                }
            }
        }
        if !is_bash_merged_output_request(&run_request) {
            self.ensure_background_output_files(&paths)
                .map_err(|error| error.to_string())?;
        }
        let record = self.create_background_task_record(
            controller.clone(),
            &paths,
            started_at,
            &task_id,
            request,
        );
        let shared = Arc::new(LifecycleShared {
            adapter: adapter.clone(),
            record: record.clone(),
            mode,
            timeout_ms,
            task_id,
            started_at,
            paths: paths.clone(),
            lifecycle: Mutex::new(Lifecycle {
                state: LifecycleState::Preparing,
                deadline: None,
                outcome: None,
            }),
            outcome_ready: Latch::new(),
        });
        {
            let shared = shared.clone();
            Self::link_external_abort(
                &record,
                cancel,
                Arc::new(move || {
                    !matches!(
                        shared.state(),
                        LifecycleState::Backgrounded | LifecycleState::Terminal
                    )
                }),
            );
        }
        let hooks = if use_bash_file {
            let backgrounded = shared.clone();
            let exited = shared.clone();
            RunHooks {
                is_backgrounded: Some(Arc::new(move || {
                    backgrounded.state() == LifecycleState::Backgrounded
                })),
                on_exit: Some(Arc::new(move || {
                    // After the root exits only the result is read: the deadline may no longer
                    // move the command to the background.
                    let (settling, deadline) = {
                        let mut lifecycle = lock(&exited.lifecycle);
                        if matches!(
                            lifecycle.state,
                            LifecycleState::Preparing | LifecycleState::Foreground
                        ) {
                            lifecycle.state = LifecycleState::Settling;
                            (true, lifecycle.deadline.take())
                        } else {
                            (false, None)
                        }
                    };
                    drop(deadline);
                    if settling {
                        exited.remove_external_abort();
                    }
                })),
            }
        } else {
            RunHooks::default()
        };
        let run_options = self.recording_options(options, &record, Some(shared.clone()));
        let thread_shared = shared.clone();
        let handle = zc_rt::registry::spawn("zc-exec-background", move || {
            let result = thread_shared.adapter.run_with_hooks(
                &run_request,
                &run_options,
                &controller,
                &hooks,
                prepared,
                Some(paths),
            );
            thread_shared.settle(result, original_max_artifact_bytes, original_persist_output);
        });
        lock(&self.background_threads).push(handle);

        let never = CancelToken::new();
        // The run always resolves the outcome (foreground result or background task).
        let _ = shared.outcome_ready.wait(&never);
        let outcome = lock(&shared.lifecycle).outcome.take();
        outcome.ok_or_else(|| "the lifecycle ended without an outcome".to_string())
    }

    /// `readBackgroundBashOutput`: the last 8 KiB of a background Bash task of `session_id`.
    pub fn read_background_bash_output(
        &self,
        work_id: &str,
        session_id: &str,
    ) -> BackgroundBashOutputResult {
        let unavailable = |kind, code: Option<String>| {
            BackgroundBashOutputResult::Unavailable(BackgroundBashOutputUnavailable {
                kind,
                work_id: work_id.to_string(),
                code,
            })
        };
        let record = lock(&self.background_tasks).get(work_id).cloned();
        let Some(record) = record else {
            return unavailable(BackgroundBashOutputUnavailableKind::Unavailable, None);
        };
        let snapshot = self.snapshot(&record);
        let Some(path) = snapshot.output_path.clone() else {
            return unavailable(BackgroundBashOutputUnavailableKind::Unavailable, None);
        };
        if record.session_id.as_deref() != Some(session_id) || !record.is_bash {
            return unavailable(BackgroundBashOutputUnavailableKind::Unavailable, None);
        }
        // The state is frozen before the file is read: an exit during the read shows on the
        // next query with its final tail.
        match read_bash_output(&path, BACKGROUND_BASH_OUTPUT_MAX_BYTES as i64, true, None) {
            Ok((output, _)) => BackgroundBashOutputResult::Output(BackgroundBashOutput {
                kind: BackgroundBashOutputKind::Value,
                work_id: work_id.to_string(),
                // A stop marks the task cancelled before it settles; the final tail is still read.
                status: if snapshot.result.is_some() {
                    bash_output_status(snapshot.status)
                } else {
                    BackgroundBashOutputStatus::Running
                },
                output: output.text,
                truncated: output.truncated,
                output_path: path,
            }),
            Err(error) => unavailable(
                BackgroundBashOutputUnavailableKind::ReadFailed,
                Some(super::execution_utils::node_error_code(&error)),
            ),
        }
    }

    /// `getBackgroundTask`.
    pub fn get_background_task(&self, task_id: &str) -> Option<BackgroundExecutionSnapshot> {
        let record = lock(&self.background_tasks).get(task_id).cloned()?;
        Some(self.snapshot(&record))
    }

    /// `waitForBackgroundTask`: the snapshot once the task has finished, or at once when
    /// `cancel` fires.
    pub fn wait_for_background_task(
        &self,
        task_id: &str,
        cancel: &CancelToken,
    ) -> Option<BackgroundExecutionSnapshot> {
        let record = lock(&self.background_tasks).get(task_id).cloned()?;
        if lock(&record.snapshot).status != BackgroundExecutionStatus::Running
            || cancel.is_cancelled()
        {
            return Some(self.snapshot(&record));
        }
        let _ = record.completion.wait(cancel);
        Some(self.snapshot(&record))
    }

    /// `cancelBackgroundTask`: a running task is marked cancelled and stopped.
    pub fn cancel_background_task(&self, task_id: &str) -> Option<BackgroundExecutionSnapshot> {
        let record = lock(&self.background_tasks).get(task_id).cloned()?;
        let running = {
            let mut snapshot = lock(&record.snapshot);
            let running = snapshot.status == BackgroundExecutionStatus::Running;
            if running {
                snapshot.status = BackgroundExecutionStatus::Cancelled;
            }
            running
        };
        if running {
            record.controller.cancel(CancelReason::User);
        }
        Some(self.snapshot(&record))
    }

    /// Stops every running background task (see the module text) and returns their ids.
    pub fn cancel_all_background_tasks(&self) -> Vec<String> {
        let ids: Vec<String> = lock(&self.background_tasks).keys().cloned().collect();
        ids.into_iter()
            .filter(|id| {
                self.get_background_task(id)
                    .is_some_and(|snapshot| snapshot.status == BackgroundExecutionStatus::Running)
            })
            .inspect(|id| {
                self.cancel_background_task(id);
            })
            .collect()
    }
}

fn bash_output_status(status: BackgroundExecutionStatus) -> BackgroundBashOutputStatus {
    match status {
        BackgroundExecutionStatus::Running => BackgroundBashOutputStatus::Running,
        BackgroundExecutionStatus::Completed => BackgroundBashOutputStatus::Completed,
        BackgroundExecutionStatus::Failed => BackgroundBashOutputStatus::Failed,
        BackgroundExecutionStatus::TimedOut => BackgroundBashOutputStatus::TimedOut,
        BackgroundExecutionStatus::Cancelled => BackgroundBashOutputStatus::Cancelled,
        BackgroundExecutionStatus::SpawnError => BackgroundBashOutputStatus::SpawnError,
    }
}
