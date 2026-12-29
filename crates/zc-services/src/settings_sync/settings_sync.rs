//! Port of `packages/services/src/settings-sync/settingsSync.ts` (41 lines): the contract of the
//! service that finds the settings of other agents on this computer and imports what a user
//! selects.
//!
//! Names of the port for what the original writes in place: [`GetClaudeAgentsFileStatusRequest`],
//! [`CopyClaudeAgentsFileRequest`], [`DetectSettingsRequest`], [`DetectSettingsIntent`],
//! [`ImportSelectedSettingsRequest`]. The original's member `onProgress` of the import is an
//! argument of its own, `on_progress`: the request stays plain data.
//!
//! The copy's `overwrite` is a true boolean in the original and is kept.
//!
//! CANCEL TOKENS. The original has no signal here. `import_selected` takes a token, for a selection
//! can hold plugins and MCP servers (judged, the service is not read). The other five take none:
//! they read and write local files (judged).
//!
//! Every type has a debug text: the new ones hold paths, categories and flags.
//!
//! Proven by the `descriptor` row of lanes/t26/contract_group_five_probe.out (node 26.15.0;
//! 24.14.0, which the original pins, is not measured). The types and the trait are types only,
//! proven by the files that use them; no type has a serde form, because none crosses a wire in one
//! process.

use zc_rt::CancelToken;
use zc_shared::channels::ServiceChannels;
use zc_shared::errors::SharedError;
use zc_shared::settings_sync::{
    SettingsSyncCategory, SettingsSyncClaudeAgentsFileCopyResult,
    SettingsSyncClaudeAgentsFileMigrationStatus, SettingsSyncDiscoveryResult,
    SettingsSyncFirstRunPromptState, SettingsSyncImportResult, SettingsSyncProgressEvent,
    SettingsSyncSelection,
};

use crate::descriptors::{ServiceDescriptor, create_service_descriptor};

/// What [`ISettingsSyncService::get_claude_agents_file_migration_status`] is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GetClaudeAgentsFileStatusRequest {
    pub workspace_path: Option<String>,
    pub workspace_identity: Option<String>,
}

/// What [`ISettingsSyncService::copy_claude_agents_file_to_zcode_agents_file`] can be given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyClaudeAgentsFileRequest {
    pub workspace_path: Option<String>,
    pub workspace_identity: Option<String>,
    pub overwrite: Option<bool>,
}

/// Why the settings of other agents are looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectSettingsIntent {
    FirstRun,
    ManualImport,
}

/// What [`ISettingsSyncService::detect`] is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectSettingsRequest {
    pub workspace_path: Option<String>,
    pub workspace_identity: Option<String>,
    pub categories: Option<Vec<SettingsSyncCategory>>,
    pub intent: Option<DetectSettingsIntent>,
}

/// What [`ISettingsSyncService::import_selected`] is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSelectedSettingsRequest {
    pub workspace_path: Option<String>,
    pub workspace_identity: Option<String>,
    pub selections: Vec<SettingsSyncSelection>,
}

pub trait ISettingsSyncService: Send + Sync {
    fn get_claude_agents_file_migration_status(
        &self,
        request: &GetClaudeAgentsFileStatusRequest,
    ) -> Result<SettingsSyncClaudeAgentsFileMigrationStatus, SharedError>;

    fn copy_claude_agents_file_to_zcode_agents_file(
        &self,
        request: Option<&CopyClaudeAgentsFileRequest>,
    ) -> Result<SettingsSyncClaudeAgentsFileCopyResult, SharedError>;

    fn detect(
        &self,
        request: &DetectSettingsRequest,
    ) -> Result<SettingsSyncDiscoveryResult, SharedError>;

    /// Imports what was selected; `on_progress` is told how far the import is.
    fn import_selected(
        &self,
        request: &ImportSelectedSettingsRequest,
        on_progress: Option<&(dyn Fn(&SettingsSyncProgressEvent) + Send + Sync)>,
        cancel: &CancelToken,
    ) -> Result<SettingsSyncImportResult, SharedError>;

    fn get_first_run_prompt_state(&self) -> Result<SettingsSyncFirstRunPromptState, SharedError>;

    fn mark_first_run_prompt_handled(&self) -> Result<(), SharedError>;
}

pub const I_SETTINGS_SYNC_SERVICE: ServiceDescriptor<dyn ISettingsSyncService> =
    create_service_descriptor(ServiceChannels::SettingsSync.as_str());

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::I_SETTINGS_SYNC_SERVICE;

    const RECORD: &str = include_str!("../../../../lanes/t26/contract_group_five_probe.out");

    #[test]
    fn the_descriptor_names_the_channel_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["file"] == "settings-sync/settingsSync.ts")
            .expect("the record holds the row");
        assert_eq!(
            row["descriptor"]["channelName"],
            I_SETTINGS_SYNC_SERVICE.channel_name
        );
    }
}
