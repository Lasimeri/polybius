//! Port of `packages/shared/src/remote-workspace-identity.ts`: building and parsing remote
//! workspace identities (the Workspace Identity rule: building and parsing must reuse these
//! tools; business code never joins or splits the format by hand).
//!
//! The format contract (the dual of `buildRemoteWorkspaceIdentity` in
//! packages/ui/src/lib/remoteWorkspaceHistory.ts):
//!   `remote:ssh:<host>:<port>:<username>:<posixPath>`
//!   `remote:wsl:<distro>[:<user>]:<posixPath>`
//!   `remote:docker:<container>:<posixPath>`
//! The path segment is normalized (separators become `/`, edge slashes are trimmed, empty
//! becomes `/`), so it always starts with `/`; authority segments contain no `/` (the host is
//! lower case, the port numeric, docker container and WSL distro names contain neither `:` nor
//! `/`). Consumer: the workspaceId of CLI v4 createSession (in a remote pane workspaceKey is the
//! identity) must recover the real workspacePath as the session's working directory.

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;
use zc_net::url::Url;

use crate::errors::SharedError;
use crate::remote_target::{RemoteTarget, ServerConnectOptions};

/// The kind of a remote workspace identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteWorkspaceIdentityKind {
    /// `"ssh"`
    Ssh,
    /// `"wsl"`
    Wsl,
    /// `"docker"`
    Docker,
    /// `"server"`
    Server,
}

/// A parsed identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedRemoteWorkspaceIdentity {
    /// The kind.
    pub kind: RemoteWorkspaceIdentityKind,
    /// The stable source server id when the kind is server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_server_id: Option<String>,
    /// The real remote path (normalized posix form).
    pub workspace_path: String,
}

const REMOTE_IDENTITY_PREFIX: &str = "remote:";

/// The required authority segments (not counting the kind): ssh = host / port / username, the
/// other remote kinds one segment.
fn authority_segments(kind: RemoteWorkspaceIdentityKind) -> usize {
    match kind {
        RemoteWorkspaceIdentityKind::Ssh => 3,
        RemoteWorkspaceIdentityKind::Wsl
        | RemoteWorkspaceIdentityKind::Docker
        | RemoteWorkspaceIdentityKind::Server => 1,
    }
}

fn parse_kind(value: &str) -> Option<RemoteWorkspaceIdentityKind> {
    match value {
        "ssh" => Some(RemoteWorkspaceIdentityKind::Ssh),
        "wsl" => Some(RemoteWorkspaceIdentityKind::Wsl),
        "docker" => Some(RemoteWorkspaceIdentityKind::Docker),
        "server" => Some(RemoteWorkspaceIdentityKind::Server),
        _ => None,
    }
}

fn normalize_workspace_path_for_identity(workspace_path: &str) -> String {
    let mut normalized = String::with_capacity(workspace_path.len());
    for c in workspace_path.chars() {
        let c = if c == '\\' { '/' } else { c };
        if c == '/' && normalized.ends_with('/') {
            continue;
        }
        normalized.push(c);
    }
    format!("/{}", normalized.trim_matches('/'))
}

fn trimmed(value: Option<&str>) -> Option<&str> {
    value
        .map(|value| value.trim_matches(is_js_whitespace))
        .filter(|value| !value.is_empty())
}

fn resolve_server_identity_id(target: &ServerConnectOptions) -> String {
    if let Some(explicit) =
        trimmed(target.server_id.as_deref()).or_else(|| trimmed(target.name.as_deref()))
    {
        return explicit.to_owned();
    }
    let url = target.url.trim_matches(is_js_whitespace);
    Url::parse(url).map_or_else(|_| url.to_owned(), |parsed| parsed.host())
}

fn normalize_server_id_for_identity(server_id: &str) -> Result<String, SharedError> {
    let lowered = server_id.trim_matches(is_js_whitespace).to_lowercase();
    // `.replace(/[^a-z0-9._-]+/g, "-")`
    let mut replaced = String::with_capacity(lowered.len());
    let mut in_run = false;
    for c in lowered.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-') {
            replaced.push(c);
            in_run = false;
        } else if !in_run {
            replaced.push('-');
            in_run = true;
        }
    }
    let normalized = replaced.trim_matches('-');
    if normalized.is_empty() {
        return Err(SharedError::message(
            "serverId must contain at least one identity-safe character",
        ));
    }
    Ok(normalized.to_owned())
}

/// The options of [`build_server_remote_workspace_identity`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildServerRemoteWorkspaceIdentityOptions {
    /// The source server id.
    pub server_id: String,
    /// The workspace path.
    pub workspace_path: String,
}

