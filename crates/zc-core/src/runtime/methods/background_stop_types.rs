//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/background-stop-types.ts` (64 lines):
//! the shared types of the background stop dispatch (methods/background.rs and the per-type stop
//! branches such as methods/background_stop_dynamic_workflow.rs).
//!
//! Mapping: the union `BackgroundTaskInfoStatus | RuntimeTaskSnapshot["status"]` is the enum
//! [`RuntimeBackgroundStopStatus`] with the nine literals of both; the result union is an enum
//! whose variants carry `ok: true` / `ok: false`. `RuntimeBackgroundStopInitiator` is the
//! registry's `RuntimeTaskStopInitiator` (the same two literals; the registry entry stores it).

use zc_contracts::interfaces::session_port::{BackgroundTaskInfo, BackgroundTaskInfoStatus};
use zc_contracts::interfaces::subagent_port::SubagentTaskStatus;
use zc_contracts::tracing::tracer::TraceContext;

use crate::runtime_task::registry::{
    RuntimeTaskSnapshot, RuntimeTaskStopInitiator, RuntimeTaskType,
};

/// `RuntimeBackgroundStopFailureReason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeBackgroundStopFailureReason {
    /// `"background_task_cancel_not_supported"`
    BackgroundTaskCancelNotSupported,
    /// `"background_task_not_found"`
    BackgroundTaskNotFound,
    /// `"background_task_not_running"`
    BackgroundTaskNotRunning,
}

impl RuntimeBackgroundStopFailureReason {
    /// The literal.
    pub fn as_str(self) -> &'static str {
        match self {
            RuntimeBackgroundStopFailureReason::BackgroundTaskCancelNotSupported => {
                "background_task_cancel_not_supported"
            }
            RuntimeBackgroundStopFailureReason::BackgroundTaskNotFound => {
                "background_task_not_found"
            }
            RuntimeBackgroundStopFailureReason::BackgroundTaskNotRunning => {
                "background_task_not_running"
            }
        }
    }
}

/// `RuntimeBackgroundStopStatus = BackgroundTaskInfoStatus | RuntimeTaskSnapshot["status"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeBackgroundStopStatus {
    /// `"running"`
    Running,
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"timed_out"`
    TimedOut,
    /// `"cancelled"`
    Cancelled,
    /// `"spawn_error"`
    SpawnError,
    /// `"lost"`
    Lost,
    /// `"killed"`
    Killed,
    /// `"stopped"`
    Stopped,
}

impl From<BackgroundTaskInfoStatus> for RuntimeBackgroundStopStatus {
    fn from(status: BackgroundTaskInfoStatus) -> Self {
        match status {
            BackgroundTaskInfoStatus::Running => RuntimeBackgroundStopStatus::Running,
            BackgroundTaskInfoStatus::Completed => RuntimeBackgroundStopStatus::Completed,
            BackgroundTaskInfoStatus::Failed => RuntimeBackgroundStopStatus::Failed,
            BackgroundTaskInfoStatus::TimedOut => RuntimeBackgroundStopStatus::TimedOut,
            BackgroundTaskInfoStatus::Cancelled => RuntimeBackgroundStopStatus::Cancelled,
            BackgroundTaskInfoStatus::SpawnError => RuntimeBackgroundStopStatus::SpawnError,
            BackgroundTaskInfoStatus::Lost => RuntimeBackgroundStopStatus::Lost,
        }
    }
}

impl From<SubagentTaskStatus> for RuntimeBackgroundStopStatus {
    fn from(status: SubagentTaskStatus) -> Self {
        match status {
            SubagentTaskStatus::Running => RuntimeBackgroundStopStatus::Running,
            SubagentTaskStatus::Completed => RuntimeBackgroundStopStatus::Completed,
            SubagentTaskStatus::Failed => RuntimeBackgroundStopStatus::Failed,
            SubagentTaskStatus::Cancelled => RuntimeBackgroundStopStatus::Cancelled,
            SubagentTaskStatus::Killed => RuntimeBackgroundStopStatus::Killed,
            SubagentTaskStatus::Stopped => RuntimeBackgroundStopStatus::Stopped,
            SubagentTaskStatus::Lost => RuntimeBackgroundStopStatus::Lost,
        }
    }
}

/// `RuntimeBackgroundStopResult`: the `ok: true` and the `ok: false` shape.
#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeBackgroundStopResult {
    /// `ok: true`.
    Ok {
        /// `alreadyTerminal?`.
        already_terminal: Option<bool>,
        /// `command?`.
        command: Option<String>,
        /// `status`.
        status: RuntimeBackgroundStopStatus,
        /// `taskId`.
        task_id: String,
        /// `type`.
        type_: RuntimeTaskType,
    },
    /// `ok: false`.
    Failed {
        /// `reason`.
        reason: RuntimeBackgroundStopFailureReason,
        /// `status?`.
        status: Option<RuntimeBackgroundStopStatus>,
        /// `taskId`.
        task_id: String,
        /// `type?`.
        type_: Option<RuntimeTaskType>,
    },
}

impl RuntimeBackgroundStopResult {
    /// `result.ok`.
    pub fn ok(&self) -> bool {
        matches!(self, RuntimeBackgroundStopResult::Ok { .. })
    }
}

/// `RuntimeBackgroundStopInitiator = "user" | "model"`: the GUI / background panel coming in
/// through `runtime.cancelBackgroundTask` is `"user"`, the model's `TaskStop` is `"model"`;
/// system paths such as the runtime cleanup leave it out. The dwf branch records it on the
/// registry entry, and the terminal notification tells the model from it "this was the user's
/// decision, do not resume on your own".
pub type RuntimeBackgroundStopInitiator = RuntimeTaskStopInitiator;

/// `RuntimeBackgroundStopOptions`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RuntimeBackgroundStopOptions {
    /// `initiator?`.
    pub initiator: Option<RuntimeBackgroundStopInitiator>,
    /// `strict?`.
    pub strict: Option<bool>,
    /// `traceContext?`.
    pub trace_context: Option<TraceContext>,
}

/// `RuntimeBackgroundStopTarget`.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeBackgroundStopTarget {
    /// `currentStatus`.
    pub current_status: Option<RuntimeBackgroundStopStatus>,
    /// `existing`.
    pub existing: Option<BackgroundTaskInfo>,
    /// `registryTask`.
    pub registry_task: Option<RuntimeTaskSnapshot>,
    /// `taskId`.
    pub task_id: String,
    /// `taskType`.
    pub task_type: Option<RuntimeTaskType>,
}

/// A stop target whose task type is known; the branch modules accept only this shape.
#[derive(Debug, Clone, PartialEq)]
pub struct TypedRuntimeBackgroundStopTarget {
    /// The target (its `task_type` is `Some`, equal to [`Self::task_type`]).
    pub target: RuntimeBackgroundStopTarget,
    /// `taskType`.
    pub task_type: RuntimeTaskType,
}

impl std::ops::Deref for TypedRuntimeBackgroundStopTarget {
    type Target = RuntimeBackgroundStopTarget;

    fn deref(&self) -> &RuntimeBackgroundStopTarget {
        &self.target
    }
}
