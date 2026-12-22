//! Port of `apps/zcode-cli/packages/cli/src/cli-types.ts` (141 lines): the dependencies and the
//! small types of the commands.
//!
//! Differences from the TypeScript:
//! - `RunDependencies` carries what the ported commands read. The original's optional functions
//!   (test doubles of the bootstrap module) are added with the command that uses them; so far
//!   `resolveLatestSession`, `exitProcess` and `shutdownProcess`.
//! - The environment and the home directory are always given (the original falls back to
//!   `process.env` and `os.homedir()`), and so are the program's own argv (`process.argv`) and
//!   the bundled provider release (the original's single executable asset).
//! - [`CliContext`] is `RunContext` with streams that several threads may write to: a session
//!   event is written by the thread that raised it.
//!
//! PARTIAL: the members of the commands that are not ported yet.

use std::io::Write;
use std::sync::{Arc, Mutex};

use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_shared_types::index::{OutputStream, RunContext};

use crate::env::CliEnv;
use crate::headless_workflow::HeadlessWrite;
use crate::resume::ResolveLatestSession;
use crate::shutdown::{CliShutdownProcess, ExitProcess};

/// `CliPermissionMode`: build, plan, edit, yolo or guarded.
pub type CliPermissionMode = CollaborationMode;

/// `CliTargetRequest`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliTargetRequest {
    /// `objective`.
    pub objective: String,
    /// `replaceExisting`.
    pub replace_existing: bool,
}

/// `CliResumeRequest`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliResumeRequest {
    /// `continueSession`.
    pub continue_session: bool,
    /// `resumeSessionId`.
    pub resume_session_id: Option<String>,
}

/// Takes the signals of one command out of its dependencies.
pub type TakeShutdownProcess = Arc<dyn Fn() -> Option<Box<dyn CliShutdownProcess>> + Send + Sync>;

/// `RunDependencies` (see the module text).
#[derive(Clone, Default)]
pub struct RunDependencies {
    /// `cwd()`: the working directory; the process's when absent.
    pub cwd: Option<String>,
    /// `env`.
    pub env: CliEnv,
    /// `os.homedir()`.
    pub home: String,
    /// `process.argv`: the program and its entry.
    pub process_argv: Vec<String>,
    /// `userConfigPath`.
    pub user_config_path: Option<String>,
    /// `skipUserConfig`.
    pub skip_user_config: bool,
    /// `resolveLatestSession`.
    pub resolve_latest_session: Option<ResolveLatestSession>,
    /// `exitProcess`.
    pub exit_process: Option<ExitProcess>,
    /// `shutdownCleanupTimeoutMs`.
    pub shutdown_cleanup_timeout_ms: Option<i64>,
    /// `shutdownProcess`.
    pub shutdown_process: Option<TakeShutdownProcess>,
}

impl RunDependencies {
    /// `(deps.cwd ?? process.cwd)()`.
    pub fn working_directory(&self) -> String {
        self.cwd.clone().unwrap_or_else(|| {
            std::env::current_dir()
                .map(|dir| dir.display().to_string())
                .unwrap_or_else(|_| "/".to_string())
        })
    }
}

/// The arguments and streams of one run.
#[derive(Clone)]
pub struct CliContext {
    /// `argv`: the arguments after the program's name.
    pub argv: Vec<String>,
    /// `stdout.write`.
    pub stdout: HeadlessWrite,
    /// `stdout.isTTY`.
    pub stdout_is_tty: bool,
    /// `stderr.write`.
    pub stderr: HeadlessWrite,
}

fn shared(stream: Box<dyn OutputStream>) -> HeadlessWrite {
    let stream = Mutex::new(stream);
    Arc::new(move |text: &str| {
        let mut stream = stream
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A closed pipe is not a failure of the command.
        let _ = stream.write_all(text.as_bytes());
        let _ = stream.flush();
    })
}

impl From<RunContext> for CliContext {
    fn from(context: RunContext) -> CliContext {
        CliContext {
            argv: context.argv,
            stdout_is_tty: context.stdout.is_tty(),
            stdout: shared(context.stdout),
            stderr: shared(context.stderr),
        }
    }
}
