//! Port of `packages/services/src/plugins/plugins.ts` (54 lines): the contract of the service that
//! manages the plugins of a workspace and the marketplaces they come from.
//!
//! `get_overview` takes the two members of its input one by one. Names of the port for what the
//! original writes in place: [`AddMarketplaceParams`], [`RemoveMarketplaceParams`],
//! [`UpdateMarketplaceParams`], [`SetPluginEnabledParams`] and [`PluginInstallationParams`], which
//! serves `install_plugin` and `uninstall_plugin`, for their inputs have the same members.
//! `update_marketplace` answers an Option: the original's `Result | void`.
//!
//! CANCEL TOKENS. The original has no signal here. All seven methods take a token: the answer of
//! `update_marketplace` is a type of the agent's protocol, so the methods wait on the agent's
//! process (judged, the service is not read).
//!
//! No Debug: [`AddMarketplaceParams`]. Its source is an address that a user wrote.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_five_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The types and the trait are types only,
//! proven by the files that use them; no type has a serde form, because none crosses a wire in one
//! process.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::plugin_types::{PluginNativeScope, PluginScope, PluginsOverviewResult};
use zc_shared::zcode_protocol::index::ZCodePluginsMarketplaceMutationResult;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// What [`IPluginsService::add_marketplace`] is given.
#[derive(Clone, PartialEq, Eq)]
pub struct AddMarketplaceParams {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub source: String,
}

/// What [`IPluginsService::remove_marketplace`] is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveMarketplaceParams {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub marketplace: String,
}

/// What [`IPluginsService::update_marketplace`] is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateMarketplaceParams {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub marketplace: Option<String>,
}

/// What [`IPluginsService::install_plugin`] and [`IPluginsService::uninstall_plugin`] are given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginInstallationParams {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub plugin_name: String,
    pub marketplace: String,
    pub scope: Option<PluginScope>,
}

/// What [`IPluginsService::set_plugin_enabled`] is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetPluginEnabledParams {
    pub workspace_path: String,
    pub workspace_identity: Option<String>,
    pub plugin_name: String,
    pub marketplace: String,
    pub scope: Option<PluginScope>,
    pub native_scope: Option<PluginNativeScope>,
    pub enabled: bool,
}

pub trait IPluginsService: Send + Sync {
    fn get_overview(
        &self,
        workspace_path: &str,
        workspace_identity: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<PluginsOverviewResult, SharedError>;

    fn add_marketplace(
        &self,
        params: &AddMarketplaceParams,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn remove_marketplace(
        &self,
        params: &RemoveMarketplaceParams,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn update_marketplace(
        &self,
        params: &UpdateMarketplaceParams,
        cancel: &CancelToken,
    ) -> Result<Option<ZCodePluginsMarketplaceMutationResult>, SharedError>;

    fn install_plugin(
        &self,
        params: &PluginInstallationParams,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn uninstall_plugin(
        &self,
        params: &PluginInstallationParams,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;

    fn set_plugin_enabled(
        &self,
        params: &SetPluginEnabledParams,
        cancel: &CancelToken,
    ) -> Result<(), SharedError>;
}

pub const I_PLUGINS_SERVICE: ServiceDescriptor<dyn IPluginsService> =
    create_service_descriptor(ServiceChannels::Plugins.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_PLUGINS_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_five_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "plugins/plugins.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_PLUGINS_SERVICE.channel_name
        );
    }
}
