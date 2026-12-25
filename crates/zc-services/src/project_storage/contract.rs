//! Port of `packages/services/src/project-storage/contract.ts` (112 lines).
//!
//! The port of the project storage: the versioned migration of the host's database, the project
//! repository over it, and the shapes both hand out.
//!
//! The database: the original's `DatabaseSync` parameter is `&dyn SqliteConnection` of
//! zc_shared::sqlite_migrations, the connection trait the port has over rusqlite. A repository
//! borrows its connection, so whoever holds the database holds it for as long as the repository is
//! used. What throws in the original returns a `Result`.
//!
//! Names added for types the original writes in place: [`ProjectMigrationSettings`],
//! [`DeletedProjectTask`], [`ReadTreeOptions`], [`MoveTaskInput`], [`ReserveCreatedTaskInput`],
//! [`PrimaryRootStatus`], [`ProjectMigrationWarn`].
//!
//! Proven by the `shape` rows of lanes/t26/group_one_probe.out, written by the original's own
//! repository (node 26.15.0; 24.14.0, which the original pins, is not measured): `VirtualProject`,
//! `ProjectDirectories`, `ProjectTaskRef` and `ProjectTree` are read and written again, equal. No
//! row holds `primaryRootStatus`, `legacySingleRoot` or `directoryMatchPath`: other files of the
//! package set them. The traits are proven by the files that implement them.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_shared::errors::SharedError;
use zc_shared::protocol::PersistedWorkspaceSessionEntry;
use zc_shared::source_server::contracts::{ConnectionProfile, SourceServerRecord};
use zc_shared::sqlite_migrations::contract::{MigrationResult, SqliteConnection};
use zc_shared::zcode_protocol::index::True;
use zc_shared::zcode_task_types_core::ZCodeTaskMeta;

/// Reports a problem that does not stop a migration: the message and its details.
pub type ProjectMigrationWarn = Arc<dyn Fn(&str, Option<&Map<String, Value>>) + Send + Sync>;

/// The four settings a migration reads (`Pick<AppSettings, ...>`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProjectMigrationSettings {
    /// The workspaces of the last session.
    pub last_workspace_session: Option<Vec<PersistedWorkspaceSessionEntry>>,
    /// The recently opened projects.
    pub recent_projects: Vec<String>,
    /// The known source servers.
    pub source_servers: Option<Vec<SourceServerRecord>>,
    /// The connection profiles.
    pub connection_profiles: Option<Vec<ConnectionProfile>>,
}

/// What a migration of the project tables is given.
#[derive(Clone, Default)]
pub struct ProjectMigrationContext {
    /// The trusted identity of the server that holds the database; neither a client's request nor
    /// an old canonical route changes it.
    pub host_id: Option<String>,
    /// Where backups may go, in the order of preference.
    pub backup_directories: Vec<String>,
    /// The settings that name projects of the time before the project tables.
    pub settings: Option<ProjectMigrationSettings>,
    /// The clock, in milliseconds since the epoch.
    pub now: Option<Arc<dyn Fn() -> i64 + Send + Sync>>,
    /// Receives problems that do not stop the migration.
    pub warn: Option<ProjectMigrationWarn>,
}

/// The port of the versioned migrations of the host's database; it neither reads nor changes the
/// CLI's `db.sqlite`.
pub trait ProjectStorageContract: Send + Sync {
    /// After the additive upgrade, takes over in the same transaction what an older version added,
    /// deleted or titled. Called at every start; a NULL that was handled is not computed again.
    fn migrate(
        &self,
        db: &dyn SqliteConnection,
        context: &ProjectMigrationContext,
    ) -> Result<MigrationResult, SharedError>;

    /// The repository over `db`.
    fn repository<'db>(
        &self,
        db: &'db dyn SqliteConnection,
        host_id: Option<&str>,
    ) -> Box<dyn ProjectRepositoryContract + 'db>;

    /// Records the identity of a task.
    fn admit_task_identity(
        &self,
        db: &dyn SqliteConnection,
        task: &ProjectTaskRef,
        host_id: Option<&str>,
    ) -> Result<(), SharedError>;
}

