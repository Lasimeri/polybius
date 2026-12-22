//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/types.ts` (119 lines).
//!
//! As in `scheduler/types.rs`: `abortSignal?: AbortSignal` is `Option<CancelToken>`, a rejected
//! runner promise is a [`RuntimeError`], `now: () => Date` returns epoch milliseconds and the
//! `void | Promise<void>` callbacks are plain callbacks (`onChildSessionStarted` returns
//! `Result`, the runner awaits it). `ExpertWorkflowChildSessionStartedEvent` and
//! `ExpertWorkflowAgentRunResult` have the same fields as the scheduler's
//! `WorkflowGraphSchedulerChildSessionStartedEvent` / `WorkflowGraphSchedulerActivityResult`
//! (TypeScript passes one where the other is expected), so they are the same Rust types.

use std::sync::Arc;

use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::workflow::index::{
    ExpertWorkflowRunSnapshot, WorkflowDefinition, WorkflowRunStatus, WorkflowStorePort,
};
use zc_rt::CancelToken;

use crate::runtime::types::RuntimeError;
use crate::workflow::scheduler::types::{
    ChildSessionStartedSink, SessionEventSink, WorkflowEventSink,
    WorkflowGraphSchedulerActivityResult, WorkflowGraphSchedulerChildSessionStartedEvent,
};

#[derive(Clone)]
pub struct ExpertWorkflowAgentRunInput {
    pub abort_signal: Option<CancelToken>,
    pub activity_id: String,
    pub cwd: String,
    pub on_child_session_started: Option<ChildSessionStartedSink>,
    pub on_event: Option<SessionEventSink>,
    pub parent_session_id: Option<String>,
    pub phase: String,
    pub prompt: String,
    pub run_id: String,
    pub task: String,
    pub trace_context: Option<TraceContext>,
    pub workflow_kind: Option<String>,
}

pub type ExpertWorkflowChildSessionStartedEvent = WorkflowGraphSchedulerChildSessionStartedEvent;

pub type ExpertWorkflowAgentRunResult = WorkflowGraphSchedulerActivityResult;

pub trait ExpertWorkflowAgentRunner: Send + Sync {
    fn run(
        &self,
        input: ExpertWorkflowAgentRunInput,
    ) -> Result<ExpertWorkflowAgentRunResult, RuntimeError>;
}

#[derive(Clone)]
pub struct ExpertWorkflowRuntimeDeps {
    pub agent_runner: Arc<dyn ExpertWorkflowAgentRunner>,
    pub create_activity_id: Option<Arc<dyn Fn() -> String + Send + Sync>>,
    pub create_run_id: Option<Arc<dyn Fn() -> String + Send + Sync>>,
    pub definition: Option<WorkflowDefinition>,
    /// `now().getTime()`.
    pub now: Option<Arc<dyn Fn() -> i64 + Send + Sync>>,
    pub on_workflow_event: Option<WorkflowEventSink>,
    pub store: Arc<dyn WorkflowStorePort>,
}

#[derive(Clone, Default)]
pub struct ExpertWorkflowRunOptions {
    pub abort_signal: Option<CancelToken>,
    pub cwd: String,
    pub definition_id: Option<String>,
    pub on_event: Option<SessionEventSink>,
    pub session_id: Option<String>,
    pub task: String,
    pub trace_context: Option<TraceContext>,
    pub workflow_kind: Option<String>,
}

#[derive(Clone, Default)]
pub struct ExpertWorkflowLookupOptions {
    pub abort_signal: Option<CancelToken>,
    pub cwd: String,
    pub definition_id: Option<String>,
    pub run_id: Option<String>,
    pub workflow_kind: Option<String>,
}

/// `ExpertWorkflowRetryOptions extends ExpertWorkflowLookupOptions`.
#[derive(Clone, Default)]
pub struct ExpertWorkflowRetryOptions {
    pub lookup: ExpertWorkflowLookupOptions,
    pub activity_id: Option<String>,
    pub node_id: Option<String>,
    pub on_event: Option<SessionEventSink>,
    pub phase: Option<String>,
    pub trace_context: Option<TraceContext>,
}

#[derive(Clone, Default)]
pub struct ExpertWorkflowListOptions {
    pub abort_signal: Option<CancelToken>,
    pub cwd: String,
    pub definition_id: Option<String>,
    pub limit: Option<i64>,
    pub workflow_kind: Option<String>,
}

#[derive(Clone, Default)]
pub struct ExpertWorkflowEventsOptions {
    pub abort_signal: Option<CancelToken>,
    pub limit: Option<i64>,
    pub run_id: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExpertWorkflowCommandResult {
    pub report_path: Option<String>,
    pub response: String,
    pub run_id: Option<String>,
    pub snapshot: Option<ExpertWorkflowRunSnapshot>,
    pub status: Option<WorkflowRunStatus>,
    pub trace_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExpertPhaseRunResult {
    pub response: String,
    pub snapshot: ExpertWorkflowRunSnapshot,
}

pub type WorkflowAgentRunInput = ExpertWorkflowAgentRunInput;
pub type WorkflowAgentRunResult = ExpertWorkflowAgentRunResult;
pub use ExpertWorkflowAgentRunner as WorkflowAgentRunner;
pub type WorkflowRuntimeDeps = ExpertWorkflowRuntimeDeps;
pub type WorkflowRunOptions = ExpertWorkflowRunOptions;
pub type WorkflowLookupOptions = ExpertWorkflowLookupOptions;
pub type WorkflowRetryOptions = ExpertWorkflowRetryOptions;
pub type WorkflowListOptions = ExpertWorkflowListOptions;
pub type WorkflowEventsOptions = ExpertWorkflowEventsOptions;
pub type WorkflowCommandResult = ExpertWorkflowCommandResult;
