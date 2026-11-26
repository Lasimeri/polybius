//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/execution.port.ts`: the subprocess
//! execution boundary.
//!
//! Differences from the TypeScript:
//! - `shell?: true | string` is [`ExecutionShell`]; `stdin?: string | Uint8Array` is
//!   [`ExecutionStdin`]; the `"stdout" | "stderr"` variant of [`ExecutionEvent`] is two variants.
//! - `cause?: unknown` of the data type [`ExecutionFailure`] is a JSON value.
//! - Dates are epoch milliseconds (ISO strings where the type crosses JSON, lane o4's
//!   convention).
//! - `ExecutionRunOptions.signal` is the `cancel` parameter; `onEvent` is a shared callback.
//!   Optional methods follow lane o4's rule (default `PortError::Unsupported`,
//!   [`ExecutionPort::implements`]).
//! - `BackgroundBashOutputResult` is `zc_shared::background_bash_output`'s (lanes o1-o3;
//!   unverified until that file is ported).

use std::fmt;
use std::sync::Arc;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use zc_rt::CancelToken;
use zc_shared::background_bash_output::BackgroundBashOutputResult;

use super::session_port::PortError;
use crate::tracing::tracer::{ExecutionContext, TraceContext};

/// `shell?: true | string`: the default shell, or the shell executable to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionShell {
    /// `true`
    Default,
    /// A shell executable.
    Path(String),
}

impl Serialize for ExecutionShell {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            ExecutionShell::Default => serializer.serialize_bool(true),
            ExecutionShell::Path(path) => serializer.serialize_str(path),
        }
    }
}

impl<'de> Deserialize<'de> for ExecutionShell {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::Bool(true) => Ok(ExecutionShell::Default),
            Value::String(path) => Ok(ExecutionShell::Path(path)),
            _ => Err(D::Error::custom("shell must be true or a string")),
        }
    }
}

/// `shellProfile: "posix-bash"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExecutionShellProfile {
    /// `"posix-bash"`
    #[serde(rename = "posix-bash")]
    PosixBash,
}

/// What to run, discriminated by `mode`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all_fields = "camelCase")]
pub enum ExecutionCommand {
    /// `{ mode: "argv", file, args? }`
    #[serde(rename = "argv")]
    Argv {
        file: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Vec<String>>,
    },
    /// `{ mode: "shell", command, shell?, shellProfile?, shellOverride? }`
    #[serde(rename = "shell")]
    Shell {
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shell: Option<ExecutionShell>,
        /// Internal Bash tool shell selection profile. This must not be exposed through hooks,
        /// user config, or generic shell execution.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shell_profile: Option<ExecutionShellProfile>,
        /// ZCode runtime-provided Bash shell selection. Current consumers must only use this
        /// when `shell_profile` is `posix-bash`; generic shell execution must ignore it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shell_override: Option<ExecutionShellSelection>,
    },
}

/// `"cmd" | "posix" | "git-bash"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExecutionShellDialect {
    /// `"cmd"`
    #[serde(rename = "cmd")]
    Cmd,
    /// `"posix"`
    #[serde(rename = "posix")]
    Posix,
    /// `"git-bash"`
    #[serde(rename = "git-bash")]
    GitBash,
}

/// `ExecutionShellDialect | "legacy-shell"`: the dialect of a shell selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExecutionShellSelectionDialect {
    /// `"cmd"`
    #[serde(rename = "cmd")]
    Cmd,
    /// `"posix"`
    #[serde(rename = "posix")]
    Posix,
    /// `"git-bash"`
    #[serde(rename = "git-bash")]
    GitBash,
    /// `"legacy-shell"`
    #[serde(rename = "legacy-shell")]
    LegacyShell,
}

/// `"auto-detected" | "user-config" | "legacy-fallback"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExecutionShellSource {
    /// `"auto-detected"`
    #[serde(rename = "auto-detected")]
    AutoDetected,
    /// `"user-config"`
    #[serde(rename = "user-config")]
    UserConfig,
    /// `"legacy-fallback"`
    #[serde(rename = "legacy-fallback")]
    LegacyFallback,
}

/// How a shell is shown to the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionShellDisplay {
    /// Stable provider-visible shell name. Never include absolute paths here. Examples:
    /// "bash", "zsh", "Git Bash", "CMD", "system shell".
    pub name: String,
}

/// A resolved shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionShellSelection {
    /// Stable id from UI/settings or resolver-generated auto id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Human-readable diagnostic label. This can include more detail than `display.name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Executable path when ZCode resolved a concrete shell. Omitted for legacy shell fallback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Shell syntax and cwd capture wrapper semantics.
    pub dialect: ExecutionShellSelectionDialect,
    /// Why this selection exists.
    pub source: ExecutionShellSource,
    /// Provider-visible stable name.
    pub display: ExecutionShellDisplay,
}