/// One root directory of a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRoot {
    /// The directory.
    pub root_path: String,
    /// Its place among the roots.
    pub position: i64,
    /// Whether it is the project's primary root.
    pub is_primary: bool,
}

/// What a host found out about a project's primary root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrimaryRootStatus {
    /// The directory is there.
    Available,
    /// The directory is not there.
    Missing,
    /// The host could not tell.
    Unavailable,
}

/// A project: a name over one or more root directories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualProject {
    /// A read-only projection the owning host probes asynchronously; it is written neither to the
    /// project database nor to the cache of remote entries. Older servers may omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_root_status: Option<PrimaryRootStatus>,
    /// Set on the read-only single-root projection of an older server; no project of this host's
    /// database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_single_root: Option<True>,
    /// The value directories are matched by, derived from an older single root by the rules of the
    /// owning host; not stored, and changes neither the root nor the project id nor a task's cwd.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory_match_path: Option<String>,
    /// The project id.
    pub id: String,
    /// The host that owns the project.
    pub host_id: String,
    /// The name.
    pub name: String,
    /// Whether the user set the name.
    pub name_overridden: bool,
    /// The root directories.
    pub roots: Vec<ProjectRoot>,
    /// The project's place in the list.
    pub position: i64,
    /// Whether the project is pinned.
    pub pinned: bool,
    /// Whether the project is deleted.
    pub deleted: bool,
    /// Created at, in milliseconds since the epoch.
    pub created_at: i64,
    /// Updated at, in milliseconds since the epoch.
    pub updated_at: i64,
}

/// Names a task by its workspace and id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskRef {
    /// The workspace path.
    pub workspace_path: String,
    /// The identity of a remote workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The task id.
    pub task_id: String,
}

/// A task with its place in the project tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTask {
    /// The task's own metadata.
    #[serde(flatten)]
    pub meta: ZCodeTaskMeta,
    /// The project the task belongs to; `null` for an unclassified task.
    pub project_id: Option<String>,
    /// The host that owns the task.
    pub host_id: String,
    /// Whether the task is pinned.
    pub pinned: bool,
    /// Whether the task is archived.
    pub archived: bool,
}

/// The fact that a task was deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletedProjectTask {
    /// The deleted task.
    #[serde(flatten)]
    pub task: ProjectTaskRef,
    /// The host that owned it.
    pub host_id: String,
}

/// The projects and tasks of a host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTree {
    /// Set on the read-only projection of an older server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_single_root: Option<True>,
    /// The projects.
    pub projects: Vec<VirtualProject>,
    /// The tasks.
    pub tasks: Vec<ProjectTask>,
    /// The deletions, only when they were asked for; that a task is missing while a host is offline
    /// does not stand in for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_tasks: Option<Vec<DeletedProjectTask>>,
}

/// The start of the id of a project projected from an older server's single root.
pub const LEGACY_SINGLE_ROOT_PROJECT_PREFIX: &str = "legacy-single-root:";

/// What is saved of a project; a project without an id is new.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveProjectInput {
    /// The project to change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The host that owns it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    /// The name the user gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The name when the user gave none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_name: Option<String>,
    /// The root directories.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<Vec<String>>,
    /// The primary one of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_root: Option<String>,
    /// Whether the project is pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// The deleted project to bring back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_project_id: Option<String>,
}

/// The directories a session of a task works in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDirectories {
    /// The workspace path.
    pub workspace_path: String,
    /// The attachment identity the remote side registered; the work still runs in
    /// `workspace_path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The further directories.
    pub additional_directories: Vec<String>,
    /// The project; `null` for an unclassified task.
    pub project_id: Option<String>,
}

/// Which tasks the automatic archive takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoArchiveInput {
    /// Tasks whose last activity is older are archived, in milliseconds since the epoch.
    pub cutoff: i64,
    /// Tasks in use, which stay.
    pub active_tasks: Vec<ProjectTaskRef>,
}

