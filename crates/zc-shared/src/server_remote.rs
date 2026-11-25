//! Port of `packages/shared/src/server-remote.ts`: the info contract of a remote zcode-server.
//!
//! The shared `...Shape` objects of the TypeScript are private functions returning field lists.
//! `compatibilityManifestSchema` comes from `source_server::compatibility` (another lane; coded
//! against the names docs/PORTING.md section 3 predicts). The non-strict input schemas strip
//! unknown keys; their structs ignore unknown keys as well. Literal `true` capability fields are
//! `bool`; the schemas admit only `true`.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, literal, number, object, string};

use super::source_server::compatibility::{CompatibilityManifest, compatibility_manifest_schema};

/// The protocol version of the server remote API.
pub const SERVER_REMOTE_PROTOCOL_VERSION: i64 = 1;

fn server_remote_workspace_info_shape() -> Vec<(&'static str, Schema)> {
    vec![
        ("path", string().trim().min(1)),
        ("label", string().trim().min(1).optional()),
        ("workspaceIdentity", string().trim().min(1).optional()),
    ]
}

/// Client wire parsing ignores optional fields added under the same protocolVersion.
pub fn server_remote_workspace_info_schema() -> Schema {
    object(server_remote_workspace_info_shape())
}

/// The server builds its own output with the strict schema, so no field leaks by accident.
pub fn server_remote_workspace_info_output_schema() -> Schema {
    object(server_remote_workspace_info_shape()).strict()
}

fn server_remote_info_base_shape() -> Vec<(&'static str, Schema)> {
    vec![
        ("serverId", string().trim().min(1)),
        ("name", string().trim().min(1).optional()),
        ("version", string()),
        ("protocolVersion", literal(SERVER_REMOTE_PROTOCOL_VERSION)),
        ("authRequired", boolean()),
    ]
}

/// The server info a client reads.
pub fn server_remote_info_schema() -> Schema {
    let mut fields = server_remote_info_base_shape();
    fields.extend([
        ("workspaces", array(server_remote_workspace_info_schema())),
        (
            "compatibility",
            compatibility_manifest_schema().strip().optional(),
        ),
        (
            "migration",
            object([("failedPathCount", number().int().nonnegative())]).optional(),
        ),
        (
            "identity",
            object([
                ("osUser", string().trim().min(1)),
                ("hostname", string().trim().min(1)),
            ])
            .optional(),
        ),
        (
            "capabilities",
            // An older server lacks newly added dynamic events; a capability must be declared
            // before subscribing, so no exception hits the peer's read loop.
            object([
                ("desktopContinuous", literal(true)),
                ("websocketRpc", literal(true)),
                ("virtualProjects", literal(true).optional()),
            ]),
        ),
    ]);
    object(fields)
}

/// The server info a server writes (strict).
pub fn server_remote_info_output_schema() -> Schema {
    let mut fields = server_remote_info_base_shape();
    fields.extend([
        (
            "workspaces",
            array(server_remote_workspace_info_output_schema()),
        ),
        ("compatibility", compatibility_manifest_schema().optional()),
        (
            "migration",
            object([("failedPathCount", number().int().nonnegative())])
                .strict()
                .optional(),
        ),
        (
            "identity",
            object([
                ("osUser", string().trim().min(1)),
                ("hostname", string().trim().min(1)),
            ])
            .strict()
            .optional(),
        ),
        (
            "capabilities",
            object([
                ("desktopContinuous", literal(true)),
                ("websocketRpc", literal(true)),
                ("virtualProjects", literal(true).optional()),
                // Input and strict output keep one capability contract, or a new server would be
                // rejected by its own schema before it listens.
                ("processResourceTelemetry", boolean().optional()),
            ])
            .strict(),
        ),
    ]);
    object(fields).strict()
}

/// The info a server shows without authentication.
pub fn server_remote_anonymous_info_schema() -> Schema {
    object([
        ("version", string()),
        ("protocolVersion", literal(SERVER_REMOTE_PROTOCOL_VERSION)),
        ("authRequired", literal(true)),
        (
            "compatibility",
            compatibility_manifest_schema().strip().optional(),
        ),
    ])
}

/// The type inferred from [`server_remote_workspace_info_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRemoteWorkspaceInfo {
    /// The workspace path.
    pub path: String,
    /// The label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
}

/// The migration result of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRemoteMigration {
    /// Paths that failed to migrate.
    pub failed_path_count: u64,
}

/// The OS identity of a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRemoteIdentity {
    /// The OS user.
    pub os_user: String,
    /// The host name.
    pub hostname: String,
}

/// The capabilities of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRemoteCapabilities {
    /// Always `true`.
    pub desktop_continuous: bool,
    /// Always `true`.
    pub websocket_rpc: bool,
    /// `true` when virtual projects are supported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virtual_projects: Option<bool>,
}

/// The type inferred from [`server_remote_info_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRemoteInfo {
    /// The server.
    pub server_id: String,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The server version.
    pub version: String,
    /// Always [`SERVER_REMOTE_PROTOCOL_VERSION`].
    pub protocol_version: i64,
    /// Whether authentication is required.
    pub auth_required: bool,
    /// The workspaces.
    pub workspaces: Vec<ServerRemoteWorkspaceInfo>,
    /// The compatibility manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<CompatibilityManifest>,
    /// The migration result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration: Option<ServerRemoteMigration>,
    /// The OS identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<ServerRemoteIdentity>,
    /// The capabilities.
    pub capabilities: ServerRemoteCapabilities,
}

/// The type inferred from [`server_remote_anonymous_info_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRemoteAnonymousInfo {
    /// The server version.
    pub version: String,
    /// Always [`SERVER_REMOTE_PROTOCOL_VERSION`].
    pub protocol_version: i64,
    /// Always `true`.
    pub auth_required: bool,
    /// The compatibility manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<CompatibilityManifest>,
}

/// A host capability granted by the server.
pub fn server_remote_host_capability_schema() -> Schema {
    object([
        ("capability", string().trim().min(1)),
        ("expiresAt", number().int().positive()),
    ])
    .strict()
}

/// The type inferred from [`server_remote_host_capability_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRemoteHostCapability {
    /// The capability token.
    pub capability: String,
    /// When it expires (ms since the epoch).
    pub expires_at: u64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn input_strips_unknown_keys_and_output_is_strict() {
        let value = json!({
            "serverId": "s", "version": "1.0", "protocolVersion": 1, "authRequired": false,
            "workspaces": [{"path": "/w", "extra": 1}],
            "capabilities": {"desktopContinuous": true, "websocketRpc": true},
            "future": true
        });
        let parsed = server_remote_info_schema()
            .parse(&value)
            .expect("lenient input");
        assert_eq!(parsed.get("future"), None);
        assert_eq!(parsed["workspaces"][0], json!({"path": "/w"}));
        let typed: ServerRemoteInfo = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        assert!(
            !server_remote_info_output_schema()
                .safe_parse(&value)
                .success
        );
        let mut wrong = value;
        wrong["capabilities"]["websocketRpc"] = json!(false);
        assert!(!server_remote_info_schema().safe_parse(&wrong).success);
    }

    #[test]
    fn host_capability_round_trips() {
        let value = json!({"capability": "c", "expiresAt": 5});
        let parsed = server_remote_host_capability_schema()
            .parse(&value)
            .expect("valid");
        let typed: ServerRemoteHostCapability =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }
}
