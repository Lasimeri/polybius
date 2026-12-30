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

use serde_json::Value;
use zc_adapters::plugins::marketplace::MarketplaceHost;
use zc_bootstrap::app::bundled_plugins::BundledPluginsHost;
use zc_bootstrap::plugins::ZCodePluginsHost;
use zc_contracts::interfaces::session_port::CollaborationMode;
use zc_shared_types::index::{InputStream, OutputStream, RunContext};

use crate::env::CliEnv;
use crate::headless_workflow::HeadlessWrite;
use crate::resume::ResolveLatestSession;
use crate::shutdown::{CliShutdownProcess, ExitProcess};

/// `CliPermissionMode`: build, plan, edit, yolo or guarded.
pub type CliPermissionMode = CollaborationMode;

/// `CliRuntimeMode`: a permission mode or auto. `CollaborationMode` holds auto too, so both names
/// stand for one type and the port does not refuse an override of auto.
pub type CliRuntimeMode = CollaborationMode;

/// `CliModeState`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CliModeState {
    /// `current`: the mode of the session.
    pub current: Option<CliRuntimeMode>,
    /// `override`: the mode the command line named.
    pub override_: Option<CliPermissionMode>,
}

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

    /// What the plugins, skills and custom commands take from this run.
    pub fn plugins_host(&self) -> ZCodePluginsHost {
        ZCodePluginsHost {
            marketplaces: MarketplaceHost {
                env: self.env.clone(),
                cwd: self.working_directory(),
                ..MarketplaceHost::of_process()
            },
            bundled: BundledPluginsHost::of_process(),
            home: self.home.clone(),
        }
    }
}

/// `text ? ... : ...` of an optional text: an empty one counts as none.
pub(crate) fn filled(text: &Option<String>) -> Option<&str> {
    text.as_deref().filter(|text| !text.is_empty())
}

/// A JSON object of the members that have a value, in their order.
pub(crate) fn json_object<const N: usize>(members: [(&str, Option<Value>); N]) -> Value {
    let members = members.into_iter();
    let members = members.filter_map(|(key, value)| Some((key.to_string(), value?)));
    Value::Object(members.collect())
}

/// `Error: <message>` on the standard error; the exit status.
pub(crate) fn report_error(ctx: &CliContext, message: &str) -> i32 {
    (ctx.stderr)(&format!("Error: {message}\n"));
    1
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
    /// `stdin`.
    pub stdin: Arc<Mutex<Box<dyn InputStream>>>,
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
            stdin: Arc::new(Mutex::new(context.stdin)),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{Cursor, Read};

    use super::*;

    /// A standard input with a fixed text.
    struct FixedInput {
        text: Cursor<Vec<u8>>,
        is_tty: bool,
    }

    impl Read for FixedInput {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.text.read(buffer)
        }
    }

    impl InputStream for FixedInput {
        fn is_tty(&self) -> bool {
            self.is_tty
        }
    }

    /// A context that keeps what is written to the standard output and the standard error. With a
    /// `terminal` text the input is a terminal that gives it and ends.
    pub(crate) fn recording_context(
        argv: Vec<String>,
        terminal: Option<&str>,
    ) -> (CliContext, impl Fn() -> [String; 2]) {
        let written = [(); 2].map(|()| Arc::new(Mutex::new(String::new())));
        let [stdout, stderr] = written.clone().map(|text| {
            let write: HeadlessWrite =
                Arc::new(move |more: &str| text.lock().unwrap().push_str(more));
            write
        });
        let input = FixedInput {
            text: Cursor::new(terminal.unwrap_or_default().as_bytes().to_vec()),
            is_tty: terminal.is_some(),
        };
        let context = CliContext {
            argv,
            stdout,
            stdout_is_tty: false,
            stderr,
            stdin: Arc::new(Mutex::new(Box::new(input))),
        };
        let read = move || written.each_ref().map(|text| text.lock().unwrap().clone());
        (context, read)
    }
}
