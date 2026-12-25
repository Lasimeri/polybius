//! Port of `packages/services/src/source-server-management/sourceServerManagement.ts` (75 lines):
//! the contract of the service that manages source servers and the profiles that reach them.
//!
//! Types only, proven by the files that use them.
//!
//! The file holds no listener. An implementation keeps the rule of [`zc_rpc::foundation`]: a
//! listener that needs its owner captures a `Weak` of it, and an owner disposes its handles in its
//! own dispose.
//!
//! NO DEBUG: [`UpdateConnectionProfileInput`] and [`UpdateConnectionProfileTarget`]. The field
//! `target` can hold the options of an SSH connection, and those a password and the passphrase of
//! a private key; no log line or error text may show one.
//!
//! Names added for the shapes that the original writes in place: [`UpdateConnectionProfileTarget`]
//! (a remote target of any kind but `"server"`), [`ConnectionProfileSshAuthMethod`],
//! [`ConversationWorkspace`]. The options of `connectProfile` have one optional flag, which is the
//! parameter itself here.

use zc_rpc::foundation::Event;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::remote_target::{DockerConnectOptions, SSHConnectOptions, WSLConnectOptions};
use zc_shared::source_server::{
    OfflineRuntimeImportResult, SourceServerManagementDirectoryDelta,
    SourceServerManagementSnapshot, SourceServerManagementSnapshotRequest,
    SourceServerManagementStateDelta, SourceServerMigrationReport, SourceServerOperationLog,
    SourceServerUpdateRequest,
};
use zc_shared::workspace_purpose::WorkspacePurpose;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// Where a connection profile leads. A running server is no target of a profile.
#[derive(Clone, PartialEq, Eq)]
pub enum UpdateConnectionProfileTarget {
    /// `"ssh"`
    Ssh(SSHConnectOptions),
    /// `"wsl"`
    Wsl(WSLConnectOptions),
    /// `"docker"`
    Docker(DockerConnectOptions),
}

/// How a profile signs in over SSH.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionProfileSshAuthMethod {
    /// `"password"`
    Password,
    /// `"privateKey"`
    PrivateKey,
}

/// Changes a connection profile.
#[derive(Clone, PartialEq, Eq)]
pub struct UpdateConnectionProfileInput {
    /// The profile.
    pub profile_id: String,
    /// The name of the profile.
    pub profile_display_name: String,
    /// The name of its source server.
    pub source_display_name: Option<String>,
    /// Where it leads. It can hold a password.
    pub target: UpdateConnectionProfileTarget,
    /// How it signs in.
    pub ssh_auth_method: Option<ConnectionProfileSshAuthMethod>,
}

/// The workspace of a source server that conversations without a project use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationWorkspace {
    /// Its path.
    pub path: String,
    /// Whether this call made it.
    pub created: bool,
    /// Always [`WorkspacePurpose::Conversation`].
    pub workspace_purpose: WorkspacePurpose,
}

/// Manages source servers and connection profiles.
pub trait ISourceServerManagementService: Send + Sync {
    /// The local host checks an offline package of the present version and imports it; it reaches
    /// no remote machine and no public network.
    fn import_offline_runtime(
        &self,
        directory: &str,
    ) -> Result<OfflineRuntimeImportResult, SharedError>;

    fn on_did_change_state(&self) -> Event<SourceServerManagementStateDelta>;

    fn on_did_change_directory(&self) -> Event<SourceServerManagementDirectoryDelta>;

    /// New lines of the logs of connections and updates; the host keeps the earlier ones in
    /// memory. `None` where the service offers no such event.
    fn on_did_append_operation_log(&self) -> Option<Event<SourceServerOperationLog>> {
        None
    }

    /// The numbers of an update are asked for when a page is opened or refreshed by hand; a
    /// refresh after an event reads what is there, so that no answer sets off the next question.
    fn get_snapshot(
        &self,
        options: Option<&SourceServerManagementSnapshotRequest>,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn get_recent_operation_logs(
        &self,
        profile_id: &str,
    ) -> Result<Vec<SourceServerOperationLog>, SharedError>;

    fn connect_profile(
        &self,
        profile_id: &str,
        retained_only: Option<bool>,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn confirm_identity_change(
        &self,
        profile_id: &str,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn disconnect_source(
        &self,
        source_server_id: &str,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn ensure_conversation_workspace(
        &self,
        source_server_id: &str,
    ) -> Result<ConversationWorkspace, SharedError>;

    fn update_source(
        &self,
        input: &SourceServerUpdateRequest,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn rename_source(
        &self,
        source_server_id: &str,
        display_name: &str,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn rename_profile(
        &self,
        profile_id: &str,
        display_name: &str,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn update_profile(
        &self,
        input: &UpdateConnectionProfileInput,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn set_preferred_profile(
        &self,
        source_server_id: &str,
        profile_id: &str,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn remove_profile(
        &self,
        profile_id: &str,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn remove_source_server(
        &self,
        source_server_id: &str,
    ) -> Result<SourceServerManagementSnapshot, SharedError>;

    fn get_migration_report(
        &self,
        source_server_id: &str,
    ) -> Result<SourceServerMigrationReport, SharedError>;

    fn export_migration_report(&self, source_server_id: &str) -> Result<String, SharedError>;

    fn abandon_workspace_migration(
        &self,
        source_server_id: &str,
        workspace_path: &str,
        migration_id: &str,
    ) -> Result<SourceServerMigrationReport, SharedError>;

    fn retry_workspace_migration(
        &self,
        source_server_id: &str,
        workspace_path: &str,
        migration_id: &str,
    ) -> Result<SourceServerMigrationReport, SharedError>;
}

pub const I_SOURCE_SERVER_MANAGEMENT_SERVICE: ServiceDescriptor<
    dyn ISourceServerManagementService,
> = create_service_descriptor(ServiceChannels::SourceServerManagement.as_str());
