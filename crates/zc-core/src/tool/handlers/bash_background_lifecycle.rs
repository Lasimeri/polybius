//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-background-lifecycle.ts`: the
//! extra ability of an execution port to run a Bash command and hand it to the background.
//!
//! The original asks a port at run time whether it has the method; here a port that has it
//! implements this trait, and a caller that holds only a plain `ExecutionPort` has none.
//!
//! SEAM (not in the original file): [`RuntimeTaskPorts`] and [`runtime_task_ports`]. The
//! original hands TaskOutput the runtime task registry as `context.runtimeTaskRegistry`,
//! TaskStop the background control as `context.backgroundTaskControlPort`, and the executor
//! its background tracking. `ToolExecutionContext` (another lane's file) has no such fields yet
//! (lanes/t2/REQUESTS.md R12), so the port that runs a session's Bash commands carries them and
//! the handlers read them from the context's lifecycle port.

use std::sync::Arc;

use zc_contracts::interfaces::execution_port::{
    BackgroundExecutionStartResult, ExecutionPort, ExecutionRequest, ExecutionResult,
    ExecutionRunOptions,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_rt::CancelToken;

use super::task_stop::BackgroundTaskControlPort;
use crate::runtime_task::registry::RuntimeTaskRegistry;
use crate::tool::executor::background_tasks::BackgroundTaskTracker;
use crate::tool::types::ToolExecutionContext;

/// The runtime's background-task services for the tools of one session (see the module text).
#[derive(Clone)]
pub struct RuntimeTaskPorts {
    /// `runtimeTaskRegistry`.
    pub registry: Arc<dyn RuntimeTaskRegistry>,
    /// `backgroundTaskControlPort`.
    pub background_task_control: Option<Arc<dyn BackgroundTaskControlPort>>,
    /// The executor's background tracking.
    pub tracker: Option<Arc<BackgroundTaskTracker>>,
}

/// The runtime task services of the call's session, through its lifecycle port.
pub fn runtime_task_ports(context: &ToolExecutionContext) -> Option<RuntimeTaskPorts> {
    context
        .bash_background_lifecycle
        .as_ref()
        .and_then(|port| port.runtime_task_ports())
}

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

    /// The runtime task services of the session this port serves (none by default).
    fn runtime_task_ports(&self) -> Option<RuntimeTaskPorts> {
        None
    }
}
