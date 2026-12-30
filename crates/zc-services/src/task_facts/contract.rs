//! Port of `packages/services/src/task-facts/contract.ts` (65 lines).
//!
//! The ports between the facts of a task, which the command line owns, and the index that the host
//! derives from them.
//!
//! [`TaskFactMutation`], [`CliTaskFacts`], [`TaskFactChange`] and [`TaskReconciliationRow`] have no
//! Debug, because the title of a task is cut from the first prompt of its conversation.
//!
//! Differences:
//! - The methods block and answer a `Result`, where the original's answer a promise that can be
//!   rejected.
//! - `removeSubagentIndexRow` answers an unknown value in the original; here it answers nothing.
//! - What waits on the agent's process takes a cancel token, which the original has not: both
//!   methods of [`TaskFactSource`], `list_sessions` of [`SubagentIndexAgentService`], and
//!   `refresh`, `mutate` and `reconcile` of [`TaskFactsContract`]. `ingest`, `removed`, the store
//!   and the index of tasks take none.
//!
//! Types only, proven by the files that use them.

use std::collections::HashSet;
use std::sync::Arc;

use zc_rt::CancelToken;
use zc_shared::errors::SharedError;
use zc_shared::zcode_protocol_v4::sessions_index::{SessionSummary, SessionsIndexReconcileResult};
use zc_shared::zcode_task_types::ZCodeWorkspaceTaskListChangedReason;
use zc_shared::zcode_task_types_core::ZCodeTaskMeta;

/// The workspace that tasks belong to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskWorkspace {
    /// Its path.
    pub workspace_path: String,
    /// Its identity.
    pub workspace_identity: Option<String>,
}

/// One task of a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskFactTarget {
    /// The workspace.
    pub workspace: TaskWorkspace,
    /// The task.
    pub task_id: String,
}

/// A change that is asked of the command line.
#[derive(Clone, PartialEq, Eq)]
pub enum TaskFactMutation {
    /// Gives the task a title.
    Rename {
        /// The title.
        title: String,
    },
    /// Deletes the task.
    Delete,
}

/// How the last turn of a task ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliTaskOutcome {
    /// `"completed"`
    Completed,
    /// `"interrupted"`
    Interrupted,
    /// `"error"`
    Error,
}

/// What the command line knows of a task.
#[derive(Clone)]
pub struct CliTaskFacts {
    /// The task.
    pub meta: ZCodeTaskMeta,
    /// Where its title comes from.
    pub title_source: Option<String>,
    /// How its last turn ended.
    pub last_outcome: Option<CliTaskOutcome>,
    /// Whether it is deleted.
    pub deleted: Option<bool>,
}

/// A row of the index that a reconciliation looks at.
#[derive(Clone)]
pub struct TaskReconciliationRow {
    /// The task.
    pub meta: ZCodeTaskMeta,
    /// What the agent has not been told yet, as bits: 1 is a deletion, 2 a rename. The other bits
    /// are not this directory's.
    pub handoff_pending: u64,
}

/// Where the facts are stored. A storage port takes the facts of the command line alone; it derives
/// no fact of a session from the host's clock or from what the host sees running.
pub trait TaskFactStore: Send + Sync {
    /// Stores the facts and answers the task as it stands then.
    fn apply_cli_facts(&self, facts: &CliTaskFacts) -> Result<ZCodeTaskMeta, SharedError>;

    /// Stores that the command line has deleted the task.
    fn apply_cli_deletion(&self, target: &TaskFactTarget) -> Result<(), SharedError>;

    /// Marks a task that the command line does not know.
    fn mark_cli_orphan(&self, target: &TaskFactTarget) -> Result<(), SharedError>;

    /// The rows of a workspace to reconcile.
    fn list_reconciliation_rows(
        &self,
        target: &TaskWorkspace,
    ) -> Result<Vec<TaskReconciliationRow>, SharedError>;

    /// The task, when there is one.
    fn get_task_meta(&self, target: &TaskFactTarget) -> Result<Option<ZCodeTaskMeta>, SharedError>;
}