pub type ExecutionShellOverride = ExecutionShellSelection;

/// `"inherit" | "empty"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExecutionEnvBase {
    /// `"inherit"`
    #[serde(rename = "inherit")]
    Inherit,
    /// `"empty"`
    #[serde(rename = "empty")]
    Empty,
}

/// Changes to the environment of the child.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ExecutionEnvOverlay {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<ExecutionEnvBase>,
    /// Name -> value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unset: Option<Vec<String>>,
}

/// One way to run Bash-level embedded find/grep/rg, discriminated by `kind`. The command
/// backends are the execution strategy, deliberately below provider-visible policy so the
/// runtime can swap the implementation later.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum EmbeddedSearchBackend {
    /// `EmbeddedSearchInternalCliBackend`.
    #[serde(rename = "internal-cli")]
    InternalCli {
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Vec<String>>,
        /// The environment the backend call needs. When the desktop's Electron Helper runs
        /// zcode.cjs it must carry ELECTRON_RUN_AS_NODE=1, otherwise it starts as an Electron
        /// child process.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        env: Option<Map<String, Value>>,
    },
    /// `EmbeddedSearchArgv0DispatchBackend`.
    #[serde(rename = "argv0-dispatch")]
    Argv0Dispatch {
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Vec<String>>,
        /// See `InternalCli`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        env: Option<Map<String, Value>>,
    },
    /// `EmbeddedSearchNativeBinariesBackend`.
    #[serde(rename = "native-binaries")]
    NativeBinaries {
        find_command: String,
        grep_command: String,
        rg_command: String,
    },
}

/// The `kind: "embedded-search"` of [`ExecutionEmbeddedSearchPrelude`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ExecutionEmbeddedSearchPreludeKind {
    /// `"embedded-search"`
    #[default]
    #[serde(rename = "embedded-search")]
    EmbeddedSearch,
}

/// The Bash prelude that defines embedded find/grep/rg.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionEmbeddedSearchPrelude {
    pub kind: ExecutionEmbeddedSearchPreludeKind,
    pub backend: EmbeddedSearchBackend,
    /// When false, find/grep are not defined and only the rg fallback of the original contract
    /// stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find_and_grep_enabled: Option<bool>,
}

/// The sandbox the child runs in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionSandboxPolicy {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dangerously_disable_sandbox: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
}

/// `"none" | "on_truncate" | "always"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExecutionPersistOutput {
    /// `"none"`
    #[serde(rename = "none")]
    None,
    /// `"on_truncate"`
    #[serde(rename = "on_truncate")]
    OnTruncate,
    /// `"always"`
    #[serde(rename = "always")]
    Always,
}

/// How much output is kept inline, buffered and on disk.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionOutputLimit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_inline_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_buffer_bytes: Option<i64>,
    /// Controls whether stdout/stderr should be persisted to execution output files. For
    /// generic execution, `on_truncate` starts writing to disk after the inline truncation;
    /// Bash writes to disk from the spawn on, and this option only controls whether the file
    /// is kept after settling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persist_output: Option<ExecutionPersistOutput>,
    /// For generic execution, a hard limit per persisted stream; for Bash, a soft threshold of
    /// the combined file, checked every 5 seconds, ending the process once strictly exceeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_persisted_bytes: Option<i64>,
    /// The artifact limit of generic pipe execution; Bash's direct write keeps the whole file
    /// and does not use it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_artifact_bytes: Option<i64>,
    /// Stop the process tree when a persisted stream reaches `max_persisted_bytes`. Only
    /// controls generic collector execution; Bash's file soft threshold applies in the
    /// foreground and the background regardless of this switch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kill_process_on_persisted_limit: Option<bool>,
}

/// `stdin?: string | Uint8Array`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionStdin {
    Text(String),
    Bytes(Vec<u8>),
}

/// One execution.
#[derive(Debug, Clone, PartialEq)]
pub struct ExecutionRequest {
    pub command: ExecutionCommand,
    /// Normalized absolute cwd. Bash resolves omitted or relative cwd values from the session
    /// cwd.
    pub cwd: Option<String>,
    /// Internal Bash prelude used by the Bash tool only. This must never be accepted from user
    /// hooks or generic command runners.
    pub bash_prelude: Option<ExecutionEmbeddedSearchPrelude>,
    /// Internal state capture. Defaults to false and must only be enabled by the Bash tool for
    /// foreground executions. This must not be used for hooks or generic shell commands.
    pub capture_cwd_after_success: Option<bool>,
    pub env: Option<ExecutionEnvOverlay>,
    pub stdin: Option<ExecutionStdin>,
    pub timeout_ms: Option<i64>,
    pub output_limit: Option<ExecutionOutputLimit>,
    pub sandbox: Option<ExecutionSandboxPolicy>,
    pub trace: Option<TraceContext>,
}

