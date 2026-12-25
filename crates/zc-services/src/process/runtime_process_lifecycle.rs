//! Port of `packages/services/src/process/runtimeProcessLifecycle.ts` (88 lines): what is told of
//! an agent's process from its start to its end, and who is told.
//!
//! TYPES ONLY, PROVEN BY THE FILES THAT USE THEM; none does yet. By search 0 other files under
//! crates/ name one of these, so for each of [`RuntimeProcessSpawnEvent`],
//! [`RuntimeProcessReadyEvent`], [`RuntimeProcessExitEvent`], [`RuntimeProcessErrorEvent`],
//! [`RuntimeProcessExceptionEvent`], [`RuntimeTaskCountChangedEvent`],
//! [`RuntimeProcessLifecycleReporter`] and [`RuntimeTaskReporter`]: no reader ported yet.
//!
//! NO DEBUG: [`RuntimeProcessSpawnEvent`] and [`RuntimeProcessErrorEvent`] (a command's free
//! arguments, an error's text), [`RuntimeProcessExitEvent`] (the end of the standard error) and
//! [`RuntimeProcessExceptionEvent`] (a diagnostic with an error's text).
//!
//! Difference: the three methods that the original's reporter may leave out do nothing here unless
//! they are written.

use zc_shared::process_diagnostic::ZCodeProcessDiagnostic;

/// A process has been started.
#[derive(Clone, PartialEq)]
pub struct RuntimeProcessSpawnEvent {
    /// The process's lane, for example `mcp-status`; absent for the chat's own. Processes of
    /// several lanes with one directory and one command are told apart by it.
    pub lane: Option<String>,
    /// The process.
    pub pid: u32,
    /// The agent's provider.
    pub provider: String,
    /// The workspace it runs for.
    pub workspace_path: String,
    /// The program.
    pub command: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// When it was started, epoch milliseconds.
    pub started_at: i64,
    /// Which start of this runtime it is.
    pub runtime_generation: u64,
    /// This start's own id.
    pub runtime_instance_id: String,
}

/// A process answers.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeProcessReadyEvent {
    /// The lane, as in [`RuntimeProcessSpawnEvent`].
    pub lane: Option<String>,
    /// The process.
    pub pid: u32,
    /// The agent's provider.
    pub provider: String,
    /// The workspace it runs for.
    pub workspace_path: String,
    /// When it was ready, epoch milliseconds.
    pub ready_at: i64,
    /// Milliseconds from its start until then.
    pub startup_duration_ms: i64,
    /// Which start of this runtime it is.
    pub runtime_generation: u64,
    /// This start's own id.
    pub runtime_instance_id: String,
}

/// Why a process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeProcessTerminationKind {
    /// `"expected"`: its host ended it.
    Expected,
    /// `"unexpected"`: it ended by itself.
    Unexpected,
    /// `"watchdog_recycle"`: the watchdog replaced it.
    WatchdogRecycle,
}

/// A process has ended.
#[derive(Clone, PartialEq)]
pub struct RuntimeProcessExitEvent {
    /// The lane, as in [`RuntimeProcessSpawnEvent`].
    pub lane: Option<String>,
    /// The process.
    pub pid: u32,
    /// The agent's provider.
    pub provider: String,
    /// The workspace it ran for.
    pub workspace_path: String,
    /// Its exit code; `None` when a signal ended it.
    pub exit_code: Option<i32>,
    /// The signal's name, for example `SIGTERM`.
    pub signal: Option<String>,
    /// When it ended, epoch milliseconds.
    pub ended_at: i64,
    /// Why it ended.
    pub termination_kind: RuntimeProcessTerminationKind,
    /// The reason in words.
    pub termination_reason: Option<String>,
    /// Whether it had been ready.
    pub runtime_ready: bool,
    /// Which start of this runtime it was.
    pub runtime_generation: u64,
    /// This start's own id.
    pub runtime_instance_id: String,
    /// Milliseconds from its start to its end.
    pub uptime_ms: i64,
    /// How many lines it wrote to its standard error.
    pub stderr_line_count: u64,
    /// The last of them.
    pub stderr_tail: Option<Vec<String>>,
}

/// A process could not be started or its handle failed.
#[derive(Clone, PartialEq)]
pub struct RuntimeProcessErrorEvent {
    /// The lane, as in [`RuntimeProcessSpawnEvent`].
    pub lane: Option<String>,
    /// The process; `None` when there never was one.
    pub pid: Option<u32>,
    /// The agent's provider.
    pub provider: String,
    /// The workspace it was to run for.
    pub workspace_path: String,
    /// The program.
    pub command: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// The error's name.
    pub error_name: String,
    /// The error's code.
    pub error_code: Option<String>,
    /// The error's text.
    pub error_message: String,
    /// The error's stack.
    pub error_stack: Option<String>,
    /// Which start of this runtime it was.
    pub runtime_generation: u64,
    /// This start's own id.
    pub runtime_instance_id: String,
    /// When it happened, epoch milliseconds.
    pub occurred_at: i64,
}

/// Is told of a process's life.
pub trait RuntimeProcessLifecycleReporter: Send + Sync {
    /// A process has been started.
    fn on_spawn(&self, event: &RuntimeProcessSpawnEvent);
    /// A process answers.
    fn on_ready(&self, _event: &RuntimeProcessReadyEvent) {}
    /// A process has ended.
    fn on_exit(&self, event: &RuntimeProcessExitEvent);
    /// A process could not be started or its handle failed.
    fn on_error(&self, _event: &RuntimeProcessErrorEvent) {}
    /// A process has told of an error that nothing in it caught.
    fn on_exception(&self, _event: &RuntimeProcessExceptionEvent) {}
}

/// A process has told of an error that nothing in it caught.
#[derive(Clone, PartialEq)]
pub struct RuntimeProcessExceptionEvent {
    /// The lane, as in [`RuntimeProcessSpawnEvent`].
    pub lane: Option<String>,
    /// The process.
    pub pid: u32,
    /// The agent's provider.
    pub provider: String,
    /// The workspace it runs for.
    pub workspace_path: String,
    /// Which start of this runtime it is.
    pub runtime_generation: u64,
    /// This start's own id.
    pub runtime_instance_id: String,
    /// What it told.
    pub diagnostic: ZCodeProcessDiagnostic,
}

/// Another number of tasks runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeTaskCountChangedEvent {
    /// How many run now.
    pub running_task_count: u64,
}

/// Is told how many tasks run.
pub trait RuntimeTaskReporter: Send + Sync {
    /// Another number of tasks runs.
    fn on_running_task_count_changed(&self, event: RuntimeTaskCountChangedEvent);
}
