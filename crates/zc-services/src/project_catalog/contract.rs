//! Port of `packages/services/src/project-catalog/contract.ts` (14 lines): what the catalog of the
//! projects reads, and what it answers.
//!
//! Difference: the original picks one method of each service, `readProjects` of the projects and
//! `readDirectory` of the remote projects. The port takes the whole services, and the catalog calls
//! [`IProjectService::read_projects`] and [`IRemoteProjectService::read_directory`] alone. Nothing
//! stops a caller from calling another method.
//!
//! No Debug: [`ProjectCatalogPort`], which holds services, and [`ProjectCatalogSnapshot`], for
//! [`RemoteProjectDirectory`] has none.
//!
//! Types only, proven by the files that use them.

use std::sync::Arc;

use crate::project::contract::IProjectService;
pub use crate::project::contract::VirtualProject;
use crate::remote_projects::contract::IRemoteProjectService;
pub use crate::remote_projects::contract::RemoteProjectDirectory;

/// The services that the catalog reads.
#[derive(Clone)]
pub struct ProjectCatalogPort {
    /// Asked for `read_projects` alone.
    pub project_service: Arc<dyn IProjectService>,
    /// Asked for `read_directory` alone. None where there is no service of remote projects.
    pub remote_project_service: Option<Arc<dyn IRemoteProjectService>>,
}

/// The projects of the current host and the directory of the remote ones, read together.
#[derive(Clone, PartialEq)]
pub struct ProjectCatalogSnapshot {
    pub projects: Vec<VirtualProject>,
    pub directory: RemoteProjectDirectory,
}