impl ExecutionRequest {
    /// A request for `command` with every option absent.
    pub fn new(command: ExecutionCommand) -> ExecutionRequest {
        ExecutionRequest {
            command,
            cwd: None,
            bash_prelude: None,
            capture_cwd_after_success: None,
            env: None,
            stdin: None,
            timeout_ms: None,
            output_limit: None,
            sandbox: None,
            trace: None,
        }
    }
}

/// How an execution ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExecutionStatus {
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
    /// `"timed_out"`
    #[serde(rename = "timed_out")]
    TimedOut,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
    /// `"spawn_error"`
    #[serde(rename = "spawn_error")]
    SpawnError,
}

/// Why an execution failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExecutionFailureType {
    /// `"spawn_error"`
    #[serde(rename = "spawn_error")]
    SpawnError,
    /// `"timeout"`
    #[serde(rename = "timeout")]
    Timeout,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
    /// `"sandbox_violation"`
    #[serde(rename = "sandbox_violation")]
    SandboxViolation,
    /// `"output_limit"`
    #[serde(rename = "output_limit")]
    OutputLimit,
    /// `"unknown"`
    #[serde(rename = "unknown")]
    Unknown,
}

/// The failure of an execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutionFailure {
    #[serde(rename = "type")]
    pub type_: ExecutionFailureType,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Value>,
}

/// The captured output of one stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionStreamResult {
    pub text: String,
    pub bytes: i64,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_truncated: Option<bool>,
}

/// The result of an execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionResult {
    pub status: ExecutionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    pub stdout: ExecutionStreamResult,
    pub stderr: ExecutionStreamResult,
    pub duration_ms: i64,
    pub timed_out: bool,
    pub cancelled: bool,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub started_at: i64,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub completed_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ExecutionFailure>,
    /// Internal runtime state captured after a successful command; never provider-visible
    /// output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_cwd: Option<String>,
}

/// Bash progress computed from one bounded tail read; does not hold the whole command output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionOutputPreview {
    pub text: String,
    pub full_text: String,
    pub total_lines: i64,
    pub total_bytes: i64,
    pub lines_estimated: bool,
}

/// An event of a running execution. Bash only sends started, progress, completed and failed;
/// the per-chunk output events are only for pipe execution. `timestamp` is epoch milliseconds.
#[derive(Debug, Clone, PartialEq)]
pub enum ExecutionEvent {
    /// `{ type: "started", pid?, timestamp }`
    Started { pid: Option<i64>, timestamp: i64 },
    /// `{ type: "stdout", chunk, text, timestamp }`
    Stdout {
        chunk: Vec<u8>,
        text: String,
        timestamp: i64,
    },
    /// `{ type: "stderr", chunk, text, timestamp }`
    Stderr {
        chunk: Vec<u8>,
        text: String,
        timestamp: i64,
    },
    /// `{ type: "progress", ... }`
    Progress {
        elapsed_ms: i64,
        pid: Option<i64>,
        stdout_bytes: i64,
        stderr_bytes: i64,
        output_preview: Option<ExecutionOutputPreview>,
        stdout_tail: Option<String>,
        stderr_tail: Option<String>,
        timestamp: i64,
    },
    /// `{ type: "completed", result, timestamp }`
    Completed {
        result: Box<ExecutionResult>,
        timestamp: i64,
    },
    /// `{ type: "failed", error, timestamp }`
    Failed {
        error: ExecutionFailure,
        timestamp: i64,
    },
}

impl ExecutionEvent {
    /// The `type` of the event.
    pub fn type_(&self) -> &'static str {
        match self {
            ExecutionEvent::Started { .. } => "started",
            ExecutionEvent::Stdout { .. } => "stdout",
            ExecutionEvent::Stderr { .. } => "stderr",
            ExecutionEvent::Progress { .. } => "progress",
            ExecutionEvent::Completed { .. } => "completed",
            ExecutionEvent::Failed { .. } => "failed",
        }
    }
}

/// The `onEvent` callback of [`ExecutionRunOptions`].
pub type ExecutionEventCallback = Arc<dyn Fn(&ExecutionEvent) + Send + Sync>;

/// The `options` of [`ExecutionPort::run`] and [`ExecutionPort::start`].
#[derive(Clone, Default)]
pub struct ExecutionRunOptions {
    pub on_event: Option<ExecutionEventCallback>,
    pub context: Option<ExecutionContext>,
}

impl fmt::Debug for ExecutionRunOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExecutionRunOptions")
            .field("on_event", &self.on_event.is_some())
            .field(
                "context",
                &self.context.as_ref().map(|context| &context.trace),
            )
            .finish()
    }
}

