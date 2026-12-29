//! Port of `packages/services/src/source-server-workspace/sourceServerWorkspace.ts` (27 lines): the
//! contract of the service that finds a workspace of a source server and reports on the workspaces
//! that are moved to one.
//!
//! The file has no type of its own. The two counts are whole numbers.
//!
//! CANCEL TOKENS. The original has no signal here. `resolve_workspace` and
//! `retry_workspace_migration` take a token, for they can move a workspace (judged, the service is
//! not read). The two counts, the reports and `abandon_failed_workspace` take none: they read and
//! write what is kept on this computer (judged).
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_six_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured). The trait is a type only, proven by the files that
//! use it.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::source_server::contracts::{
    SourceServerMigrationPathAction, SourceServerMigrationReport,
    SourceServerResolveWorkspaceRequest, SourceServerResolveWorkspaceResult,
};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

pub trait ISourceServerWorkspaceService: Send + Sync {
    fn resolve_workspace(
        &self,
        request: &SourceServerResolveWorkspaceRequest,
        cancel: &CancelToken,
    ) -> Result<SourceServerResolveWorkspaceResult, SharedError>;

    fn get_failed_path_count(&self) -> Result<u64, SharedError>;

    fn get_abandoned_path_count(&self) -> Result<u64, SharedError>;

    fn list_migration_reports(&self) -> Result<SourceServerMigrationReport, SharedError>;

    fn abandon_failed_workspace(
        &self,
        request: &SourceServerMigrationPathAction,
    ) -> Result<SourceServerMigrationReport, SharedError>;

    fn retry_workspace_migration(
        &self,
        request: &SourceServerMigrationPathAction,
        cancel: &CancelToken,
    ) -> Result<SourceServerMigrationReport, SharedError>;
}

pub const I_SOURCE_SERVER_WORKSPACE_SERVICE: ServiceDescriptor<dyn ISourceServerWorkspaceService> =
    create_service_descriptor(ServiceChannels::SourceServerWorkspace.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_SOURCE_SERVER_WORKSPACE_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_six_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "source-server-workspace/sourceServerWorkspace.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_SOURCE_SERVER_WORKSPACE_SERVICE.channel_name
        );
    }
}
