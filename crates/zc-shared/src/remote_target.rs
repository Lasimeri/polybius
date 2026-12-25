//! Port of `packages/shared/src/remoteTarget.ts`: the connection options of remote targets.
//!
//! `RemoteTarget` is a tagged enum on `kind`; the four option structs carry no `kind` field (the
//! enum writes it).

use serde::{Deserialize, Serialize};

use super::remote_asset_install_mode::RemoteAssetInstallMode;
use super::remote_resource_packages::RemoteResourcePackageSelection;

/// What a debug text says of a secret: whether it is there.
pub(crate) fn presence(secret: &Option<String>) -> &'static str {
    match secret {
        Some(_) => "present",
        None => "absent",
    }
}

/// An SSH target (`kind: "ssh"`). Its debug text says only whether the password and the
/// passphrase are there.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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

impl std::fmt::Debug for SSHConnectOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let passphrase = presence(&self.private_key_passphrase);
        f.debug_struct("SSHConnectOptions")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("ssh_config_alias", &self.ssh_config_alias)
            .field("password", &format_args!("{}", presence(&self.password)))
            .field("private_key_path", &self.private_key_path)
            .field("private_key_passphrase", &format_args!("{passphrase}"))
            .field("asset_install_mode", &self.asset_install_mode)
            .field("resource_packages", &self.resource_packages)
            .finish()
    }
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

/// A running zcode-server (`kind: "server"`). Its debug text says only whether the token is
/// there, and names the address without user name, password and query.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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

impl std::fmt::Debug for ServerConnectOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerConnectOptions")
            .field("url", &zc_net::url::address_for_message(&self.url))
            .field("name", &self.name)
            .field("token", &format_args!("{}", presence(&self.token)))
            .field("workspace_path", &self.workspace_path)
            .field("server_id", &self.server_id)
            .finish()
    }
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

    #[test]
    fn the_debug_texts_of_remote_targets_hold_no_secret() {
        let secret = "invented-secret-0123";
        let ssh = |password: Option<&str>, passphrase: Option<&str>| SSHConnectOptions {
            host: "example.com".to_string(),
            username: "root".to_string(),
            password: password.map(str::to_string),
            private_key_passphrase: passphrase.map(str::to_string),
            ..SSHConnectOptions::default()
        };
        let server = |url: String, token: Option<&str>| ServerConnectOptions {
            url,
            token: token.map(str::to_string),
            ..ServerConnectOptions::default()
        };
        let plain = "https://studio.example.com/a".to_string();
        let cases = [
            (
                "SSHConnectOptions.password",
                format!("{:?}", ssh(Some(secret), None)),
                "password: present, private_key_path: None, private_key_passphrase: absent,",
            ),
            (
                "SSHConnectOptions.private_key_passphrase",
                format!("{:?}", ssh(None, Some(secret))),
                "password: absent, private_key_path: None, private_key_passphrase: present,",
            ),
            (
                "ServerConnectOptions.token",
                format!("{:?}", server(plain, Some(secret))),
                "url: \"https://studio.example.com/a\", name: None, token: present,",
            ),
            (
                "ServerConnectOptions.url, a password",
                format!(
                    "{:?}",
                    server(format!("https://u:{secret}@example.com/a"), None)
                ),
                "url: \"https://example.com/a\", name: None, token: absent,",
            ),
            (
                "ServerConnectOptions.url, a query",
                format!(
                    "{:?}",
                    server(format!("https://example.com/a?token={secret}"), None)
                ),
                "url: \"https://example.com/a?...\", name: None, token: absent,",
            ),
            (
                "the holder RemoteTarget",
                format!("{:?}", RemoteTarget::Ssh(ssh(Some(secret), None))),
                "Ssh(SSHConnectOptions { host: \"example.com\", port: None, username: \"root\",",
            ),
        ];
        let leaking: Vec<&str> = cases
            .iter()
            .filter(|(_, text, _)| text.contains(secret))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(leaking.is_empty(), "these hold the secret: {leaking:?}");
        let misshapen: Vec<&str> = cases
            .iter()
            .filter(|(_, text, shape)| !text.contains(shape))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(misshapen.is_empty(), "not the expected form: {misshapen:?}");
    }
}
