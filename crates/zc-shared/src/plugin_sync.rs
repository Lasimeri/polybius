//! Port of `packages/shared/src/plugin-sync.ts`: the shapes of syncing plugins to a remote
//! target.

use serde::{Deserialize, Serialize};

/// The outcome of importing one plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginSyncImportStatus {
    /// `"synced"`
    Synced,
    /// `"skipped"`
    Skipped,
    /// `"failed"`
    Failed,
}

/// A component kind of a synced plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginSyncComponentType {
    /// `"skills"`
    Skills,
    /// `"commands"`
    Commands,
    /// `"hooks"`
    Hooks,
    /// `"mcp"`
    Mcp,
}

/// A plugin that can be synced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncCandidate {
    /// The candidate id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The plugin id.
    pub plugin_id: String,
    /// The directory name.
    pub directory_name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The local path.
    pub path: String,
    /// The size, in bytes.
    pub size_bytes: u64,
    /// Whether it is enabled.
    pub enabled: bool,
    /// An explicit enabled override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled_override: Option<bool>,
    /// Its components.
    pub component_types: Vec<PluginSyncComponentType>,
}

/// The candidates and the archive limit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncCandidateListResult {
    /// The candidates.
    pub candidates: Vec<PluginSyncCandidate>,
    /// The largest archive, in bytes.
    pub max_archive_bytes: u64,
}

/// Why a remote plugin directory blocks the sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PluginSyncRemoteStatusReason {
    /// `"samePluginId"`
    SamePluginId,
    /// `"targetExists"`
    TargetExists,
}

/// Whether a plugin exists on the remote target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncRemoteStatus {
    /// The plugin id.
    pub plugin_id: String,
    /// The directory name.
    pub directory_name: String,
    /// Whether it exists.
    pub exists: bool,
    /// The remote path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Why it blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<PluginSyncRemoteStatusReason>,
}

/// The remote statuses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncRemoteStatusResult {
    /// One status per plugin.
    pub statuses: Vec<PluginSyncRemoteStatus>,
}

/// One plugin of an exported archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncArchivePlugin {
    /// The candidate id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The plugin id.
    pub plugin_id: String,
    /// The directory name.
    pub directory_name: String,
    /// Whether it is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// An exported plugin archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncArchiveExportResult {
    /// The archive bytes (`Uint8Array`).
    pub archive: Vec<u8>,
    /// The archive size.
    pub archive_bytes: u64,
    /// The plugins in the archive.
    pub plugins: Vec<PluginSyncArchivePlugin>,
}

/// An exported marketplace source archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncMarketplaceSourceArchiveExportResult {
    /// The archive bytes (`Uint8Array`).
    pub archive: Vec<u8>,
    /// The archive size.
    pub archive_bytes: u64,
    /// The marketplace.
    pub marketplace_id: String,
    /// The plugins it holds.
    pub plugin_names: Vec<String>,
}

/// The outcome of a marketplace source import (`Exclude<PluginSyncImportStatus, "failed">`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginSyncMarketplaceSourceImportStatus {
    /// `"synced"`
    Synced,
    /// `"skipped"`
    Skipped,
}

/// The result of importing a marketplace source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncMarketplaceSourceImportResult {
    /// The marketplace.
    pub marketplace_id: String,
    /// Where it was installed.
    pub path: String,
    /// The outcome.
    pub status: PluginSyncMarketplaceSourceImportStatus,
}

/// The outcome for one imported plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncImportResultItem {
    /// The name.
    pub name: String,
    /// The plugin id.
    pub plugin_id: String,
    /// The directory name.
    pub directory_name: String,
    /// The outcome.
    pub status: PluginSyncImportStatus,
    /// The installed path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The error text of a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The outcomes of an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSyncImportResult {
    /// One outcome per plugin.
    pub results: Vec<PluginSyncImportResultItem>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn remote_status_round_trips() {
        let value = json!({"statuses": [{"pluginId": "p@m", "directoryName": "p",
            "exists": true, "path": "/r/p", "reason": "samePluginId"}]});
        let typed: PluginSyncRemoteStatusResult =
            serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        assert!(
            serde_json::from_value::<PluginSyncMarketplaceSourceImportStatus>(json!("failed"))
                .is_err()
        );
    }
}
