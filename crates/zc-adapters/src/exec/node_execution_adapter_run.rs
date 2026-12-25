//! Port of `apps/zcode-cli/packages/adapters/src/exec/node-execution-adapter-run.ts`: running one
//! execution in the foreground (spawn, output, progress, time limit, cancellation, result).
//!
//! Differences from the TypeScript:
//! - A Bash command writes its stdout and stderr straight into its output file. The original
//!   passes the file descriptor as the child's stdio; `zc_rt::child` gives pipes, so the shell
//!   script starts with `exec >>'<file>' 2>&1` (the file was created by the adapter: mode 0600,
//!   no symlink) and what reaches the pipes before that line (a login profile's output) is
//!   appended by the adapter. After the redirect no descendant holds the pipes, so a command
//!   that leaves a background process behind ends when its shell ends, as in the original.
//! - A stop (time limit, cancellation, output limit) of a Bash command ends the run at once with
//!   exit code 143 (time limit) or 137, like the original's `finishExit`; the process tree gets
//!   `SIGTERM` and, 1.5 s later, `SIGKILL` from a pending-kill thread.
//! - Events go to the callback synchronously; the progress of a generic (piped) execution comes
//!   from the run loop's ticks instead of a `setInterval`.
//! - The internal run options of the background lifecycle are [`RunHooks`] (see
//!   `execution_adapter_types` for the members that are not ported and why).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zc_contracts::interfaces::execution_port::{
    ExecutionEvent, ExecutionFailureType, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
    ExecutionStatus, ExecutionStdin,
};
use zc_rt::child::{ChildEvent, ChildSpec, KillPolicy, RunningChild, spawn_child_with};
use zc_rt::{CancelReason, CancelToken};

use super::bash_file_output::BashFileOutput;
use super::cwd_capture::read_captured_cwd;
use super::execution_adapter_types::{
    ExecutionOutputPaths, ExitState, PreparedBashOutput, RunHooks, StopReason,
};
use super::execution_command::spawn_program;
use super::execution_utils::{
    DEFAULT_TIMEOUT_MS, FORCE_EXIT_AFTER_KILL_MS, IO_DRAIN_TIMEOUT_MS,
    is_bash_merged_output_request, node_error_code,
};
use super::node_execution_adapter_base::{NodeExecutionAdapterBase, StopFn};
use super::node_execution_adapter_results::{ResultParts, empty_stream};
use super::output_collector::OutputCollector;
use super::output_encoding::{
    create_execution_output_stream_decoder, resolve_legacy_execution_output_encoding,
};
use super::process_tree::{
    BASH_SIGTERM_TO_SIGKILL_MS, generic_kill_policy, signal_name,
    terminate_generic_posix_process_group,
};

const BASH_TEMP_DIRECTORY_PREFIX: &str = "zcode-bash-";

/// The stop state of one run, shared with the cancel callback, the timer and the limit watcher.
#[derive(Debug, Default)]
struct StopState {
    stop_requested: bool,
    timed_out: bool,
    cancelled: bool,
    output_limit_exceeded: bool,
    exited: bool,
    settled: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn is_bash_temp_unavailable(error: &io::Error) -> bool {
    matches!(
        node_error_code(error).as_str(),
        "EACCES" | "EPERM" | "EROFS" | "ENOENT" | "ENOTDIR" | "ENOSPC" | "EDQUOT"
    )
}

fn shell_quote_always(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn base_and_parent(path: &str) -> (String, String) {
    let path = Path::new(path);
    let base = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parent = path
        .parent()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    (parent, base)
}

/// What a run needs besides the request.
struct RunContext<'a> {
    options: &'a ExecutionRunOptions,
    started_at: i64,
    state: Arc<Mutex<StopState>>,
    stop_token: CancelToken,
    request_stop: StopFn,
    legacy_output_encoding: Option<String>,
    platform: String,
    hooks: &'a RunHooks,
}

impl NodeExecutionAdapterBase {
    /// Bash output files go to the configured temporary directory.
    pub(crate) fn uses_bash_temp_output(&self, request: &ExecutionRequest) -> bool {
        self.options.bash_output_temp_dir.is_some() && is_bash_merged_output_request(request)
    }

