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
//! - NOT YET PORTED (lane t2, stage 2, background commands): `BackgroundTaskRecord`,
//!   `InternalExecutionRunOptions` (its lifecycle hooks), `BashBackgroundLifecycleMode`,
//!   `BashBackgroundLifecycleResult`.

use std::sync::Arc;

use zc_rt::Clock;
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
