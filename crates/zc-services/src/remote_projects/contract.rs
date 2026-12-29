//! Port of `packages/services/src/remote-projects/contract.ts` (73 lines): the remote hosts and
//! their projects that this computer keeps an entry for.
//!
//! Names added for types the original writes in place: [`RemoteProjectConnectionStatus`],
//! [`RemoteProjectUpgradeTarget`], [`SaveHostInput`], [`BindHostInput`], [`AddEntryInput`],
//! [`RefreshEntryInput`]. The kind of a host is [`RemoteWorkspaceIdentityKind`], the same four
//! words as the `kind` of a [`RemoteTargetSnapshot`].
//!
//! Difference: [`IRemoteProjectService::connect_host`] takes a cancel token, for it waits on another
//! machine. The other seven methods take none.
//!
//! NAMED DEBT: the original hands out a saved legacy workspace unchecked.
//! [`RemoteWorkspaceSessionEntry`] (crates/zc-shared/src/protocol.rs) drops a member it does not
//! know (the `difference` row). No caller may read a saved legacy workspace with that type and
//! write it back until the type keeps what it does not know.
//!
//! No Debug: [`RemoteProjectHost`], [`RemoteProjectEntry`], [`RemoteProjectDirectory`] and
//! [`SaveHostInput`] hold addresses a user wrote, paths of keys or the error text of a connection;
//! [`BindHostInput`] and [`AddEntryInput`] hold the id of a host, which can be made of its address.
//!
//! Proven by the `directory`, `difference` and `descriptor` rows of
//! lanes/t26/project_contracts_probe.out, written by the original's own service (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The trait is proven by the files that
//! implement it.

use serde::{Deserialize, Serialize};
use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::protocol::{RemoteTargetSnapshot, RemoteWorkspaceSessionEntry};
use zc_shared::remote_workspace_identity::RemoteWorkspaceIdentityKind;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};
use crate::project_storage::contract::ProjectRoot;

/// The state of a host's connection now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteProjectConnectionStatus {
    Online,
    Connecting,
    Offline,
}

/// The side that has to be updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteProjectUpgradeTarget {
    Controller,
    Server,
}

/// A remote host that this computer keeps.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProjectHost {
    pub id: String,
    /// Changes when a host is removed and added again.
    pub membership_id: String,
    pub kind: RemoteWorkspaceIdentityKind,
    pub target: Option<RemoteTargetSnapshot>,
    pub position: i64,
    /// What the connection manager says now, for reading only; it is not written to the database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_status: Option<RemoteProjectConnectionStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connection_status: Option<String>,
    /// The side to update when the status is `needs-upgrade`: the details and the device card of
    /// the settings name their action by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade_target: Option<RemoteProjectUpgradeTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connection_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_opened_at: Option<i64>,
}

/// What this computer remembers of a remote project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProjectCache {
    pub project_id: String,
    pub name: String,
    pub roots: Vec<ProjectRoot>,
}

/// An entry for a project of a remote host.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProjectEntry {
    pub id: String,
    pub host_id: String,
    pub project_id: Option<String>,
    pub name: String,
    pub roots: Vec<ProjectRoot>,
    /// See the named debt in the header before writing this back.
    pub legacy_workspace: Option<RemoteWorkspaceSessionEntry>,
    pub last_synced_at: Option<i64>,
    /// The place in the mixed order at the first upgrade from 3.15; only a first value for the
    /// order on the controlling side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_position: Option<i64>,
}

/// The remote hosts and the entries for their projects.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RemoteProjectDirectory {
    pub hosts: Vec<RemoteProjectHost>,
    pub entries: Vec<RemoteProjectEntry>,
}

/// What [`IRemoteProjectService::save_host`] is given.
#[derive(Clone, PartialEq)]
pub struct SaveHostInput {
    pub id: String,
    pub target: RemoteTargetSnapshot,
}

/// What [`IRemoteProjectService::bind_host`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct BindHostInput {
    pub id: String,
    pub membership_id: String,
    pub resolved_id: String,
    pub create_distinct_host: Option<bool>,
}