/// What [`ProjectRepositoryContract::read_tree`] includes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadTreeOptions {
    /// Deleted projects too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_deleted: Option<bool>,
    /// The facts of deleted tasks too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_deleted_tasks: Option<bool>,
    /// The tasks; `false` reads the projects alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_tasks: Option<bool>,
}

/// Moves a task into a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveTaskInput {
    /// The task.
    pub task: ProjectTaskRef,
    /// The project it goes to.
    pub project_id: String,
    /// Whether the task's directory becomes a root of the project when it is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add_missing_root: Option<bool>,
}

/// Reserves the place of a task that is about to be created.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReserveCreatedTaskInput {
    /// The task.
    pub task: ProjectTaskRef,
    /// The project; `null` for an unclassified task.
    pub project_id: Option<String>,
    /// The directories the host has fixed for the work: stored with the first reservation, not
    /// changed by a retry. Absent for an ordinary new task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_directories: Option<Vec<String>>,
}

/// The projects and the organisation of the tasks of one host.
pub trait ProjectRepositoryContract {
    /// Archives, in one transaction and by the CLI's time of last activity alone, every task that
    /// is neither pinned nor in `active_tasks`. Writes the organisation only, and covers
    /// unclassified directories.
    fn archive_inactive(
        &self,
        input: &AutoArchiveInput,
    ) -> Result<Vec<ProjectTaskRef>, SharedError>;

    /// Reads the tree; it can read the projects alone and takes part in a read snapshot the caller
    /// already holds.
    fn read_tree(&self, options: ReadTreeOptions) -> Result<ProjectTree, SharedError>;

    /// Creates, changes or restores a project.
    fn save_project(&self, input: &SaveProjectInput) -> Result<VirtualProject, SharedError>;

    /// Deletes a project.
    fn delete_project(&self, id: &str) -> Result<(), SharedError>;

    /// Gives an empty project its first root, inside the write transaction; a directory that a
    /// concurrent edit added comes first.
    fn initialize_project_root(&self, id: &str, path: &str) -> Result<VirtualProject, SharedError>;

    /// Moves a task into a project.
    fn move_task(&self, input: &MoveTaskInput) -> Result<(), SharedError>;

    /// Puts the projects into the order of `ids`.
    fn reorder_projects(&self, ids: &[String]) -> Result<(), SharedError>;

    /// The directories a session of `task` works in.
    fn resolve_session_directories(
        &self,
        task: &ProjectTaskRef,
    ) -> Result<ProjectDirectories, SharedError>;

    /// Reserves a task's place atomically before the CLI creates it. A reservation without a task
    /// stays out of the lists; a retry does not undo what the user has organised since.
    fn reserve_created_task(
        &self,
        input: &ReserveCreatedTaskInput,
    ) -> Result<ProjectDirectories, SharedError>;
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_one_probe.out");

    fn read_and_written<T: DeserializeOwned + Serialize>(value: &Value) -> Value {
        let read: T = serde_json::from_value(value.clone()).expect("the row has the type's shape");
        serde_json::to_value(read).expect("the type is written as JSON")
    }

    #[test]
    fn every_shape_the_original_wrote_is_read_and_written_again() {
        let mut seen = Vec::new();
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "shape" {
                continue;
            }
            let value = &row["value"];
            let kind = row["type"].as_str().expect("a shape row names its type");
            let written = match kind {
                "VirtualProject" => read_and_written::<VirtualProject>(value),
                "ProjectDirectories" => read_and_written::<ProjectDirectories>(value),
                "ProjectTaskRef[]" => read_and_written::<Vec<ProjectTaskRef>>(value),
                "ProjectTree" => read_and_written::<ProjectTree>(value),
                other => panic!("a shape without a type here: {other}"),
            };
            assert_eq!(&written, value, "{kind}");
            seen.push(kind.to_owned());
        }
        assert_eq!(seen.len(), 6, "{seen:?}");
    }
}