    /// `mkdtemp(<bash temp dir>/zcode-bash-)`, made once per adapter.
    fn get_bash_temp_root(&self) -> io::Result<String> {
        let mut root = lock(&self.bash_temp_root);
        if let Some(existing) = root.as_ref() {
            return Ok(existing.clone());
        }
        let parent = self
            .options
            .bash_output_temp_dir
            .clone()
            .unwrap_or_default();
        let mut last_error = io::Error::other("no temporary directory name was free");
        for _ in 0..16 {
            let suffix: String = zc_libs::ids::random_bytes(6)
                .into_iter()
                .map(|byte| {
                    const ALPHABET: &[u8] =
                        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
                    char::from(ALPHABET[usize::from(byte) % ALPHABET.len()])
                })
                .collect();
            let candidate =
                Path::new(&parent).join(format!("{BASH_TEMP_DIRECTORY_PREFIX}{suffix}"));
            use std::os::unix::fs::DirBuilderExt;
            match std::fs::DirBuilder::new().mode(0o700).create(&candidate) {
                Ok(()) => {
                    let created = candidate.to_string_lossy().into_owned();
                    *root = Some(created.clone());
                    return Ok(created);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last_error = error,
                Err(error) => return Err(error),
            }
        }
        Err(last_error)
    }

    /// Opens the Bash output file in the temporary directory, falling back to the output root
    /// when the temporary directory is unusable.
    pub(crate) fn prepare_bash_output(
        &self,
        paths: &ExecutionOutputPaths,
        cancel: &CancelToken,
        started_at: i64,
    ) -> Result<PreparedBashOutput, Box<ExecutionResult>> {
        let is_stopped = || self.closing.load(Ordering::SeqCst) || cancel.is_cancelled();
        let cancelled = || {
            Box::new(self.create_stopped_result(
                started_at,
                ExecutionStatus::Cancelled,
                "Execution cancelled before spawn",
            ))
        };
        if is_stopped() {
            return Err(cancelled());
        }
        let platform = self.platform();
        let legacy = resolve_legacy_execution_output_encoding(&platform, &self.process_env);
        let known_path = paths
            .stdout_persisted_output_path
            .clone()
            .unwrap_or_default();
        let (session_dir, file_name) = base_and_parent(&known_path);
        // A request may be reused; the fallback root always comes from the configuration.
        let fallback_path = Path::new(&self.output_root_dir())
            .join(&session_dir)
            .join(&file_name)
            .to_string_lossy()
            .into_owned();
        let spawn_error = |error: &io::Error| {
            Box::new(self.create_stopped_result(
                started_at,
                ExecutionStatus::SpawnError,
                &error.to_string(),
            ))
        };
        let temp_attempt = self.get_bash_temp_root().and_then(|root| {
            let path = Path::new(&root)
                .join(&session_dir)
                .join(&file_name)
                .to_string_lossy()
                .into_owned();
            let mut file = BashFileOutput::new(path, &platform, legacy.clone());
            match file.prepare() {
                Ok(()) => Ok(file),
                Err(error) => {
                    file.discard();
                    Err(error)
                }
            }
        });
        let mut file = match temp_attempt {
            Ok(file) => file,
            Err(error) => {
                if is_stopped() {
                    return Err(cancelled());
                }
                if !is_bash_temp_unavailable(&error) {
                    return Err(spawn_error(&error));
                }
                // Reading the data directory back while it is written to is avoided by the
                // temporary directory; failing that, the old location is used in full.
                let mut file = BashFileOutput::new(fallback_path, &platform, legacy.clone());
                if let Err(error) = file.prepare() {
                    file.discard();
                    return Err(if is_stopped() {
                        cancelled()
                    } else {
                        spawn_error(&error)
                    });
                }
                file
            }
        };
        if is_stopped() {
            file.discard();
            return Err(cancelled());
        }
        Ok(PreparedBashOutput {
            file,
            legacy_output_encoding: legacy,
        })
    }

    /// Runs one execution in the foreground (see the module text).
    pub fn run(
        &self,
        request: &ExecutionRequest,
        options: &ExecutionRunOptions,
        cancel: &CancelToken,
    ) -> ExecutionResult {
        self.run_with_hooks(request, options, cancel, &RunHooks::default(), None, None)
    }

    /// `run` with the lifecycle hooks of a background run, an output file it prepared
    /// (`preparedBashOutput`) and the output paths it published (the original keeps them per
    /// request object).
    pub(crate) fn run_with_hooks(
        &self,
        request: &ExecutionRequest,
        options: &ExecutionRunOptions,
        cancel: &CancelToken,
        hooks: &RunHooks,
        prepared: Option<PreparedBashOutput>,
        known_paths: Option<ExecutionOutputPaths>,
    ) -> ExecutionResult {
        let started_at = self.clock.wall_ms();
        let use_bash_merged_output = is_bash_merged_output_request(request);
        let mut paths = known_paths.unwrap_or_else(|| self.output_paths_for_request(request));
        let mut prepared_output = prepared;
        if prepared_output.is_none() && self.uses_bash_temp_output(request) {
            match self.prepare_bash_output(&paths, cancel, started_at) {
                Ok(prepared) => {
                    // The path is fixed before anything publishes it.
                    paths = ExecutionOutputPaths {
                        output_path: Some(prepared.file.path.clone()),
                        stderr_persisted_output_path: None,
                        stdout_persisted_output_path: Some(prepared.file.path.clone()),
                    };
                    prepared_output = Some(prepared);
                }
                Err(result) => {
                    self.emit_result(options, &result);
                    return *result;
                }
            }
        }
        if self.closing.load(Ordering::SeqCst) {
            if let Some(mut prepared) = prepared_output {
                prepared.file.discard();
            }
            return self.create_stopped_result(
                started_at,
                ExecutionStatus::Cancelled,
                "Execution adapter is shutting down",
            );
        }
        if cancel.is_cancelled() {
            if let Some(mut prepared) = prepared_output {
                prepared.file.discard();
            }
            return self.create_stopped_result(
                started_at,
                ExecutionStatus::Cancelled,
                "Execution cancelled before spawn",
            );
        }

        let platform = self.platform();
        let had_prepared_output = prepared_output.is_some();
        let (mut file, legacy_output_encoding) = match prepared_output {
            Some(prepared) => (Some(prepared.file), prepared.legacy_output_encoding),
            None => {
                let legacy = resolve_legacy_execution_output_encoding(&platform, &self.process_env);
                let file = use_bash_merged_output.then(|| {
                    BashFileOutput::new(
                        paths
                            .stdout_persisted_output_path
                            .clone()
                            .unwrap_or_default(),
                        &platform,
                        legacy.clone(),
                    )
                });
                (file, legacy)
            }
        };

        let state = Arc::new(Mutex::new(StopState::default()));
        let stop_token = CancelToken::new();
        let file_mode = file.is_some();
        let request_stop: StopFn = {
            let state = state.clone();
            let stop_token = stop_token.clone();
            Arc::new(move |reason: StopReason| {
                let mut current = lock(&state);
                if current.settled || current.stop_requested || (file_mode && current.exited) {
                    return;
                }
                current.stop_requested = true;
                match reason {
                    StopReason::Timeout => current.timed_out = true,
                    StopReason::Cancelled => current.cancelled = true,
                    StopReason::OutputLimit => current.output_limit_exceeded = true,
                }
                drop(current);
                stop_token.cancel(CancelReason::Other(format!("{reason:?}")));
            })
        };
        let execution_id = self.register_active_execution(request_stop.clone());
        let cancel_guard = {
            let stop = request_stop.clone();
            cancel.on_cancel(move |_| stop(StopReason::Cancelled))
        };

        let context = RunContext {
            options,
            started_at,
            state: state.clone(),
            stop_token,
            request_stop,
            legacy_output_encoding,
            platform,
            hooks,
        };
        let result = self.run_started(
            request,
            &paths,
            file.as_mut(),
            had_prepared_output,
            &context,
        );

        lock(&state).settled = true;
        drop(cancel_guard);
        if let Some(file) = &file {
            file.stop_watching();
            file.close();
        }
        self.complete_active_execution(execution_id);
        result
    }

    fn stopped_before_spawn(&self, context: &RunContext<'_>) -> bool {
        lock(&context.state).stop_requested || self.closing.load(Ordering::SeqCst)
    }

    fn pre_spawn_stopped_result(&self, started_at: i64) -> ExecutionResult {
        // The timer starts after the spawn, so a stop before it is a cancellation or the
        // adapter closing.
        let message = if self.closing.load(Ordering::SeqCst) {
            "Execution adapter is shutting down"
        } else {
            "Execution cancelled before spawn"
        };
        self.create_stopped_result(started_at, ExecutionStatus::Cancelled, message)
    }

    fn run_started(
        &self,
        request: &ExecutionRequest,
        paths: &ExecutionOutputPaths,
        mut file: Option<&mut BashFileOutput>,
        had_prepared_output: bool,
        context: &RunContext<'_>,
    ) -> ExecutionResult {
        let started_at = context.started_at;
        let timeout_ms = request.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS);
        let prepared = self.prepare_child_spawn(request);
        if self.stopped_before_spawn(context) {
            if let Some(file) = file.as_deref_mut()
                && had_prepared_output
            {
                file.discard();
            }
            return self.pre_spawn_stopped_result(started_at);
        }
        if let Some(file) = file.as_deref_mut() {
            if !had_prepared_output && let Err(error) = file.prepare() {
                file.discard();
                return self.spawn_failure(request, context, &error.to_string(), None, Some(file));
            }
            if self.stopped_before_spawn(context) {
                file.discard();
                return self.pre_spawn_stopped_result(started_at);
            }
        }

        let (program, mut args) = spawn_program(&prepared.command);
        if let Some(file) = file.as_deref()
            && let Some(script) = args.last_mut()
        {
            *script = format!("exec >>{} 2>&1\n{script}", shell_quote_always(&file.path));
        }
        let stdin = match &request.stdin {
            Some(ExecutionStdin::Text(text)) => text.as_bytes().to_vec(),
            Some(ExecutionStdin::Bytes(bytes)) => bytes.clone(),
            None => Vec::new(),
        };
        let spec = ChildSpec {
            program: program.clone(),
            args,
            cwd: prepared.cwd.as_ref().map(PathBuf::from),
            env: prepared
                .env
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            clear_env: true,
            stdin: Some(stdin),
            new_process_group: context.platform != "win32",
            max_output_bytes: zc_rt::child::DEFAULT_MAX_OUTPUT_BYTES,
            extra_pipes: Vec::new(),
        };
        let policy = if file.is_some() {
            KillPolicy {
                term_to_kill: Duration::from_millis(BASH_SIGTERM_TO_SIGKILL_MS),
                ..KillPolicy::default()
            }
        } else {
            generic_kill_policy()
        };
        let child = match spawn_child_with(&spec, &policy) {
            Ok(child) => child,
            Err(error) => {
                let message = match &error {
                    zc_rt::RtError::Io(io_error) => {
                        format!("spawn {program} {}", node_error_code(io_error))
                    }
                    other => other.to_string(),
                };
                self.emit(
                    context.options,
                    &ExecutionEvent::Started {
                        pid: None,
                        timestamp: started_at,
                    },
                );
                if let Some(file) = file.as_deref_mut() {
                    file.discard();
                }
                return self.spawn_failure(request, context, &message, None, file);
            }
        };
        let pid = i64::from(child.pid());

        let (exit, stdout, stderr) = match file.as_deref() {
            Some(file) => {
                let exit = self.watch_bash_child(request, child, file, pid, timeout_ms, context);
                let output_limit_exceeded = lock(&context.state).output_limit_exceeded;
                let stdout = self.read_bash_result(file, request, &exit, output_limit_exceeded);
                (exit, stdout, empty_stream())
            }
            None => {
                let (exit, stdout, stderr) =
                    self.watch_piped_child(request, paths, child, pid, timeout_ms, context);
                (exit, stdout.result(), stderr.result())
            }
        };
        let (timed_out, mut cancelled, output_limit_exceeded) = {
            let current = lock(&context.state);
            (
                current.timed_out,
                current.cancelled,
                current.output_limit_exceeded,
            )
        };
        let completed_at = self.clock.wall_ms();
        if file.is_some() && output_limit_exceeded {
            cancelled = true;
        }
        let status = self.status_from_exit(&exit, timed_out, cancelled, output_limit_exceeded);
        let failure = if let Some(message) = &exit.error {
            Some(self.to_failure(ExecutionFailureType::SpawnError, message))
        } else if file.is_some() && output_limit_exceeded {
            Some(self.to_failure(
                ExecutionFailureType::OutputLimit,
                "Command killed: output file exceeded 5GB",
            ))
        } else {
            self.status_failure(timed_out, cancelled, output_limit_exceeded, timeout_ms)
        };
        let resolved_cwd = if status == ExecutionStatus::Completed && exit.code == Some(0) {
            read_captured_cwd(prepared.cwd_file_path.as_deref(), prepared.cwd_dialect)
        } else {
            None
        };
        let result = self.create_result(ResultParts {
            status,
            started_at,
            completed_at,
            stdout,
            stderr,
            timed_out,
            cancelled,
            pid: Some(pid),
            exit_code: exit.code,
            signal: exit.signal,
            error: failure,
            resolved_cwd,
        });
        self.emit_result(context.options, &result);
        result
    }