/// What [`IRemoteProjectService::add_entry`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct AddEntryInput {
    pub host_id: String,
    pub expected_membership_id: Option<String>,
    pub project: RemoteProjectCache,
}

/// What [`IRemoteProjectService::refresh_entry`] is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshEntryInput {
    pub entry_id: String,
    pub expected_last_synced_at: Option<i64>,
    pub project: RemoteProjectCache,
}

/// The entries this computer holds; it writes no project and no task of the remote side. A call
/// that returns has committed its change and told the subscribers.
pub trait IRemoteProjectService: Send + Sync {
    fn read_directory(&self) -> Result<RemoteProjectDirectory, SharedError>;

    /// Connects again a member that is still kept, through the connector that exists; it brings
    /// back no project entry.
    fn connect_host(
        &self,
        id: &str,
        cancel: &CancelToken,
    ) -> Result<RemoteProjectHost, SharedError>;

    /// Saves the way to a host on the user's word. One transaction holds the limit of 20 remote
    /// hosts; a secret is not accepted.
    fn save_host(&self, input: SaveHostInput) -> Result<RemoteProjectHost, SharedError>;

    /// A handshake joins only the same membership that still stands; one that is late, or whose
    /// host was removed and added again, answers `None`.
    fn bind_host(&self, input: BindHostInput) -> Result<Option<RemoteProjectHost>, SharedError>;

    /// Removes the host and its entries from this computer, once or more often alike; it deletes
    /// nothing on the remote side.
    fn remove_host(&self, id: &str) -> Result<(), SharedError>;

    /// Only for a project the user adds. An entry that exists keeps its id; one that was removed
    /// and is added again gets a new one.
    fn add_entry(&self, input: AddEntryInput) -> Result<RemoteProjectEntry, SharedError>;

    /// The request carries the version from before its reading; a late one, or one for an entry
    /// that is gone, answers false and never inserts.
    fn refresh_entry(&self, input: RefreshEntryInput) -> Result<bool, SharedError>;

    /// Removes the entry and what is remembered of it, once or more often alike; the host stays,
    /// and nothing is queued for a later synchronisation.
    fn remove_entry(&self, id: &str) -> Result<(), SharedError>;
}

pub const I_REMOTE_PROJECT_SERVICE: ServiceDescriptor<dyn IRemoteProjectService> =
    create_service_descriptor(ServiceChannels::RemoteProjects.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{I_REMOTE_PROJECT_SERVICE, RemoteProjectDirectory};

    const RECORD: &str = include_str!("../../../../lanes/t26/project_contracts_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert!(!rows.is_empty());
        rows
    }

    /// Reads a directory as the port's type and writes it again.
    fn written_again(directory: &Value) -> Option<Value> {
        let directory: RemoteProjectDirectory = serde_json::from_value(directory.clone()).ok()?;
        serde_json::to_value(directory).ok()
    }

    #[test]
    fn a_directory_of_the_original_is_read_and_written_again() {
        let failed: Vec<String> = rows("directory")
            .iter()
            .filter(|row| written_again(&row["directory"]).as_ref() != Some(&row["directory"]))
            .map(|row| row["name"].to_string())
            .collect();
        assert!(failed.is_empty(), "rows: {}", failed.join(", "));
    }

    #[test]
    fn a_legacy_workspace_loses_a_member_that_the_type_does_not_know() {
        for row in rows("difference") {
            let mut expected = row["directory"].clone();
            let lost = expected["entries"][0]["legacyWorkspace"]
                .as_object_mut()
                .and_then(|workspace| workspace.remove("laterMember"));
            assert!(lost.is_some(), "the original keeps the member");
            assert!(
                written_again(&row["directory"]) == Some(expected),
                "the port writes all but that member"
            );
        }
    }

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = rows("descriptor")
            .into_iter()
            .find(|row| row["name"] == "IRemoteProjectService")
            .expect("the record names the service");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_REMOTE_PROJECT_SERVICE.channel_name
        );
    }
}
