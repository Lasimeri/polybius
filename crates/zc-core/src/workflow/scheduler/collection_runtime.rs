//! Port of `apps/zcode-cli/packages/core/src/workflow/scheduler/collection-runtime.ts` (10 lines).

use std::sync::Arc;

use super::events::WorkflowSchedulerEventLog;
use super::types::{WorkflowGraphSchedulerPlannerRunner, WriteArtifactFn, WriteSnapshotFn};

#[derive(Clone)]
pub struct WorkflowCollectionPlannerRuntime {
    pub create_activity_id: Arc<dyn Fn() -> String + Send + Sync>,
    pub event_log: WorkflowSchedulerEventLog,
    pub planner_runner: Option<Arc<dyn WorkflowGraphSchedulerPlannerRunner>>,
    pub write_artifact: WriteArtifactFn,
    pub write_snapshot: WriteSnapshotFn,
}