/// `remote:server:<normalized server id>:<normalized path>`.
pub fn build_server_remote_workspace_identity(
    options: &BuildServerRemoteWorkspaceIdentityOptions,
) -> Result<String, SharedError> {
    let server_id = normalize_server_id_for_identity(&options.server_id)?;
    let workspace_path = normalize_workspace_path_for_identity(&options.workspace_path);
    Ok(format!(
        "{REMOTE_IDENTITY_PREFIX}server:{server_id}:{workspace_path}"
    ))
}

/// Builds a remote workspace identity. Host, main and UI must not join the authority
/// themselves; `workspace_path` is only normalized here for the identity key, real I/O keeps
/// the caller's original path.
pub fn build_remote_workspace_identity(
    workspace_path: &str,
    target: &RemoteTarget,
) -> Result<String, SharedError> {
    let normalized_path = normalize_workspace_path_for_identity(workspace_path);
    Ok(match target {
        RemoteTarget::Ssh(options) => format!(
            "remote:ssh:{}:{}:{}:{normalized_path}",
            options.host.trim_matches(is_js_whitespace).to_lowercase(),
            options.port.unwrap_or(22),
            options.username.trim_matches(is_js_whitespace)
        ),
        RemoteTarget::Wsl(options) => {
            let distro = trimmed(options.distro.as_deref()).unwrap_or("default");
            match trimmed(options.user.as_deref()) {
                Some(user) => format!("remote:wsl:{distro}:{user}:{normalized_path}"),
                None => format!("remote:wsl:{distro}:{normalized_path}"),
            }
        }
        RemoteTarget::Docker(options) => {
            format!("remote:docker:{}:{normalized_path}", options.container)
        }
        RemoteTarget::Server(options) => {
            build_server_remote_workspace_identity(&BuildServerRemoteWorkspaceIdentityOptions {
                server_id: resolve_server_identity_id(options),
                workspace_path: normalized_path,
            })?
        }
    })
}

/// Parses a remote workspace identity; `None` for invalid or non-remote identities (the caller
/// falls back to treating it as a local workspace path). Only the workspace path is extracted:
/// authority details (host, port, ...) mean nothing to the consumer (the CLI runs on the remote
/// machine) and are not exposed.
pub fn parse_remote_workspace_identity(identity: &str) -> Option<ParsedRemoteWorkspaceIdentity> {
    let rest = identity.strip_prefix(REMOTE_IDENTITY_PREFIX)?;
    let kind_end = rest.find(':').filter(|end| *end > 0)?;
    let kind = parse_kind(&rest[..kind_end])?;
    // The authority is consumed segment by segment; the path may contain `:` (posix allows it),
    // so it cannot be split as a whole: after the segments the whole remainder is the path.
    let mut cursor = kind_end + 1;
    let mut source_server_id: Option<String> = None;
    for index in 0..authority_segments(kind) {
        let next = rest[cursor..].find(':').map(|offset| cursor + offset)?;
        if next <= cursor {
            return None;
        }
        if kind == RemoteWorkspaceIdentityKind::Server && index == 0 {
            source_server_id = Some(rest[cursor..next].to_owned());
        }
        cursor = next + 1;
    }
    // The WSL identity gained an optional user segment to tell the default user from an
    // explicit one; the old parser still consumed only the distro, so the user was taken for
    // the path and the whole identity failed to parse. Remote paths must start with `/`, which
    // tells the legacy format without a user from the explicit user format unambiguously.
    if kind == RemoteWorkspaceIdentityKind::Wsl && !rest[cursor..].starts_with('/') {
        let user_end = rest[cursor..].find(':').map(|offset| cursor + offset)?;
        if user_end <= cursor {
            return None;
        }
        cursor = user_end + 1;
    }
    let workspace_path = &rest[cursor..];
    if !workspace_path.starts_with('/') {
        return None;
    }
    Some(ParsedRemoteWorkspaceIdentity {
        kind,
        source_server_id: source_server_id.filter(|id| !id.is_empty()),
        workspace_path: workspace_path.to_owned(),
    })
}

/// Whether the identity is a remote workspace identity (parsable by
/// [`parse_remote_workspace_identity`]).
pub fn is_remote_workspace_identity(identity: &str) -> bool {
    parse_remote_workspace_identity(identity).is_some()
}

/// The host identity of a virtual project; only this identity module trims the path, business
/// layers must not split the authority themselves.
pub fn remote_host_id_from_workspace_identity(identity: &str) -> Option<String> {
    let parsed = parse_remote_workspace_identity(identity)?;
    Some(identity[..identity.len() - (parsed.workspace_path.len() + 1)].to_owned())
}