/// Where the facts come from.
pub trait TaskFactSource: Send + Sync {
    /// Asks for the state of these sessions.
    fn reconcile(
        &self,
        target: &TaskWorkspace,
        session_ids: &[String],
        cancel: &CancelToken,
    ) -> Result<SessionsIndexReconcileResult, SharedError>;

    /// Has a change made.
    fn execute(
        &self,
        target: &TaskFactTarget,
        intent: &TaskFactMutation,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;
}

/// A fact that changed.
#[derive(Clone)]
pub struct TaskFactChange {
    /// The task.
    pub target: TaskFactTarget,
    /// The task as it stands now.
    pub meta: Option<ZCodeTaskMeta>,
    /// Why the list of tasks changed.
    pub reason: ZCodeWorkspaceTaskListChangedReason,
}

/// The facts of the tasks, as the host uses them.
pub trait TaskFactsContract: Send + Sync {
    /// Takes in the summary of a session.
    fn ingest(
        &self,
        target: &TaskWorkspace,
        summary: &SessionSummary,
    ) -> Result<ZCodeTaskMeta, SharedError>;

    /// Takes in that a task was removed.
    fn removed(&self, target: &TaskFactTarget) -> Result<(), SharedError>;

    /// Asks for a task anew.
    fn refresh(
        &self,
        target: &TaskFactTarget,
        cancel: &CancelToken,
    ) -> Result<Option<ZCodeTaskMeta>, SharedError>;

    /// Changes a task.
    fn mutate(
        &self,
        target: &TaskFactTarget,
        intent: &TaskFactMutation,
        cancel: &CancelToken,
    ) -> Result<Option<ZCodeTaskMeta>, SharedError>;

    /// Brings the index in line with the sessions that are present, for as long as `still_current`
    /// says so.
    fn reconcile(
        &self,
        target: &TaskWorkspace,
        present_session_ids: &HashSet<String>,
        still_current: &(dyn Fn() -> bool + Send + Sync),
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;
}

/// Whether a question may start a runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentRuntimePolicy {
    /// `"existing-only"`: a runtime that runs already is asked, none is created.
    ExistingOnly,
}

/// The sessions that a repair asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentSessionQuery {
    /// The workspace.
    pub workspace: TaskWorkspace,
    /// The sessions.
    pub session_ids: Vec<String>,
    /// Whether a runtime may be started for it.
    pub runtime_policy: SubagentRuntimePolicy,
}

/// A session as the command line identifies it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentSessionIdentity {
    /// The session.
    pub session_id: String,
    /// Its kind.
    pub session_kind: Option<String>,
    /// Its workspace.
    pub workspace: TaskWorkspace,
}

/// What a repair needs of the agent service.
pub trait SubagentIndexAgentService: Send + Sync {
    /// The sessions asked for.
    fn list_sessions(
        &self,
        query: &SubagentSessionQuery,
        cancel: &CancelToken,
    ) -> Result<Vec<SubagentSessionIdentity>, SharedError>;
}

/// What a repair needs of the index of tasks.
pub trait SubagentTaskIndexRepo: Send + Sync {
    /// The ids of the tasks of a workspace.
    fn list_task_ids(&self, target: &TaskWorkspace) -> Result<Vec<String>, SharedError>;

    /// Removes the row of a subagent.
    fn remove_subagent_index_row(&self, target: &TaskFactTarget) -> Result<(), SharedError>;
}

/// A cold recovery clears the derived index of the subagents by the command line's identity alone;
/// it creates no runtime and rewrites no text of a session.
pub struct SubagentIndexRepair {
    /// The workspace.
    pub target: TaskWorkspace,
    /// The sessions that are visible.
    pub visible_session_ids: HashSet<String>,
    /// The agent service.
    pub agent_service: Arc<dyn SubagentIndexAgentService>,
    /// The index of tasks.
    pub task_index_repo: Arc<dyn SubagentTaskIndexRepo>,
    /// Whether the repair is still wanted.
    pub is_current: Box<dyn Fn() -> bool + Send + Sync>,
    /// Called when a row was removed.
    pub on_removed: Box<dyn Fn() + Send + Sync>,
}
