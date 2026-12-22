//! Port of `apps/zcode-cli/packages/core/src/workflow/scheduler/types.ts` (161 lines).
//!
//! Ports are synchronous and take a [`CancelToken`], as `WorkflowStorePort` of `zc-contracts`
//! does; an absent `AbortSignal` is `None`. `now: () => Date` is milliseconds since the epoch
//! (`toISOString()` is `zc_json::date::to_iso`). A rejected runner promise is a
//! [`RuntimeError`] (the runtime's caught value); a rejected store promise is a [`PortError`].
//! `onEvent` / `onChildSessionStarted` / `onWorkflowEvent` return `void | Promise<void>` in the
//! original and are awaited; here they are plain callbacks. `WorkflowSchedulerNodePromise` is
//! the scheduler's concurrency handle (see its doc comment and `scheduler.rs`).

use std::sync::Arc;

use zc_contracts::events::session_events::SessionEvent;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::tracing::tracer::TraceContext;
use zc_contracts::workflow::index::{
    WorkflowEvent, WorkflowGraph, WorkflowGraphCollection, WorkflowGraphEdge, WorkflowGraphNode,
    WorkflowGraphPlannerResult, WorkflowGraphRecord, WorkflowRunSnapshot, WorkflowWrittenFile,
};
use zc_rt::CancelToken;

use crate::runtime::types::RuntimeError;

/// `onEvent?: (event: SessionEvent) => void | Promise<void>`.
pub type SessionEventSink = Arc<dyn Fn(&SessionEvent) + Send + Sync>;
/// `onChildSessionStarted?: (event) => void | Promise<void>`: the runner awaits it, so a
/// rejection is returned to the runner.
pub type ChildSessionStartedSink = Arc<
    dyn Fn(&WorkflowGraphSchedulerChildSessionStartedEvent) -> Result<(), RuntimeError>
        + Send
        + Sync,
>;
/// `onWorkflowEvent?: (event: WorkflowEvent) => void | Promise<void>`.
pub type WorkflowEventSink = Arc<dyn Fn(&WorkflowEvent) + Send + Sync>;

#[derive(Clone)]
pub struct WorkflowGraphSchedulerActivityInput {
    pub abort_signal: Option<CancelToken>,
    pub activity_id: String,
    pub cwd: String,
    pub node: WorkflowGraphNode,
    pub on_child_session_started: Option<ChildSessionStartedSink>,
    pub on_event: Option<SessionEventSink>,
    pub parent_session_id: Option<String>,
    pub phase: String,
    pub prompt: String,
    pub run_id: String,
    pub task: String,
    pub trace_context: Option<TraceContext>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorkflowGraphSchedulerActivityResult {
    pub model: Option<String>,
    pub response: String,
    pub session_id: String,
    pub trace_id: Option<String>,
    pub turn_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorkflowGraphSchedulerChildSessionStartedEvent {
    pub model: Option<String>,
    pub session_id: String,
    pub trace_id: Option<String>,
    pub turn_id: Option<String>,
}

pub trait WorkflowGraphSchedulerRunner: Send + Sync {
    fn run(
        &self,
        input: WorkflowGraphSchedulerActivityInput,
    ) -> Result<WorkflowGraphSchedulerActivityResult, RuntimeError>;
}

#[derive(Clone)]
pub struct WorkflowGraphSchedulerPlannerInput {
    pub abort_signal: Option<CancelToken>,
    pub activity_id: String,
    pub collection: WorkflowGraphCollection,
    pub cwd: String,
    pub graph: WorkflowGraph,
    pub on_child_session_started: Option<ChildSessionStartedSink>,
    pub on_event: Option<SessionEventSink>,
    pub parent_session_id: Option<String>,
    pub phase: String,
    pub prompt: String,
    pub run_id: String,
    pub snapshot: WorkflowRunSnapshot,
    pub task: String,
    pub trace_context: Option<TraceContext>,
}

/// `WorkflowGraphSchedulerPlannerRunResult extends WorkflowGraphPlannerResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowGraphSchedulerPlannerRunResult {
    /// The `WorkflowGraphPlannerResult` part.
    pub result: WorkflowGraphPlannerResult,
    pub model: Option<String>,
    pub response: String,
    pub session_id: String,
    pub trace_id: Option<String>,
    pub turn_id: Option<String>,
}

pub trait WorkflowGraphSchedulerPlannerRunner: Send + Sync {
    fn run(
        &self,
        input: WorkflowGraphSchedulerPlannerInput,
    ) -> Result<WorkflowGraphSchedulerPlannerRunResult, RuntimeError>;
}

/// `appendEvent(event, { signal })`.
pub type AppendEventFn =
    Arc<dyn Fn(&WorkflowEvent, Option<&CancelToken>) -> Result<(), PortError> + Send + Sync>;
/// `appendGraphRecord(runId, record, { signal })`.
pub type AppendGraphRecordFn = Arc<
    dyn Fn(&str, &WorkflowGraphRecord, Option<&CancelToken>) -> Result<(), PortError> + Send + Sync,
>;
/// `writeArtifact(runId, relativePath, content, { signal })`.
pub type WriteArtifactFn = Arc<
    dyn Fn(&str, &str, &str, Option<&CancelToken>) -> Result<WorkflowWrittenFile, PortError>
        + Send
        + Sync,
>;
/// `writeSnapshot(snapshot, { signal })`.
pub type WriteSnapshotFn =
    Arc<dyn Fn(&WorkflowRunSnapshot, Option<&CancelToken>) -> Result<(), PortError> + Send + Sync>;

#[derive(Clone)]
pub struct WorkflowGraphSchedulerDeps {
    pub append_event: AppendEventFn,
    pub append_graph_record: AppendGraphRecordFn,
    pub create_activity_id: Arc<dyn Fn() -> String + Send + Sync>,
    /// `now().getTime()`.
    pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
    pub on_workflow_event: Option<WorkflowEventSink>,
    pub planner_runner: Option<Arc<dyn WorkflowGraphSchedulerPlannerRunner>>,
    pub runner: Arc<dyn WorkflowGraphSchedulerRunner>,
    pub write_artifact: WriteArtifactFn,
    pub write_snapshot: WriteSnapshotFn,
}

/// The input of `buildPrompt`.
pub struct BuildPromptInput<'a> {
    pub node: &'a WorkflowGraphNode,
    pub phase: &'a str,
    pub snapshot: &'a WorkflowRunSnapshot,
}

