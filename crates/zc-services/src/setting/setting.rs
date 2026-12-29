//! Port of `packages/services/src/setting/setting.ts` (27 lines): the contract of the settings
//! service.
//!
//! Name added for a type the original writes in place: [`ExpectedAccountSettings`]. It is settings
//! data that is compared before a write. What an implementation compares it for is that file's
//! matter and is judged by its own lines; whether account-tied features stay is the owner's open
//! decision, and this type decides nothing of it.
//!
//! The original's `Partial<AppSettings>` is a [`SettingsPatch`], which keeps a key that is there
//! and undefined apart from one that is not there.
//!
//! No Debug: [`WorkspaceSettingsProjection`] holds the remote targets of a user, and
//! [`ExpectedAccountSettings`] the connections a user chose.
//!
//! The channel is proven by a `descriptor` row of lanes/t26/project_contracts_probe.out (node
//! 26.15.0; 24.14.0, which the original pins, is not measured). The rest is types only, proven by
//! the files that use them.

use zc_json::Maybe;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::model_provider_family::ProviderFamilyDomain;
use zc_shared::protocol::{AppSettings, PersistedWorkspaceSessionEntry};
use zc_shared::provider_family_connection_selection::ProviderFamilyConnectionSelectionSettings;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};
use crate::setting::normalize_settings_patch::SettingsPatch;

/// The members of [`AppSettings`] that name workspaces, for the assembly of the host alone. Whoever
/// fills it reads only the directory this computer has committed, and neither the settings again
/// nor the network.
#[derive(Clone, PartialEq)]
pub struct WorkspaceSettingsProjection {
    pub last_active_workspace: Maybe<PersistedWorkspaceSessionEntry>,
    pub last_workspace_session: Option<Vec<PersistedWorkspaceSessionEntry>>,
    pub recent_projects: Vec<String>,
    pub last_active_tab_index: Option<u64>,
}

/// The three members of [`AppSettings`] that a caller read before it asks for a change.
#[derive(Clone, PartialEq)]
pub struct ExpectedAccountSettings {
    pub provider_family_domain: Option<ProviderFamilyDomain>,
    pub provider_family_connection_selections: Option<ProviderFamilyConnectionSelectionSettings>,
    pub provider_family_domain_updated_at: Option<i64>,
}

pub trait ISettingService: Send + Sync {
    fn get(&self) -> Result<AppSettings, SharedError>;

    /// A write of the whole map of connections must carry the state the caller read and the version
    /// of its operation; the service compares them under its lock and raises the version.
    fn update(
        &self,
        patch: &SettingsPatch,
        expected_account_settings: Option<&ExpectedAccountSettings>,
    ) -> Result<(), SharedError>;

    /// Changes the base directory of the data: copies the data from the old place to the new one,
    /// then writes the setting. `None` is the original's undefined.
    fn update_data_base_dir(&self, new_dir: Option<&str>) -> Result<(), SharedError>;
}

pub const I_SETTING_SERVICE: ServiceDescriptor<dyn ISettingService> =
    create_service_descriptor(ServiceChannels::Setting.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_SETTING_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/project_contracts_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["kind"] == "descriptor" && row["file"] == "setting/setting.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_SETTING_SERVICE.channel_name
        );
    }
}
