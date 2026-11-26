//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-background-lifecycle.ts`: the
//! extra ability of an execution port to run a Bash command and hand it to the background.
//!
//! The original asks a port at run time whether it has the method; here a port that has it
//! implements this trait, and a caller that holds only a plain `ExecutionPort` has none.

use zc_contracts::interfaces::execution_port::{
    BackgroundExecutionStartResult, ExecutionPort, ExecutionRequest, ExecutionResult,
    ExecutionRunOptions,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_rt::CancelToken;

/// Why a command may go to the background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BashBackgroundLifecycleMode {
    /// The call asked for it.
    Explicit,
    /// It may be moved there when it overruns its time.
    AutoOnTimeout,
}

impl BashBackgroundLifecycleMode {
    /// The mode as the original names it.
    pub fn as_str(self) -> &'static str {
        match self {
            BashBackgroundLifecycleMode::Explicit => "explicit",
            BashBackgroundLifecycleMode::AutoOnTimeout => "auto_on_timeout",
        }
    }
}

/// How such a run ended.
#[derive(Debug, Clone, PartialEq)]
pub enum BashBackgroundLifecycleResult {
    /// It finished in the foreground.
    Foreground {
        /// Its result.
        result: Box<ExecutionResult>,
    },
    /// It runs on in the background.
    Backgrounded {
        /// The background task.
        task: BackgroundExecutionStartResult,
    },
}

/// An execution port that can hand a Bash command to the background.
pub trait BashBackgroundLifecycleExecutionPort: ExecutionPort {
    /// Runs the command under the given lifecycle.
    fn run_bash_with_background_lifecycle(
        &self,
        request: &ExecutionRequest,
        mode: BashBackgroundLifecycleMode,
        options: &ExecutionRunOptions,
        cancel: &CancelToken,
    ) -> Result<BashBackgroundLifecycleResult, PortError>;
}