pub type BuildPromptFn = Arc<dyn Fn(BuildPromptInput<'_>) -> String + Send + Sync>;

#[derive(Clone)]
pub struct WorkflowGraphSchedulerRunOptions {
    pub abort_signal: Option<CancelToken>,
    pub artifact_directory: Option<String>,
    pub build_prompt: Option<BuildPromptFn>,
    pub cwd: String,
    /// `Iterable<string>`: the ids in iteration order.
    pub executable_node_ids: Option<Vec<String>>,
    pub on_event: Option<SessionEventSink>,
    pub parent_session_id: Option<String>,
    pub phase: String,
    pub snapshot: WorkflowRunSnapshot,
    pub trace_context: Option<TraceContext>,
}

/// `"completed" | "deadlock" | "error_threshold"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowGraphSchedulerRunReason {
    Completed,
    Deadlock,
    ErrorThreshold,
}

impl WorkflowGraphSchedulerRunReason {
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowGraphSchedulerRunReason::Completed => "completed",
            WorkflowGraphSchedulerRunReason::Deadlock => "deadlock",
            WorkflowGraphSchedulerRunReason::ErrorThreshold => "error_threshold",
        }
    }
}

/// `"completed" | "paused"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowGraphSchedulerRunStatus {
    Completed,
    Paused,
}

impl WorkflowGraphSchedulerRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowGraphSchedulerRunStatus::Completed => "completed",
            WorkflowGraphSchedulerRunStatus::Paused => "paused",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkflowGraphSchedulerRunResult {
    pub reason: WorkflowGraphSchedulerRunReason,
    pub snapshot: WorkflowRunSnapshot,
    pub status: WorkflowGraphSchedulerRunStatus,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeRunStarted {
    pub snapshot: WorkflowRunSnapshot,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeRunOutcome {
    pub node_id: String,
    pub ok: bool,
    pub snapshot: WorkflowRunSnapshot,
}

/// What a node's runner thread posts into the scheduler's mailbox.
pub enum WorkflowSchedulerNodeMessage {
    /// The runner called `onChildSessionStarted`; its thread waits for the reply (the original
    /// awaits the callback).
    ChildSessionStarted {
        node_id: String,
        event: WorkflowGraphSchedulerChildSessionStartedEvent,
        reply: zc_rt::Sender<Result<(), RuntimeError>>,
    },
    /// `runner.run` returned or threw.
    Settled {
        node_id: String,
        result: Result<WorkflowGraphSchedulerActivityResult, RuntimeError>,
    },
}

/// `WorkflowSchedulerNodePromise = Promise<NodeRunOutcome> & { started: Promise<NodeRunStarted> }`.
///
/// `started` is settled when `run_workflow_node` returns (the start section runs on the
/// caller's thread). `runner.run` runs on a `zc_rt::registry` thread that posts
/// [`WorkflowSchedulerNodeMessage`]s; the rest of the promise (the session link and the
/// completion or failure section) runs on the scheduler's thread when it takes those messages,
/// in `child_session_started` and `settle` of `node_runner.rs`.
pub struct WorkflowSchedulerNodePromise {
    pub node_id: String,
    pub started: NodeRunStarted,
    pub(crate) activity_id: String,
    pub(crate) input_artifact_paths: Vec<String>,
    pub(crate) max_attempts: i64,
    pub(crate) node: WorkflowGraphNode,
    pub(crate) started_at: String,
    pub(crate) trace_context: Option<TraceContext>,
    pub(crate) thread: Option<zc_rt::registry::Handle<()>>,
}

pub trait WorkflowGraphSchedulerSnapshotAccess {
    fn get_snapshot(&self) -> WorkflowRunSnapshot;
    fn set_snapshot(&self, snapshot: WorkflowRunSnapshot) -> WorkflowRunSnapshot;
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppliedPlannerExpansion {
    pub added_edges: Vec<WorkflowGraphRecordEdge>,
    pub added_nodes: Vec<WorkflowGraphNode>,
    pub collection: SchedulerCollection,
    pub snapshot: WorkflowRunSnapshot,
}

pub type WorkflowGraphRecordEdge = WorkflowGraphEdge;

/// `WorkflowGraphCollection & { analyzedNodeIds, errorCount, exhausted, explorable, nodeIds,
/// plannerRuns, status }`: a collection whose seven optional fields are all set
/// (`normalizeCollection` of `graph.rs` gives one).
pub type SchedulerCollection = WorkflowGraphCollection;
