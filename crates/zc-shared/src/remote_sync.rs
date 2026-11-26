//! Port of `packages/shared/src/remote-sync.ts`: the service shapes of data sync with a remote
//! (docs/remote/data-sync.md).
//!
//! Every category shares the same service shape: both ends implement the same set of methods,
//! the renderer dispatches by category and compares in pure renderer functions.
//!
//! `Uint8Array` file contents are `Vec<u8>`; `Record<string, string>` hashes are an ordered
//! list of `(key, hash)` pairs. `UserConfigSyncPayloadMap` maps each
//! [`UserConfigSyncCategory`] to its payload type; here it is the enum
//! [`UserConfigSyncPayload`].

use serde::{Deserialize, Serialize};

use crate::workspace_hook_config::{WorkspaceHookDefinition, WorkspaceHookEventName};

/// Whether the remote target can be written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSyncWriteAccessResult {
    /// Whether it can be written.
    pub ok: bool,
    /// The checked path.
    pub path: String,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Why an item cannot take part in a sync. `exportBlockedReason` is decided by the source end,
/// `overwriteBlockedReason` by the target end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DataSyncBlockedReason {
    /// `"size-limit"`
    SizeLimit,
    /// `"contains-symlink"`
    ContainsSymlink,
    /// `"target-symlink"`
    TargetSymlink,
    /// `"compat-directory"`
    CompatDirectory,
    /// `"external-directory"`: the inline plugin of the same name on the target is not under
    /// `~/.zcode/plugins` (for example a development checkout).
    ExternalDirectory,
    /// `"target-compat-config"`: the whole category cannot be imported on the target; what is
    /// actually effective there is the `~/.agents` compatibility configuration (MCP), which a
    /// push would disable.
    TargetCompatConfig,
    /// `"source-removed"`: a marketplace plugin whose local source was deleted (an orphaned
    /// installed plugin).
    SourceRemoved,
    /// `"remote-latest-mismatch"`: a marketplace plugin whose latest remote version differs
    /// from the local one; it cannot be updated.
    RemoteLatestMismatch,
    /// `"cross-marketplace-dependency"`: a marketplace plugin; mirrors of local directory
    /// sources do not support dependencies across marketplaces.
    CrossMarketplaceDependency,
    /// `"unsupported-source"`: a marketplace plugin whose source kind (such as npm) cannot sync.
    UnsupportedSource,
}

/// A light signature: file count plus total bytes. A difference means different content; only
/// when equal is the full hash computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncItemSignature {
    /// The number of files.
    pub file_count: u64,
    /// The total bytes.
    pub total_bytes: u64,
}

/// The subagent category: dependencies referenced by name in the front matter (only the string
/// forms the runtime supports; an MCP in object form is inline configuration and does not
/// depend on the target). The dialog checks for missing ones against the target lists of the
/// MCP / skill categories of the same dialog, matching names by each category's rule (trim +
/// lower case).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncItemDependencies {
    /// The referenced MCP servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<String>>,
    /// The referenced skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<String>>,
}

/// One item of a category list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncListItem {
    /// The alignment key; equal keys on both ends are the same item.
    pub key: String,
    /// The name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The plugin category: the plugin id (`name@marketplace`, case kept).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    /// Only items with a reliable version source have one (for example store install
    /// metadata).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Compare by version only (marketplace plugins): equal versions mean synced, no content
    /// hash is computed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_only: Option<bool>,
    /// As a target: the latest version the item's source can install (for marketplace plugins
    /// the version in that end's catalog).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    /// The light signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<DataSyncItemSignature>,
    /// JSON items hash cheaply and can return it in the list; directory items leave it empty and
    /// call contentHashes on demand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    /// Whether the item is enabled.
    pub enabled: bool,
    /// As a source: why it cannot be exported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_blocked_reason: Option<DataSyncBlockedReason>,
    /// As a target: why it cannot be overwritten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite_blocked_reason: Option<DataSyncBlockedReason>,
    /// The subagent category: referenced MCP servers and skills (only for inline hints; they do
    /// not affect the row state or the selection).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependencies: Option<DataSyncItemDependencies>,
    /// The skill category: the key of the nearest skill on the same end whose directory
    /// contains this item's directory. When parent and child skills are pushed together, the
    /// dialog puts the child into the same batch as its topmost selected ancestor (the child is
    /// written with the parent directory).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_key: Option<String>,
}

/// A category list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncListResult {
    /// The items.
    pub items: Vec<DataSyncListItem>,
    /// The home directory of that end.
    pub home_dir: String,
    /// As a target: why the whole category cannot be imported; when set, no row is selectable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_blocked_reason: Option<DataSyncBlockedReason>,
}

/// The workspace mapping that entries with a project context pass (the connection wizard, the
/// header, the sidebar project menu): local project path to remote project path. Categories
/// that rewrite paths (MCP) rewrite the workspace before the home directory when comparing and
/// pushing; other categories ignore it. The settings page entry passes none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncWorkspaceMapping {
    /// The local project path.
    pub source_workspace_path: String,
    /// The remote project path.
    pub target_workspace_path: String,
}

/// Content hashes by key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSyncContentHashesResult {
    /// Only keys that still exist and could be hashed.
    pub hashes: serde_json::Map<String, serde_json::Value>,
}

