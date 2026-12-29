//! Port of `packages/services/src/project/contract.ts` (60 lines): the service that owns the
//! projects of the current host.
//!
//! Names added for types the original writes in place: [`ReadProjectDirectoryOptions`],
//! [`ProjectDirectoryListing`], [`ReadProjectsOptions`], [`ReadProjectTreeOptions`],
//! [`PrepareSessionOptions`]. [`ReadProjectTreeOptions`] is not the `ReadTreeOptions` of the
//! project storage, which can also leave the tasks out: this service does not offer that.
//! [`IProjectService::move_task`] takes the [`MoveTaskInput`] of the project storage and the host
//! beside it.
//!
//! No Debug: the four types of options, for the id of a host can be made of its address.
//!
//! The channel and the constant that is handed on are proven by the `descriptor` and `reexport`
//! rows of lanes/t26/project_contracts_probe.out (node 26.15.0; 24.14.0, which the original pins,
//! is not measured). The rest is types only, proven by the files that use them.

use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::protocol::FileEntry;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};
use crate::project_storage::contract::MoveTaskInput;
pub use crate::project_storage::contract::{
    LEGACY_SINGLE_ROOT_PROJECT_PREFIX, ProjectDirectories, ProjectRoot, ProjectTask,
    ProjectTaskRef, ProjectTree, SaveProjectInput, VirtualProject,
};

/// What [`IProjectService::read_directory`] is asked for.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ReadProjectDirectoryOptions {
    pub host_id: Option<String>,
    pub path: Option<String>,
    pub include_hidden: Option<bool>,
}

/// A directory and what lies in it.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectDirectoryListing {
    pub path: String,
    pub entries: Vec<FileEntry>,
}

/// What [`IProjectService::read_projects`] includes.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ReadProjectsOptions {
    pub include_deleted: Option<bool>,
    pub host_id: Option<String>,
}

/// What [`IProjectService::read_tree`] includes.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ReadProjectTreeOptions {
    pub include_deleted: Option<bool>,
    pub include_deleted_tasks: Option<bool>,
    pub host_id: Option<String>,
}

/// What [`IProjectService::prepare_session`] is given.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PrepareSessionOptions {
    pub project_id: Option<String>,
    pub host_id: Option<String>,
    pub draft_id: Option<String>,
    pub reuse_draft: Option<bool>,
}

/// The authority over the projects of the current host. A remote host is reached through the
/// service of its own attachment.
pub trait IProjectService: Send + Sync {
    /// For choosing a directory: asks only the file service of the host that owns the project. It
    /// opens no workspace and starts no agent.
    fn read_directory(
        &self,
        options: &ReadProjectDirectoryOptions,
    ) -> Result<ProjectDirectoryListing, SharedError>;

    /// The projects for the settings and for a choice. The host that owns a project finds out the
    /// state of its primary directory; no task is loaded.
    fn read_projects(
        &self,
        options: &ReadProjectsOptions,
    ) -> Result<Vec<VirtualProject>, SharedError>;

    /// A view for reading, made of the database and the state of the primary directories. A query
    /// starts no agent and no automatic archive.
    fn read_tree(&self, options: &ReadProjectTreeOptions) -> Result<ProjectTree, SharedError>;

    /// Checks that the directories exist before it commits. A change of the roots leaves the
    /// working directory of an existing task alone. Bringing a project back needs its id.
    fn save_project(&self, input: SaveProjectInput) -> Result<VirtualProject, SharedError>;

    /// Marks the container as deleted, once or more often alike; the tasks keep their project and
    /// the project keeps its roots.
    fn delete_project(&self, id: &str, host_id: Option<&str>) -> Result<(), SharedError>;

    /// Refuses a move to another host. A root that is missing is added, in one step with the move,
    /// only when the input asks for it.
    fn move_task(&self, input: MoveTaskInput, host_id: Option<&str>) -> Result<(), SharedError>;

    fn reorder_projects(&self, ids: &[String], host_id: Option<&str>) -> Result<(), SharedError>;

    /// Fixes the working directory of a task that is created now and checks the primary directory
    /// again. A configured directory that is gone is refused; only an empty project or a task
    /// without one gets the default directory made.
    fn prepare_session(
        &self,
        options: &PrepareSessionOptions,
    ) -> Result<ProjectDirectories, SharedError>;

    /// A task that is missing has no further directories; a project that is missing or an error of
    /// the database is refused. A deleted project still brings back its old tasks.
    fn resolve_session_directories(
        &self,
        task: &ProjectTaskRef,
        host_id: Option<&str>,
    ) -> Result<ProjectDirectories, SharedError>;
}

pub const I_PROJECT_SERVICE: ServiceDescriptor<dyn IProjectService> =
    create_service_descriptor(ServiceChannels::Project.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{I_PROJECT_SERVICE, LEGACY_SINGLE_ROOT_PROJECT_PREFIX};

    const RECORD: &str = include_str!("../../../../lanes/t26/project_contracts_probe.out");

    fn row(kind: &str) -> Value {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["kind"] == kind && row["file"] == "project/contract.ts")
            .expect("the record holds the row")
    }

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        assert_eq!(
            row("descriptor")["descriptor"]["channelName"],
            I_PROJECT_SERVICE.channel_name
        );
    }

    #[test]
    fn the_prefix_of_a_legacy_project_is_handed_on() {
        assert_eq!(row("reexport")["value"], LEGACY_SINGLE_ROOT_PROJECT_PREFIX);
    }
}