    /// Watches a Bash child until it exits or is stopped: its output file's size and progress,
    /// the time limit, and the stray pipe output it appends to the file.
    fn watch_bash_child(
        &self,
        request: &ExecutionRequest,
        child: RunningChild,
        file: &BashFileOutput,
        pid: i64,
        timeout_ms: i64,
        context: &RunContext<'_>,
    ) -> ExitState {
        {
            let stop = context.request_stop.clone();
            file.watch_limit(
                self.persisted_output_limit(request),
                Arc::new(move || stop(StopReason::OutputLimit)),
            );
        }
        let backgrounded = context
            .hooks
            .is_backgrounded
            .as_ref()
            .is_some_and(|is_backgrounded| is_backgrounded());
        if let Some(on_event) = context.options.on_event.clone()
            && !backgrounded
        {
            let clock = self.clock.clone();
            let started_at = context.started_at;
            file.watch_progress(
                self.progress_tail_bytes(),
                self.progress_threshold_ms(),
                self.progress_interval_ms(),
                Arc::new(move |output, preview| {
                    let now = clock.wall_ms();
                    on_event(&ExecutionEvent::Progress {
                        elapsed_ms: now - started_at,
                        pid: Some(pid),
                        stdout_bytes: output.bytes,
                        stderr_bytes: 0,
                        output_preview: Some(preview.clone()),
                        stdout_tail: Some(output.text.clone()),
                        stderr_tail: None,
                        timestamp: now,
                    });
                }),
            );
        }
        self.emit(
            context.options,
            &ExecutionEvent::Started {
                pid: Some(pid),
                timestamp: context.started_at,
            },
        );
        // The time limit covers the child only: it starts after the spawn.
        let _timer = (timeout_ms > 0).then(|| {
            let stop = context.request_stop.clone();
            self.clock.schedule(
                Duration::from_millis(timeout_ms as u64),
                Box::new(move || stop(StopReason::Timeout)),
            )
        });
        loop {
            match child.events().recv(&context.stop_token) {
                Ok(ChildEvent::Stdout(chunk) | ChildEvent::Stderr(chunk)) => file.append(&chunk),
                Ok(ChildEvent::Exit { status, signal }) => {
                    lock(&context.state).exited = true;
                    file.stop_watching();
                    if let Some(on_exit) = &context.hooks.on_exit {
                        on_exit();
                    }
                    return ExitState {
                        code: status.map(i64::from),
                        signal: signal.map(signal_name),
                        error: None,
                    };
                }
                Err(_) => {
                    let (stop_requested, timed_out) = {
                        let mut current = lock(&context.state);
                        current.exited = true;
                        (current.stop_requested, current.timed_out)
                    };
                    file.stop_watching();
                    if let Some(on_exit) = &context.hooks.on_exit {
                        on_exit();
                    }
                    if !stop_requested {
                        // The child's events ended without its exit: it is gone.
                        return ExitState {
                            code: None,
                            signal: Some(signal_name(libc::SIGKILL)),
                            error: None,
                        };
                    }
                    // The root shell's exit does not mean its group and the descendants that
                    // inherited its output are gone; the whole tree is stopped.
                    self.terminate_bash_process_tree(child);
                    return ExitState {
                        code: Some(if timed_out { 143 } else { 137 }),
                        signal: None,
                        error: None,
                    };
                }
            }
        }
    }

