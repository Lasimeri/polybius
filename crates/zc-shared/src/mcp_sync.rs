//! Port of `packages/shared/src/mcp-sync.ts`: the shapes of syncing MCP servers to a remote
//! target.

use serde::{Deserialize, Serialize};

use crate::mcp::McpServerConfig;

/// The outcome of importing one server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpSyncImportStatus {
    /// `"synced"`
    Synced,
    /// `"skipped"`
    Skipped,
    /// `"failed"`
    Failed,
}

/// Where a server is configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpSyncSource {
    /// `"zcode"`
    Zcode,
    /// `"agents"`
    Agents,
}

/// A server that can be synced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSyncCandidate {
    /// The candidate id.
    pub id: String,
    /// The server name.
    pub name: String,
    /// The configuration.
    pub config: McpServerConfig,
    /// Whether it is enabled.
    pub enabled: bool,
    /// Where it is configured.
    pub source: McpSyncSource,
    /// The configuration file.
    pub path: String,
}

/// The candidates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSyncCandidateListResult {
    /// The candidates.
    pub candidates: Vec<McpSyncCandidate>,
    /// The local home directory.
    pub local_home_dir: String,
}

/// Whether a server exists on the remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpSyncRemoteStatus {
    /// The server name.
    pub name: String,
    /// Whether it exists.
    pub exists: bool,
    /// The remote configuration file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// The remote statuses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSyncRemoteStatusResult {
    /// One status per server.
    pub statuses: Vec<McpSyncRemoteStatus>,
    /// The remote home directory.
    pub remote_home_dir: String,
}

/// An exported server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSyncExportedServer {
    /// The id.
    pub id: String,
    /// The server name.
    pub name: String,
    /// The configuration.
    pub config: McpServerConfig,
    /// Whether it is enabled.
    pub enabled: bool,
    /// Where it is configured.
    pub source: McpSyncSource,
    /// The configuration file.
    pub path: String,
}

/// An export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSyncExportResult {
    /// The servers.
    pub servers: Vec<McpSyncExportedServer>,
    /// The local home directory.
    pub local_home_dir: String,
}

/// The outcome for one imported server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpSyncImportResultItem {
    /// The server name.
    pub name: String,
    /// The outcome.
    pub status: McpSyncImportStatus,
    /// The written file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The error text of a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The outcomes of an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpSyncImportResult {
    /// One outcome per server.
    pub results: Vec<McpSyncImportResultItem>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn import_result_round_trips() {
        let value = json!({"results": [{"name": "fs", "status": "skipped"},
            {"name": "db", "status": "failed", "error": "exists"}]});
        let typed: McpSyncImportResult = serde_json::from_value(value.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), value);
    }
}
