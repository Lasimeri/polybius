//! Port of `packages/services/src/task-groups/contract.ts` (50 lines): the service that keeps the
//! user's groups of tasks and the order of what stands in them and beside them.
//!
//! Names of the port for what the original writes in place: [`TaskGroupMember`],
//! [`TaskGroupOrder`], [`TaskGroupOrderKind`], [`GroupNodeAnchor`], [`GroupNodeSide`],
//! [`SaveTaskGroupInput`], [`AdmitTaskGroupInput`], [`TaskGroupPlacement`]. No answer of the
//! original is an object with one member.
//!
//! - [`GroupTaskFact`] holds the reference as its member `task`, where the original joins the two
//!   types: whoever puts a fact on a wire writes the members of the reference beside the others.
//! - Its `off_peak_task_id` is a plain id. No logic of that feature comes with it.
//! - A `source_group_id` or a `group_id` that is None is the original's null; neither can be absent
//!   there.
//! - The method `move` is `move_`, for `move` is a keyword.
//! - No method takes a cancel token: they ask the local database. Judged for `admit`, whose host
//!   checks that the tasks exist.
//!
//! No Debug: every type but the plain enums [`TaskGroupColor`], [`TaskGroupOrderKind`] and
//! [`GroupNodeSide`]. They hold titles, paths and the id of a host.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The types and the trait are types only, proven by
//! the files that use them; no type has a serde form, because none crosses a wire in one process.

use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskGroupColor {
    Gray,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
}

#[derive(Clone, PartialEq, Eq)]
pub struct TaskGroup {
    pub id: String,
    pub title: String,
    pub color: TaskGroupColor,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A task as a group names it: on which host, in which workspace, which one.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupTaskRef {
    pub host_id: String,
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub task_id: String,
}

/// What can be moved: a whole group or one task.
#[derive(Clone, PartialEq, Eq)]
pub enum GroupNode {
    Group { group_id: String },
    Task { task: GroupTaskRef },
}

/// The groups, who is in them, and the order of the view.
#[derive(Clone, PartialEq, Eq)]
pub struct TaskGroupStructure {
    pub groups: Vec<TaskGroup>,
    pub members: Vec<TaskGroupMember>,
    pub order: Vec<TaskGroupOrder>,
}

/// One task in a group.
#[derive(Clone, PartialEq, Eq)]
pub struct TaskGroupMember {
    pub group_id: String,
    pub workspace_key: String,
    pub task_id: String,
    /// A whole number that can be negative.
    pub sort_order: i64,
}

/// The place of one entry of the view.
#[derive(Clone, PartialEq, Eq)]
pub struct TaskGroupOrder {
    pub type_: TaskGroupOrderKind,
    pub key: String,
    /// A whole number that can be negative.
    pub sort_order: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskGroupOrderKind {
    Group,
    Task,
}

/// What [`ITaskGroupService::move_`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct MoveGroupNode {
    pub node: GroupNode,
    /// A source that does not fit says that another client has sorted already: what an old screen
    /// shows must not overwrite that.
    pub source_group_id: Option<String>,
    pub group_id: Option<String>,
    pub anchor: Option<GroupNodeAnchor>,
}

/// The entry beside which a node is put, and on which side of it.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupNodeAnchor {
    pub node: GroupNode,
    pub side: GroupNodeSide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupNodeSide {
    Before,
    After,
}

/// What is known of a task that a group can name.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupTaskFact {
    pub task: GroupTaskRef,
    pub cron_automation_id: Option<String>,
    pub off_peak_task_id: Option<String>,
    pub created_at: Option<i64>,
    pub archived: Option<bool>,
    pub deleted: Option<bool>,
}

/// What [`ITaskGroupService::save`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct SaveTaskGroupInput {
    pub id: Option<String>,
    pub title: Option<String>,
    pub color: Option<TaskGroupColor>,
}

/// What [`ITaskGroupService::admit`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct AdmitTaskGroupInput {
    pub tasks: Vec<GroupTaskRef>,
    pub placement: Option<TaskGroupPlacement>,
}

/// The group into which a task that was just created goes.
#[derive(Clone, PartialEq, Eq)]
pub struct TaskGroupPlacement {
    pub task: GroupTaskRef,
    pub group_id: Option<String>,
    pub creation_id: String,
}

pub trait ITaskGroupService: Send + Sync {
    fn read(&self) -> Result<TaskGroupStructure, SharedError>;

    fn save(&self, input: &SaveTaskGroupInput) -> Result<TaskGroup, SharedError>;

    fn ungroup(&self, id: &str) -> Result<(), SharedError>;

    fn move_(&self, input: &MoveGroupNode) -> Result<(), SharedError>;

    /// Registers tasks for the first time, after the host has checked that they exist and of which
    /// kind they are. Reading the structure writes nothing.
    fn admit(&self, input: &AdmitTaskGroupInput) -> Result<(), SharedError>;
}

pub const I_TASK_GROUP_SERVICE: ServiceDescriptor<dyn ITaskGroupService> =
    create_service_descriptor(ServiceChannels::TaskGroups.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_TASK_GROUP_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "task-groups/contract.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_TASK_GROUP_SERVICE.channel_name
        );
    }
}