/// `"running" | ExecutionStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BackgroundExecutionStatus {
    /// `"running"`
    #[serde(rename = "running")]
    Running,
    /// `"completed"`
    #[serde(rename = "completed")]
    Completed,
    /// `"failed"`
    #[serde(rename = "failed")]
    Failed,
    /// `"timed_out"`
    #[serde(rename = "timed_out")]
    TimedOut,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
    /// `"spawn_error"`
    #[serde(rename = "spawn_error")]
    SpawnError,
}

/// The `status: "running"` of [`BackgroundExecutionStartResult`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum BackgroundExecutionRunning {
    /// `"running"`
    #[default]
    #[serde(rename = "running")]
    Running,
}

/// A background execution that was started.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundExecutionStartResult {
    pub task_id: String,
    pub status: BackgroundExecutionRunning,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_persisted_output_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_persisted_output_path: Option<String>,
}

/// The state of a background execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundExecutionSnapshot {
    pub task_id: String,
    pub status: BackgroundExecutionStatus,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub started_at: i64,
    /// Epoch milliseconds.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::iso_date_opt"
    )]
    pub completed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_tail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_persisted_output_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_persisted_output_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<ExecutionResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ExecutionFailure>,
}

/// The optional methods of [`ExecutionPort`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExecutionOptionalMethod {
    Start,
    GetBackgroundTask,
    ReadBackgroundBashOutput,
    CancelBackgroundTask,
    Close,
}

/// The subprocess execution boundary.
pub trait ExecutionPort: Send + Sync {
    /// Whether the implementation provides `method` (default: none).
    fn implements(&self, method: ExecutionOptionalMethod) -> bool {
        let _ = method;
        false
    }

    fn run(
        &self,
        request: &ExecutionRequest,
        options: &ExecutionRunOptions,
        cancel: &CancelToken,
    ) -> Result<ExecutionResult, PortError>;

    /// Optional.
    fn start(
        &self,
        request: &ExecutionRequest,
        options: &ExecutionRunOptions,
        cancel: &CancelToken,
    ) -> Result<BackgroundExecutionStartResult, PortError> {
        let _ = (request, options, cancel);
        Err(PortError::Unsupported { method: "start" })
    }

    /// Optional.
    fn get_background_task(
        &self,
        task_id: &str,
    ) -> Result<Option<BackgroundExecutionSnapshot>, PortError> {
        let _ = task_id;
        Err(PortError::Unsupported {
            method: "getBackgroundTask",
        })
    }

    /// Optional. Reads only registered background Bash tasks, always the last 8 KiB of the
    /// file.
    fn read_background_bash_output(
        &self,
        task_id: &str,
        session_id: &str,
    ) -> Result<BackgroundBashOutputResult, PortError> {
        let _ = (task_id, session_id);
        Err(PortError::Unsupported {
            method: "readBackgroundBashOutput",
        })
    }

    /// Optional.
    fn cancel_background_task(
        &self,
        task_id: &str,
    ) -> Result<Option<BackgroundExecutionSnapshot>, PortError> {
        let _ = task_id;
        Err(PortError::Unsupported {
            method: "cancelBackgroundTask",
        })
    }

    /// Optional.
    fn close(&self) -> Result<(), PortError> {
        Err(PortError::Unsupported { method: "close" })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn commands_and_backends_cross_json() {
        let cases = [
            json!({ "mode": "argv", "file": "git", "args": ["status"] }),
            json!({ "mode": "shell", "command": "ls", "shell": true }),
            json!({
                "mode": "shell",
                "command": "ls",
                "shell": "/bin/zsh",
                "shellProfile": "posix-bash",
                "shellOverride": {
                    "dialect": "legacy-shell",
                    "source": "legacy-fallback",
                    "display": { "name": "system shell" }
                }
            }),
        ];
        for value in cases {
            let command: ExecutionCommand = serde_json::from_value(value.clone()).expect("reads");
            assert_eq!(serde_json::to_value(&command).expect("writes"), value);
        }
        assert!(
            serde_json::from_value::<ExecutionCommand>(
                json!({ "mode": "shell", "command": "ls", "shell": false })
            )
            .is_err()
        );
        let backend = json!({ "kind": "native-binaries", "findCommand": "f", "grepCommand": "g", "rgCommand": "r" });
        let parsed: EmbeddedSearchBackend = serde_json::from_value(backend.clone()).expect("reads");
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), backend);
    }

    #[test]
    fn events_name_their_type() {
        let event = ExecutionEvent::Stderr {
            chunk: b"x".to_vec(),
            text: "x".to_string(),
            timestamp: 0,
        };
        assert_eq!(event.type_(), "stderr");
    }
}
