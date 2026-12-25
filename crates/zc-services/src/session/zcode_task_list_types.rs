//! Port of `packages/services/src/session/zcodeTaskListTypes.ts` (123 lines).
//!
//! The types of the task lists: a query and its result, the groups of tasks, and the grouped view.
//!
//! Types only, proven by the files that use them; in one process none of them crosses a wire, and
//! the database holds them as columns.
//!
//! Differences:
//! - [`ZCodeTaskListItem`] is the original's `ZCodeTaskMeta & {..}`: the task stands in the field
//!   `meta`.
//! - The nameless element of `ZCodeGroupedTaskViewOrderInput.groups` is
//!   [`ZCodeGroupedTaskViewGroupOrder`].
//! - Times and sort orders are `i64`, as their columns are INTEGER (tasksDatabase/schema-v1.ts,
//!   lines 49 and 60).

use zc_shared::workspace_purpose::WorkspacePurpose;
use zc_shared::zcode_task_types_core::ZCodeTaskMeta;

/// Which list is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeTaskListKind {
    Pinned,
    Archived,
    Timeline,
    Active,
}

/// The time a list is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeTaskListSortBy {
    Created,
    Updated,
}

/// A workspace whose tasks are wanted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeTaskListWorkspaceScope {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub workspace_purpose: Option<WorkspacePurpose>,
}

/// A question for a list of tasks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeTaskListQuery {
    pub kind: ZCodeTaskListKind,
    pub workspace_scopes: Vec<ZCodeTaskListWorkspaceScope>,
    pub sort_by: ZCodeTaskListSortBy,
    pub search: Option<String>,
    pub limit: Option<u64>,
}

/// A task in a list, with the places where the search text was found.
#[derive(Debug, Clone, PartialEq)]
pub struct ZCodeTaskListItem {
    pub meta: ZCodeTaskMeta,
    pub search_snippet: Option<String>,
    pub search_snippets: Option<Vec<String>>,
}

/// The answer to a [`ZCodeTaskListQuery`].
#[derive(Debug, Clone, PartialEq)]
pub struct ZCodeTaskListResult {
    pub items: Vec<ZCodeTaskListItem>,
    pub total: u64,
    pub has_more: bool,
}

/// The colour of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZCodeTaskGroupColor {
    Gray,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
}

/// A group of tasks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeTaskGroup {
    pub id: String,
    pub title: String,
    pub color: ZCodeTaskGroupColor,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A task by its workspace and its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeGroupedTaskRef {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub task_id: String,
}

/// A node at the top of the grouped view, by reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZCodeGroupedTaskViewTopLevelNodeRef {
    Group { group_id: String },
    Task { task: ZCodeGroupedTaskRef },
}

/// A node at the top of the grouped view, with its content.
#[derive(Debug, Clone, PartialEq)]
pub enum ZCodeGroupedTaskViewNode {
    Group {
        group: ZCodeTaskGroup,
        tasks: Vec<ZCodeTaskListItem>,
        sort_order: Option<i64>,
    },
    Task {
        task: Box<ZCodeTaskListItem>,
        sort_order: Option<i64>,
    },
}

/// The grouped view.
#[derive(Debug, Clone, PartialEq)]
pub struct ZCodeGroupedTaskView {
    pub nodes: Vec<ZCodeGroupedTaskViewNode>,
}

/// A question for the grouped view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeGroupedTaskViewQuery {
    pub workspace_scopes: Vec<ZCodeTaskListWorkspaceScope>,
    pub include_all_workspaces: Option<bool>,
}

// The raw structure of the grouped view, not joined with the table of tasks. The tasks of the
// view come from the sessions index, so the service gives the structure of the groups alone
// (task_groups, task_group_members, task_group_view_node_orders) and the client joins the two.

/// A member of a group, without the task's data, which the sessions index gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeGroupedTaskViewStructureMember {
    pub group_id: String,
    /// The workspace's key as the service sees it (its identity, else its path): what the join
    /// compares.
    pub workspace_key: String,
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub task_id: String,
    /// `None` until an order is stored (a new member); the client then puts the latest
    /// `added_at` first.
    pub sort_order: Option<i64>,
    pub added_at: i64,
}

/// The order of a node at the top (task_group_view_node_orders, its node_key taken apart).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZCodeGroupedTaskViewStructureTopOrder {
    Group {
        group_id: String,
        sort_order: i64,
    },
    Task {
        workspace_key: String,
        task_id: String,
        sort_order: i64,
    },
}

/// The structure of the grouped view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeGroupedTaskViewStructure {
    /// The groups that the asked workspaces may see (a workspace's own first group is seen in
    /// that workspace alone).
    pub groups: Vec<ZCodeTaskGroup>,
    /// All members, also those of groups that are not seen: the rule that keeps a member away
    /// from the top needs them all.
    pub members: Vec<ZCodeGroupedTaskViewStructureMember>,
    pub top_level_orders: Vec<ZCodeGroupedTaskViewStructureTopOrder>,
}

/// The order of the tasks in one group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeGroupedTaskViewGroupOrder {
    pub group_id: String,
    pub task_refs: Vec<ZCodeGroupedTaskRef>,
}

/// A new order of the grouped view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeGroupedTaskViewOrderInput {
    pub workspace_scopes: Vec<ZCodeTaskListWorkspaceScope>,
    pub top_level_nodes: Vec<ZCodeGroupedTaskViewTopLevelNodeRef>,
    pub groups: Vec<ZCodeGroupedTaskViewGroupOrder>,
}

/// The workspace whose events are wanted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZCodeWorkspaceEventSubscriptionParams {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
}
