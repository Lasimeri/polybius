//! Port of `packages/shared/src/remoteTarget.ts`: the connection options of remote targets.
//!
//! `RemoteTarget` is a tagged enum on `kind`; the four option structs carry no `kind` field (the
//! enum writes it).

use serde::{Deserialize, Serialize};

use super::remote_asset_install_mode::RemoteAssetInstallMode;
use super::remote_resource_packages::RemoteResourcePackageSelection;

/// An SSH target (`kind: "ssh"`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SSHConnectOptions {
    /// The host.
    pub host: String,
    /// The port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The user name.
    pub username: String,
    /// The alias in the SSH config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_config_alias: Option<String>,
    /// The password (connection flow only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// The private key file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_path: Option<String>,
    /// The passphrase of the private key (connection flow only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_passphrase: Option<String>,
    /// How assets reach the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_install_mode: Option<RemoteAssetInstallMode>,
    /// The legacy resource package selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_packages: Option<RemoteResourcePackageSelection>,
}

/// A WSL target (`kind: "wsl"`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WSLConnectOptions {
    /// The distribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distro: Option<String>,
    /// The user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
}

/// A Docker target (`kind: "docker"`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerConnectOptions {
    /// The container.
    pub container: String,
}

/// A running zcode-server (`kind: "server"`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerConnectOptions {
    /// The HTTP(S) or WS(S) entry of a running zcode-server.
    pub url: String,
    /// A readable name, for display only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A temporary connection credential; persisting requires turning it into a credential key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The server's default workspace path; the workspacePath of the connection flow may
    /// override it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The stable id of the remote service instance, for the workspaceIdentity authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
}

/// A remote target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum RemoteTarget {
    /// `kind: "ssh"`
    #[serde(rename = "ssh")]
    Ssh(SSHConnectOptions),
    /// `kind: "wsl"`
    #[serde(rename = "wsl")]
    Wsl(WSLConnectOptions),
    /// `kind: "docker"`
    #[serde(rename = "docker")]
    Docker(DockerConnectOptions),
    /// `kind: "server"`
    #[serde(rename = "server")]
    Server(ServerConnectOptions),
}

/// Removes the secrets that may only exist during the current connection flow, for long-lived
/// in-memory state and cross-process replies.
pub fn strip_remote_target_secrets(target: &RemoteTarget) -> RemoteTarget {
    match target {
        RemoteTarget::Ssh(options) => RemoteTarget::Ssh(SSHConnectOptions {
            password: None,
            private_key_passphrase: None,
            ..options.clone()
        }),
        RemoteTarget::Server(options) => RemoteTarget::Server(ServerConnectOptions {
            token: None,
            ..options.clone()
        }),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn stripped(value: serde_json::Value) -> String {
        let target: RemoteTarget = serde_json::from_value(value).expect("valid target");
        zc_json::stringify::stringify(&strip_remote_target_secrets(&target)).expect("serializes")
    }

    // From test/remoteSshHostKey.test.ts.
    #[test]
    fn removes_ssh_password_material() {
        assert_eq!(
            stripped(json!({
                "kind": "ssh", "host": "example.com", "port": 2222, "username": "root",
                "password": "password-secret", "privateKeyPath": "/keys/id_ed25519",
                "privateKeyPassphrase": "key-secret"
            })),
            r#"{"kind":"ssh","host":"example.com","port":2222,"username":"root","privateKeyPath":"/keys/id_ed25519"}"#
        );
    }

    #[test]
    fn removes_server_token_material() {
        assert_eq!(
            stripped(json!({
                "kind": "server", "url": "https://studio.example.com", "name": "Studio",
                "serverId": "studio", "token": "server-secret"
            })),
            r#"{"kind":"server","url":"https://studio.example.com","name":"Studio","serverId":"studio"}"#
        );
        assert_eq!(
            stripped(json!({"kind": "wsl", "distro": "Ubuntu"})),
            r#"{"kind":"wsl","distro":"Ubuntu"}"#
        );
    }
}
