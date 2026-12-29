//! Port of `packages/services/src/plugin-sync/pluginSync.ts` (44 lines): the contract of the
//! service that carries a user's plugins from one machine to another.
//!
//! A method whose input has one member takes that member: `list_remote_user_plugin_statuses` the
//! plugins, `export_plugins_archive` the ids, both imports the archive. Names of the port for what
//! the original writes in place: [`RemotePluginStatusQuery`],
//! [`ExportMarketplaceSourceArchiveParams`]. The two answers that the original writes in place have
//! the members of [`PluginSyncMarketplaceSourceArchiveExportResult`] and
//! [`PluginSyncMarketplaceSourceImportResult`] of the shared crate, which are used here.
//!
//! DIFFERENCE. Both imports of the original have a member `overwrite?: false`, whose type allows
//! only false or nothing. It is left out here: an import through this contract never overwrites,
//! and no caller can ask for it.
//!
//! CANCEL TOKENS. The original has no signal here. Five methods take a token:
//! `list_remote_user_plugin_statuses`, `check_remote_user_plugin_write_access`,
//! `import_plugins_archive` and `import_marketplace_source_archive` (another machine, judged), and
//! `export_marketplace_source_archive` (its source is a free payload and may name another machine,
//! judged). `list_local_user_plugin_candidates` and `export_plugins_archive` take none: they read
//! local files (judged).
//!
//! No Debug: [`ExportMarketplaceSourceArchiveParams`]. Its source is a free payload.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_four_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The types and the trait are types only,
//! proven by the files that use them; no type has a serde form, because none crosses a wire in one
//! process.

use serde_json::{Map, Value};
use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::plugin_sync::{
    PluginSyncArchiveExportResult, PluginSyncCandidateListResult, PluginSyncImportResult,
    PluginSyncMarketplaceSourceArchiveExportResult, PluginSyncMarketplaceSourceImportResult,
    PluginSyncRemoteStatusResult,
};
use zc_shared::remote_sync::RemoteSyncWriteAccessResult;

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// One plugin that [`IPluginSyncService::list_remote_user_plugin_statuses`] asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePluginStatusQuery {
    pub plugin_id: String,
    pub directory_name: String,
}

/// What [`IPluginSyncService::export_marketplace_source_archive`] is given.
#[derive(Clone, PartialEq)]
pub struct ExportMarketplaceSourceArchiveParams {
    pub marketplace_id: String,
    pub plugin_names: Vec<String>,
    pub source: Map<String, Value>,
}

pub trait IPluginSyncService: Send + Sync {
    fn list_local_user_plugin_candidates(
        &self,
    ) -> Result<PluginSyncCandidateListResult, SharedError>;

    fn list_remote_user_plugin_statuses(
        &self,
        plugins: &[RemotePluginStatusQuery],
        cancel: &CancelToken,
    ) -> Result<PluginSyncRemoteStatusResult, SharedError>;

    fn export_plugins_archive(
        &self,
        plugin_ids: &[String],
    ) -> Result<PluginSyncArchiveExportResult, SharedError>;

    fn export_marketplace_source_archive(
        &self,
        params: &ExportMarketplaceSourceArchiveParams,
        cancel: &CancelToken,
    ) -> Result<PluginSyncMarketplaceSourceArchiveExportResult, SharedError>;

    /// Never overwrites a plugin that is there.
    fn import_plugins_archive(
        &self,
        archive: &[u8],
        cancel: &CancelToken,
    ) -> Result<PluginSyncImportResult, SharedError>;

    fn check_remote_user_plugin_write_access(
        &self,
        cancel: &CancelToken,
    ) -> Result<RemoteSyncWriteAccessResult, SharedError>;

    /// Never overwrites a marketplace that is there.
    fn import_marketplace_source_archive(
        &self,
        archive: &[u8],
        cancel: &CancelToken,
    ) -> Result<PluginSyncMarketplaceSourceImportResult, SharedError>;
}

pub const I_PLUGIN_SYNC_SERVICE: ServiceDescriptor<dyn IPluginSyncService> =
    create_service_descriptor(ServiceChannels::PluginSync.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_PLUGIN_SYNC_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_four_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "plugin-sync/pluginSync.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_PLUGIN_SYNC_SERVICE.channel_name
        );
    }
}