/// How an item is imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DataSyncImportMode {
    /// `"createOnly"`
    CreateOnly,
    /// `"overwrite"`
    Overwrite,
}

/// One item to import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncImportItem {
    /// The key.
    pub key: String,
    /// How to import it.
    pub mode: DataSyncImportMode,
    /// Required for overwrite: the target's content hash when the list loaded; recomputed
    /// before the import, a difference returns conflict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_target_hash: Option<String>,
}

/// The outcome of importing one item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataSyncImportStatus {
    /// `"created"`
    Created,
    /// `"updated"`
    Updated,
    /// `"skipped"`
    Skipped,
    /// `"conflict"`
    Conflict,
    /// `"failed"`
    Failed,
}

/// The result for one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSyncImportResultItem {
    /// The key.
    pub key: String,
    /// The outcome.
    pub status: DataSyncImportStatus,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The results of an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataSyncImportResult {
    /// One result per item.
    pub results: Vec<DataSyncImportResultItem>,
}

/// The device sync state written locally after each push.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceSyncResult {
    /// `"success"`
    Success,
    /// `"partial"`
    Partial,
    /// `"failed"`
    Failed,
}

/// The last sync of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSyncState {
    /// When it happened (epoch milliseconds).
    pub last_sync_at: i64,
    /// How it ended.
    pub last_result: DeviceSyncResult,
}

/// The categories of the user configuration sync channel (`user-config-sync`): subagents,
/// commands and hooks share the one channel. A new category adds its id here and its payload to
/// [`UserConfigSyncPayload`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserConfigSyncCategory {
    /// `"subagents"`
    Subagents,
    /// `"commands"`
    Commands,
    /// `"hooks"`
    Hooks,
}

/// One subagent of a sync payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentDataSyncItem {
    /// The name in lower case.
    pub key: String,
    /// The name.
    pub name: String,
    /// The file name under the source's user agents root; the target reuses it when creating.
    pub file_name: String,
    /// The file bytes after the source finished the markdown migration.
    pub content: Vec<u8>,
    /// Whether it is enabled.
    pub enabled: bool,
}

/// The result of a subagent export, also the input of an import; the original file bytes travel,
/// without form serialization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentDataSyncPayload {
    /// The source's home directory.
    pub source_home_dir: String,
    /// The subagents.
    pub items: Vec<SubagentDataSyncItem>,
}

/// One command of a sync payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDataSyncItem {
    /// The relative path without `.md`, in lower case, for example `/git/commit`.
    pub key: String,
    /// The command name with its case, for example `/Git/commit`.
    pub name: String,
    /// The path relative to the command root, `/`-separated (for example `git/commit.md`); the
    /// target reuses it when creating.
    pub relative_path: String,
    /// The file bytes.
    pub content: Vec<u8>,
    /// Whether it is enabled.
    pub enabled: bool,
}

/// The result of a command export, also the input of an import; the original file bytes
/// travel, without the form save interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDataSyncPayload {
    /// The source's home directory.
    pub source_home_dir: String,
    /// The commands.
    pub items: Vec<CommandDataSyncItem>,
}

/// One hook of a sync payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookDataSyncItem {
    /// The normalized hash of "event + matcher + type + command" (plus args for process, shell
    /// for command).
    pub key: String,
    /// The event.
    pub event: WorkspaceHookEventName,
    /// The matcher of its group; groups without a matcher leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// The definition, with passthrough fields.
    pub definition: WorkspaceHookDefinition,
}

/// The result of a hook export, also the input of an import. Each hook definition is one item,
/// sent as the original definition object (passthrough fields included).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookDataSyncPayload {
    /// The source's home directory.
    pub source_home_dir: String,
    /// The source's `config.json` has `hooks.enabled === true`; the target only uses it to turn
    /// the root switch on, never off.
    pub root_enabled: bool,
    /// The hooks.
    pub items: Vec<HookDataSyncItem>,
}

/// `UserConfigSyncPayloadMap[category]`: the payload of each category.
#[derive(Debug, Clone, PartialEq)]
pub enum UserConfigSyncPayload {
    /// `subagents`
    Subagents(SubagentDataSyncPayload),
    /// `commands`
    Commands(CommandDataSyncPayload),
    /// `hooks`
    Hooks(HookDataSyncPayload),
}

impl UserConfigSyncPayload {
    /// The category of the payload.
    pub fn category(&self) -> UserConfigSyncCategory {
        match self {
            UserConfigSyncPayload::Subagents(_) => UserConfigSyncCategory::Subagents,
            UserConfigSyncPayload::Commands(_) => UserConfigSyncCategory::Commands,
            UserConfigSyncPayload::Hooks(_) => UserConfigSyncCategory::Hooks,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn list_result_round_trips() {
        let value = json!({"items": [{"key": "fs", "name": "fs", "enabled": true,
            "signature": {"fileCount": 2, "totalBytes": 10},
            "overwriteBlockedReason": "remote-latest-mismatch",
            "dependencies": {"skills": ["pdf"]}}],
            "homeDir": "/home/u", "importBlockedReason": "target-compat-config"});
        let typed: DataSyncListResult = serde_json::from_value(value.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
        let payload = UserConfigSyncPayload::Commands(CommandDataSyncPayload {
            source_home_dir: "/h".to_owned(),
            items: Vec::new(),
        });
        assert_eq!(payload.category(), UserConfigSyncCategory::Commands);
    }
}
