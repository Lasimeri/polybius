//! Port of `packages/services/src/mcp-sync/mcpSync.ts` (47 lines): the contract of the service that
//! reads, writes and carries over the MCP servers of a user.
//!
//! A method whose input has one member takes that member: `list_remote_user_mcp_statuses` the
//! names, `export_mcp_servers` the ids. Names of the port for what the original writes in place:
//! [`ListWorkspaceMcpServerStatusesParams`], [`ImportMcpServersParams`].
//!
//! DIFFERENCE. The original's import has a member `overwrite?: false`, whose type allows only false
//! or nothing. It is left out here: an import through this contract never overwrites, and no caller
//! can ask for it.
//!
//! CANCEL TOKENS. The original has no signal here. Four methods take a token:
//! `list_workspace_mcp_server_statuses` (the original's comment: the check runs in the agent's
//! process), `list_remote_user_mcp_statuses`, `check_remote_user_mcp_write_access` and
//! `import_mcp_servers` (another machine, judged). `load_mcp_from_user_directory`,
//! `save_mcp_to_user_directory`, `list_local_user_mcp_candidates` and `export_mcp_servers` take
//! none: they read and write local files (judged).
//!
//! No Debug: both parameter types. A server's config holds an environment and headers.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_four_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The types and the trait are types only,
//! proven by the files that use them; no type has a serde form, because none crosses a wire in one
//! process.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::mcp::{
    LoadCliMcpFromUserDirectoryRequest, LoadCliMcpFromUserDirectoryResult,
    SaveCliMcpToUserDirectoryRequest, ZCodeAgentMcpServer,
};
use zc_shared::mcp_sync::{
    McpSyncCandidateListResult, McpSyncExportResult, McpSyncExportedServer, McpSyncImportResult,
    McpSyncRemoteStatusResult,
};
use zc_shared::remote_sync::RemoteSyncWriteAccessResult;
use zc_shared::zcode_protocol::index::{ZCodeMcpListMode, ZCodeMcpListResult};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// What [`IMcpSyncService::list_workspace_mcp_server_statuses`] is given.
#[derive(Clone, PartialEq)]
pub struct ListWorkspaceMcpServerStatusesParams {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub mcp_servers: Option<Vec<ZCodeAgentMcpServer>>,
    pub mode: Option<ZCodeMcpListMode>,
}

/// What [`IMcpSyncService::import_mcp_servers`] is given.
#[derive(Clone, PartialEq)]
pub struct ImportMcpServersParams {
    pub servers: Vec<McpSyncExportedServer>,
    pub local_home_dir: String,
    pub local_workspace_path: Option<String>,
    pub remote_workspace_path: Option<String>,
}

pub trait IMcpSyncService: Send + Sync {
    fn load_mcp_from_user_directory(
        &self,
        request: Option<&LoadCliMcpFromUserDirectoryRequest>,
    ) -> Result<LoadCliMcpFromUserDirectoryResult, SharedError>;

    /// The state of a workspace's MCP servers while they run. The check itself, which connects and
    /// lists the tools, must happen in the agent's process, because PATH and the working directory
    /// belong to the workspace's environment. This service is only what a screen is given: the
    /// host's use of `mcp/list` is gathered in its one implementation.
    fn list_workspace_mcp_server_statuses(
        &self,
        params: &ListWorkspaceMcpServerStatusesParams,
        cancel: &CancelToken,
    ) -> Result<ZCodeMcpListResult, SharedError>;

    fn save_mcp_to_user_directory(
        &self,
        payload: &SaveCliMcpToUserDirectoryRequest,
    ) -> Result<(), SharedError>;

    fn list_local_user_mcp_candidates(&self) -> Result<McpSyncCandidateListResult, SharedError>;

    fn list_remote_user_mcp_statuses(
        &self,
        names: &[String],
        cancel: &CancelToken,
    ) -> Result<McpSyncRemoteStatusResult, SharedError>;

    fn export_mcp_servers(&self, server_ids: &[String])
    -> Result<McpSyncExportResult, SharedError>;

    fn check_remote_user_mcp_write_access(
        &self,
        cancel: &CancelToken,
    ) -> Result<RemoteSyncWriteAccessResult, SharedError>;

    /// Never overwrites a server that is there.
    fn import_mcp_servers(
        &self,
        params: &ImportMcpServersParams,
        cancel: &CancelToken,
    ) -> Result<McpSyncImportResult, SharedError>;
}

pub const I_MCP_SYNC_SERVICE: ServiceDescriptor<dyn IMcpSyncService> =
    create_service_descriptor(ServiceChannels::McpSync.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_MCP_SYNC_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_four_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "mcp-sync/mcpSync.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_MCP_SYNC_SERVICE.channel_name
        );
    }
}
