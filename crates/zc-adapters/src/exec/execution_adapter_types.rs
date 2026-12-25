//! Port of `apps/zcode-cli/packages/adapters/src/exec/execution-adapter-types.ts`: the types the
//! parts of the execution adapter share.
//!
//! Differences from the TypeScript:
//! - `ExitState.error` is the spawn error's message (Node's `spawn <file> <CODE>` form).
//! - `NodeExecutionAdapterOptions` gains `cwd_capture_dir` (where `os.tmpdir()` would put the
//!   working-directory capture files) and `clock` (timers), and its `process_env` is an
//!   `EnvRecord`. `onToolExecResource` (resource telemetry) is not ported (docs/PORTING.md
//!   section 7).
//! - `OutputPersistenceMode` is the contract's `ExecutionPersistOutput`.
//! - `PreparedChildSpawn.spawnOptions` is reduced to what a child of `zc_rt::child` takes: the
//!   working directory and the whole environment.
//! - `InternalExecutionRunOptions` is [`RunHooks`]: of its members a Bash run uses
//!   `bashLifecycle.isBackgrounded` and `bashLifecycle.onExit`. `onPersistedLimit` stands outside
//!   this type, as `on_persisted_limit` of `output_collector`, handed on by
//!   `node_execution_adapter_base`. Not found under exec/ by a search for their names (they act
//!   on piped generic executions only): `shouldStopOnPersistedLimit`,
//!   `sharePersistedOutputLimitAcrossStreams`, `shouldRetainExecutionAfterRootExit`;
//!   `bashLifecycle.onBackgrounded` (it restarts the output-limit watchdog, which here runs for
//!   the whole run anyway); `preparedBashOutput` and `onOutputEncodingResolved` (the run prepares
//!   its own file; the legacy encoding is Windows only).
//! - `BackgroundTaskRecord` keeps its snapshot behind a lock and its completion as a latch.

use std::sync::{Arc, Mutex};

use zc_contracts::interfaces::execution_port::{
    BackgroundExecutionSnapshot, BackgroundExecutionStartResult, ExecutionResult,
};
use zc_rt::cancel::CancelGuard;
use zc_rt::latch::Latch;
use zc_rt::{CancelToken, Clock};
use zc_shared::runtime_env::EnvRecord;

use super::bash_file_output::BashFileOutput;
use super::execution_command::ResolvedSpawnCommand;
use crate::network::subprocess_env::NetworkEgressEnvPolicy;
use zc_contracts::interfaces::execution_port::ExecutionShellDialect;

/// How a child ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExitState {
    /// The exit code.
    pub code: Option<i64>,
    /// The terminating signal's name (`SIGTERM`, ...).
    pub signal: Option<String>,
    /// The spawn error's message.
    pub error: Option<String>,
}

/// Where the output of a request goes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecutionOutputPaths {
    /// The one output file of the request.
    pub output_path: Option<String>,
    /// The stderr artifact.
    pub stderr_persisted_output_path: Option<String>,
    /// The stdout artifact.
    pub stdout_persisted_output_path: Option<String>,
}

/// A Bash output file prepared before the run (in the Bash temporary directory).
pub struct PreparedBashOutput {
    /// The file.
    pub file: BashFileOutput,
    /// The legacy output encoding (always `None` off Windows).
    pub legacy_output_encoding: Option<String>,
}

/// A child ready to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedChildSpawn {
    /// The program and its arguments.
    pub command: ResolvedSpawnCommand,
    /// The shell dialect the working directory is read in.
    pub cwd_dialect: ExecutionShellDialect,
    /// The file the final working directory is written to.
    pub cwd_file_path: Option<String>,
    /// The working directory of the child.
    pub cwd: Option<String>,
    /// The whole environment of the child.
    pub env: EnvRecord,
}

/// The options of the execution adapter.
#[derive(Clone, Default)]
pub struct NodeExecutionAdapterOptions {
    /// The root of the output files (default `<storage root>/cli/exec`).
    pub output_root_dir: Option<String>,
    /// A temporary parent directory preferred for Bash output files.
    pub bash_output_temp_dir: Option<String>,
    /// The artifact limit of a request that names none.
    pub max_persisted_output_bytes: Option<i64>,
    /// The network egress variables of children.
    pub network: Option<NetworkEgressEnvPolicy>,
    /// The Node platform name (default this machine's).
    pub platform: Option<String>,
    /// The environment children inherit (default this process's).
    pub process_env: Option<EnvRecord>,
    /// How often progress events come.
    pub progress_interval_ms: Option<u64>,
    /// How much output a progress event carries.
    pub progress_tail_bytes: Option<u64>,
    /// When progress events start.
    pub progress_threshold_ms: Option<u64>,
    /// Where working-directory capture files go (default `os.tmpdir()` of the environment).
    pub cwd_capture_dir: Option<String>,
    /// The clock of the timeouts (default the system clock).
    pub clock: Option<Arc<dyn Clock>>,
}

impl std::fmt::Debug for NodeExecutionAdapterOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeExecutionAdapterOptions")
            .field("output_root_dir", &self.output_root_dir)
            .field("bash_output_temp_dir", &self.bash_output_temp_dir)
            .field("cwd_capture_dir", &self.cwd_capture_dir)
            .finish()
    }
}

/// `BackgroundTaskRecord`: a background execution, its state and how to stop it.
pub struct BackgroundTaskRecord {
    /// The state (`BackgroundExecutionSnapshot` fields of the record).
    pub(crate) snapshot: Mutex<BackgroundExecutionSnapshot>,
    /// The session of the request's trace.
    pub(crate) session_id: Option<String>,
    /// A Bash command (one merged output file).
    pub(crate) is_bash: bool,
    /// Set once the record is finalized (`completion`).
    pub(crate) completion: Latch,
    /// Stops the execution (`controller`).
    pub(crate) controller: CancelToken,
    /// The link to the caller's cancellation until the task is in the background
    /// (`externalAbort`).
    pub(crate) external_abort: Mutex<Option<CancelGuard>>,
}

/// `BashBackgroundLifecycleMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BashBackgroundLifecycleMode {
    /// `explicit`: the call asked for the background.
    Explicit,
    /// `auto_on_timeout`: moved there when the time limit passes.
    AutoOnTimeout,
}

/// `BashBackgroundLifecycleResult`.
#[derive(Debug, Clone, PartialEq)]
pub enum BashBackgroundLifecycleResult {
    /// `{ kind: "foreground", result }`
    Foreground(Box<ExecutionResult>),
    /// `{ kind: "backgrounded", task }`
    Backgrounded(BackgroundExecutionStartResult),
}

/// The lifecycle hooks of one run (`InternalExecutionRunOptions`, see the module text).
#[derive(Clone, Default)]
pub struct RunHooks {
    /// `bashLifecycle.isBackgrounded`: a Bash run that is in the background gets no progress
    /// watch.
    pub is_backgrounded: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    /// `bashLifecycle.onExit`: the root process of a Bash run exited.
    pub on_exit: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// Why a running execution is stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopReason {
    /// Its time limit passed.
    Timeout,
    /// It was cancelled.
    Cancelled,
    /// Its output exceeded the limit.
    OutputLimit,
}