/// Builds a directory identity from a registered host identity, without letting business
/// modules join or parse the authority.
pub fn build_remote_host_workspace_identity(
    host_id: &str,
    workspace_path: &str,
) -> Result<String, SharedError> {
    let identity = format!(
        "{host_id}:{}",
        normalize_workspace_path_for_identity(workspace_path)
    );
    if remote_host_id_from_workspace_identity(&identity).as_deref() != Some(host_id) {
        return Err(SharedError::message("Invalid remote host identity"));
    }
    Ok(identity)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn target(value: serde_json::Value) -> RemoteTarget {
        serde_json::from_value(value).expect("a remote target")
    }

    fn parsed(
        kind: RemoteWorkspaceIdentityKind,
        path: &str,
    ) -> Option<ParsedRemoteWorkspaceIdentity> {
        Some(ParsedRemoteWorkspaceIdentity {
            kind,
            source_server_id: None,
            workspace_path: path.to_owned(),
        })
    }

    // From test/remoteWorkspaceIdentity.test.ts.
    #[test]
    fn builds_every_kind() {
        let cases = [
            (
                json!({"kind": "ssh", "host": "DEV.INTERNAL", "port": 22, "username": "developer"}),
                "remote:ssh:dev.internal:22:developer:/work/demo",
            ),
            (
                json!({"kind": "wsl", "distro": "Ubuntu", "user": "dev"}),
                "remote:wsl:Ubuntu:dev:/work/demo",
            ),
            (
                json!({"kind": "docker", "container": "demo"}),
                "remote:docker:demo:/work/demo",
            ),
            (
                json!({"kind": "server", "url": "https://remote.example.com/ws", "serverId": "Server A"}),
                "remote:server:server-a:/work/demo",
            ),
        ];
        for (value, expected) in cases {
            assert_eq!(
                build_remote_workspace_identity("/work/demo", &target(value)).expect("built"),
                expected
            );
        }
        assert_eq!(
            build_remote_workspace_identity(
                "C:\\\\work\\demo\\",
                &target(json!({"kind": "server",
                "url": "https://Remote.Example.com:8443/ws"}))
            )
            .expect("built"),
            "remote:server:remote.example.com-8443:/C:/work/demo"
        );
    }

    #[test]
    fn parses_identities() {
        use RemoteWorkspaceIdentityKind as K;
        assert_eq!(
            parse_remote_workspace_identity("remote:ssh:dev.example.com:22:root:/srv/app"),
            parsed(K::Ssh, "/srv/app")
        );
        assert_eq!(
            parse_remote_workspace_identity("remote:ssh:host:2222:dev:/data/a:b"),
            parsed(K::Ssh, "/data/a:b")
        );
        assert_eq!(
            parse_remote_workspace_identity("remote:wsl:Ubuntu-22.04:/home/dev/ws"),
            parsed(K::Wsl, "/home/dev/ws")
        );
        assert_eq!(
            parse_remote_workspace_identity("remote:wsl:Ubuntu:dev:/home/dev/ws"),
            parsed(K::Wsl, "/home/dev/ws")
        );
        assert_eq!(
            parse_remote_workspace_identity("remote:docker:my-container:/workspace"),
            parsed(K::Docker, "/workspace")
        );
        assert_eq!(
            parse_remote_workspace_identity("remote:server:srv-1:/w"),
            Some(ParsedRemoteWorkspaceIdentity {
                kind: K::Server,
                source_server_id: Some("srv-1".to_owned()),
                workspace_path: "/w".to_owned(),
            })
        );
        for bad in [
            "/local/path",
            "remote:",
            "remote:ftp:x:/a",
            "remote:ssh:host:22:/a",
            "remote:docker::/a",
        ] {
            assert_eq!(parse_remote_workspace_identity(bad), None, "{bad}");
        }
    }

    #[test]
    fn host_ids_round_trip() {
        let identity = "remote:ssh:host:22:dev:/data/a:b";
        assert_eq!(
            remote_host_id_from_workspace_identity(identity).as_deref(),
            Some("remote:ssh:host:22:dev")
        );
        assert_eq!(
            build_remote_host_workspace_identity("remote:ssh:host:22:dev", "/other")
                .expect("built"),
            "remote:ssh:host:22:dev:/other"
        );
        assert!(build_remote_host_workspace_identity("local", "/x").is_err());
        assert!(is_remote_workspace_identity(identity));
    }
}