    /// Watches a generic child: collects both pipes (with progress events and output events),
    /// applies the time limit and stops the child's process group when asked.
    fn watch_piped_child(
        &self,
        request: &ExecutionRequest,
        paths: &ExecutionOutputPaths,
        child: RunningChild,
        pid: i64,
        timeout_ms: i64,
        context: &RunContext<'_>,
    ) -> (ExitState, OutputCollector, OutputCollector) {
        let notify = || -> Option<Box<dyn FnOnce() + Send>> {
            let stop = context.request_stop.clone();
            let kill = request
                .output_limit
                .as_ref()
                .and_then(|limit| limit.kill_process_on_persisted_limit)
                == Some(true);
            kill.then(|| {
                Box::new(move || stop(StopReason::OutputLimit)) as Box<dyn FnOnce() + Send>
            })
        };
        let mut stdout = self.create_output_collector(
            request,
            paths.stdout_persisted_output_path.clone(),
            context.legacy_output_encoding.clone(),
            notify(),
            None,
        );
        let mut stderr = self.create_output_collector(
            request,
            paths.stderr_persisted_output_path.clone(),
            context.legacy_output_encoding.clone(),
            notify(),
            None,
        );
        let mut stdout_decoder =
            create_execution_output_stream_decoder(context.legacy_output_encoding.as_deref());
        let mut stderr_decoder =
            create_execution_output_stream_decoder(context.legacy_output_encoding.as_deref());
        self.emit(
            context.options,
            &ExecutionEvent::Started {
                pid: Some(pid),
                timestamp: context.started_at,
            },
        );
        let _timer = (timeout_ms > 0).then(|| {
            let stop = context.request_stop.clone();
            self.clock.schedule(
                Duration::from_millis(timeout_ms as u64),
                Box::new(move || stop(StopReason::Timeout)),
            )
        });
        let never = CancelToken::new();
        let tick = Duration::from_millis(self.progress_interval_ms());
        let mut force_exit_at: Option<Instant> = None;
        let mut exit: Option<ExitState> = None;
        let mut drain_until: Option<Instant> = None;
        let mut termination_requested = false;
        loop {
            let token = if termination_requested || exit.is_some() {
                &never
            } else {
                &context.stop_token
            };
            let deadline = drain_until.or(force_exit_at);
            let wait = deadline.map_or(tick, |at| {
                at.saturating_duration_since(Instant::now()).min(tick)
            });
            match child.events().recv_timeout(wait, token) {
                Ok(Some(ChildEvent::Stdout(chunk))) => {
                    stdout.append(&chunk);
                    let text = stdout_decoder.write(&chunk);
                    let timestamp = self.clock.wall_ms();
                    self.emit(
                        context.options,
                        &ExecutionEvent::Stdout {
                            chunk,
                            text,
                            timestamp,
                        },
                    );
                }
                Ok(Some(ChildEvent::Stderr(chunk))) => {
                    stderr.append(&chunk);
                    let text = stderr_decoder.write(&chunk);
                    let timestamp = self.clock.wall_ms();
                    self.emit(
                        context.options,
                        &ExecutionEvent::Stderr {
                            chunk,
                            text,
                            timestamp,
                        },
                    );
                }
                Ok(Some(ChildEvent::Exit { status, signal })) => {
                    lock(&context.state).exited = true;
                    if exit.is_none() {
                        exit = Some(ExitState {
                            code: status.map(i64::from),
                            signal: signal.map(signal_name),
                            error: None,
                        });
                    }
                    // What is still buffered or written by descendants comes within the drain
                    // time; the pipes are then given up.
                    drain_until = Some(Instant::now() + Duration::from_millis(IO_DRAIN_TIMEOUT_MS));
                }
                Ok(None) => {
                    let now = Instant::now();
                    if drain_until.is_some_and(|at| now >= at) {
                        break;
                    }
                    if exit.is_none() && force_exit_at.is_some_and(|at| now >= at) {
                        exit = Some(ExitState {
                            code: None,
                            signal: Some(signal_name(libc::SIGKILL)),
                            error: None,
                        });
                        break;
                    }
                    let elapsed = self.clock.wall_ms() - context.started_at;
                    if exit.is_none() && elapsed >= self.progress_threshold_ms() as i64 {
                        self.emit(
                            context.options,
                            &ExecutionEvent::Progress {
                                elapsed_ms: elapsed,
                                pid: Some(pid),
                                stdout_bytes: stdout.bytes(),
                                stderr_bytes: stderr.bytes(),
                                output_preview: None,
                                stdout_tail: stdout.tail_text(),
                                stderr_tail: stderr.tail_text(),
                                timestamp: self.clock.wall_ms(),
                            },
                        );
                    }
                }
                Err(zc_rt::RtError::Cancelled(_)) => {
                    termination_requested = true;
                    terminate_generic_posix_process_group(&child);
                    force_exit_at =
                        Some(Instant::now() + Duration::from_millis(FORCE_EXIT_AFTER_KILL_MS));
                }
                Err(_) => break,
            }
        }
        stdout.close();
        stderr.close();
        let exit = exit.unwrap_or(ExitState {
            code: None,
            signal: Some(signal_name(libc::SIGKILL)),
            error: None,
        });
        drop(child);
        (exit, stdout, stderr)
    }

    fn spawn_failure(
        &self,
        request: &ExecutionRequest,
        context: &RunContext<'_>,
        message: &str,
        pid: Option<i64>,
        file: Option<&mut BashFileOutput>,
    ) -> ExecutionResult {
        if self.stopped_before_spawn(context) {
            return self.pre_spawn_stopped_result(context.started_at);
        }
        let stdout = match file {
            Some(file) => file.result(self.bash_inline_limit(request)),
            None => empty_stream(),
        };
        let result = self.create_result(ResultParts {
            status: ExecutionStatus::SpawnError,
            started_at: context.started_at,
            completed_at: self.clock.wall_ms(),
            stdout,
            stderr: empty_stream(),
            timed_out: false,
            cancelled: false,
            pid,
            exit_code: None,
            signal: None,
            error: Some(self.to_failure(ExecutionFailureType::SpawnError, message)),
            resolved_cwd: None,
        });
        self.emit_result(context.options, &result);
        result
    }
}
