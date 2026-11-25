//! Port of `packages/shared/src/remoteSshHostKey.ts`: the shared identity key of an SSH remote
//! host inside a window.
//!
//! Differences from the TypeScript: the target union (`SSHConnectOptions | Extract<
//! RemoteTargetSnapshot, { kind: "ssh" }>`) is the borrowed enum [`SshRemoteHostKeyTarget`];
//! `trim()` uses the JavaScript whitespace set; the regular expressions are matched by hand
//! (they only test ASCII prefixes).

use serde_json::json;
use zc_json::number::is_js_whitespace;

use crate::protocol::SSHRemoteTargetSnapshot;
use crate::remote_target::SSHConnectOptions;

/// An SSH target whose host key is built: connection options or a persisted snapshot.
#[derive(Debug, Clone, Copy)]
pub enum SshRemoteHostKeyTarget<'a> {
    /// Connection options (may carry a password).
    Options(&'a SSHConnectOptions),
    /// A persisted snapshot (may carry a password credential key).
    Snapshot(&'a SSHRemoteTargetSnapshot),
}

impl SshRemoteHostKeyTarget<'_> {
    fn host(&self) -> &str {
        match self {
            SshRemoteHostKeyTarget::Options(target) => &target.host,
            SshRemoteHostKeyTarget::Snapshot(target) => &target.host,
        }
    }

    fn port(&self) -> Option<u16> {
        match self {
            SshRemoteHostKeyTarget::Options(target) => target.port,
            SshRemoteHostKeyTarget::Snapshot(target) => target.port,
        }
    }

    fn username(&self) -> &str {
        match self {
            SshRemoteHostKeyTarget::Options(target) => &target.username,
            SshRemoteHostKeyTarget::Snapshot(target) => &target.username,
        }
    }

    fn private_key_path(&self) -> Option<&str> {
        match self {
            SshRemoteHostKeyTarget::Options(target) => target.private_key_path.as_deref(),
            SshRemoteHostKeyTarget::Snapshot(target) => target.private_key_path.as_deref(),
        }
    }
}

struct PrivateKeyPathRoot {
    prefix: String,
    body: String,
    blocks_parent_traversal: bool,
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// `.` of a JavaScript regular expression without the `s` flag: anything but a line terminator.
fn has_no_line_terminator(text: &str) -> bool {
    !text.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// `/^([A-Z]:)(rest)/`: the drive prefix (`C:`) and the rest, for an uppercase ASCII drive.
fn split_drive(value: &str) -> Option<(&str, &str)> {
    let bytes = value.as_bytes();
    (bytes.len() >= 2 && bytes[0].is_ascii_uppercase() && bytes[1] == b':')
        .then(|| (&value[..2], &value[2..]))
}

fn split_private_key_path_root(value: &str) -> PrivateKeyPathRoot {
    if let Some((drive, rest)) = split_drive(value)
        && let Some(body) = rest.strip_prefix('/')
        && has_no_line_terminator(body)
    {
        return PrivateKeyPathRoot {
            prefix: format!("{drive}/"),
            body: body.to_string(),
            blocks_parent_traversal: true,
        };
    }

    if let Some(rest) = value.strip_prefix("//") {
        let segments: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if segments.len() >= 2 {
            return PrivateKeyPathRoot {
                prefix: format!("//{}/{}/", segments[0], segments[1]),
                body: segments[2..].join("/"),
                blocks_parent_traversal: true,
            };
        }
        return PrivateKeyPathRoot {
            prefix: "//".to_string(),
            body: segments.join("/"),
            blocks_parent_traversal: true,
        };
    }

    if value.starts_with('/') {
        return PrivateKeyPathRoot {
            prefix: "/".to_string(),
            body: value.trim_start_matches('/').to_string(),
            blocks_parent_traversal: true,
        };
    }

    if let Some(body) = value.strip_prefix("~/") {
        return PrivateKeyPathRoot {
            prefix: "~/".to_string(),
            body: body.to_string(),
            blocks_parent_traversal: false,
        };
    }

    if let Some((drive, rest)) = split_drive(value)
        && has_no_line_terminator(rest)
    {
        return PrivateKeyPathRoot {
            prefix: drive.to_string(),
            body: rest.to_string(),
            blocks_parent_traversal: false,
        };
    }

    PrivateKeyPathRoot {
        prefix: String::new(),
        body: value.to_string(),
        blocks_parent_traversal: false,
    }
}

fn normalize_private_key_path(value: Option<&str>) -> String {
    let trimmed = value.map(js_trim).unwrap_or("");
    if trimmed.is_empty() {
        return String::new();
    }
    let normalized_separators = trimmed.replace('\\', "/");
    // `/^([a-z]):/i`: an ASCII drive letter becomes uppercase.
    let bytes = normalized_separators.as_bytes();
    let drive_normalized = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
    {
        format!(
            "{}{}",
            char::from(bytes[0].to_ascii_uppercase()),
            &normalized_separators[1..]
        )
    } else {
        normalized_separators
    };
    let root = split_private_key_path_root(&drive_normalized);
    let mut segments: Vec<&str> = Vec::new();
    for segment in root.body.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            if segments.last().is_some_and(|last| *last != "..") {
                segments.pop();
                continue;
            }
            // Drive letters, UNC shares and the POSIX root are not ordinary segments, and `..`
            // cannot pop the root; relative paths and `~` cannot be evaluated safely on the
            // browser side, so the unresolved parent segment stays to avoid wrong reuse.
            if root.blocks_parent_traversal {
                continue;
            }
            segments.push(segment);
            continue;
        }
        segments.push(segment);
    }
    let joined = format!("{}{}", root.prefix, segments.join("/"));
    if joined.is_empty() {
        root.prefix
    } else {
        joined
    }
}

fn resolve_ssh_auth_kind(target: &SshRemoteHostKeyTarget<'_>) -> &'static str {
    if target
        .private_key_path()
        .is_some_and(|path| !js_trim(path).is_empty())
    {
        return "private-key";
    }
    let password = match target {
        SshRemoteHostKeyTarget::Options(options) => options.password.is_some(),
        SshRemoteHostKeyTarget::Snapshot(snapshot) => snapshot
            .password_credential_key
            .as_deref()
            .is_some_and(|key| !js_trim(key).is_empty()),
    };
    if password { "password" } else { "agent" }
}

/// Builds the shared identity of an SSH remote host inside a window. Passwords and private key
/// passphrases are only for connecting and never enter the shared key or logs.
pub fn build_ssh_remote_host_key(target: SshRemoteHostKeyTarget<'_>) -> String {
    zc_json::stringify::to_string(&json!([
        "ssh:v1",
        js_trim(target.host()).to_lowercase(),
        target.port().unwrap_or(22),
        js_trim(target.username()),
        resolve_ssh_auth_kind(&target),
        normalize_private_key_path(target.private_key_path()),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::SshRemoteTargetKind;

    fn snapshot(host: &str, username: &str, key: Option<&str>) -> SSHRemoteTargetSnapshot {
        SSHRemoteTargetSnapshot {
            kind: SshRemoteTargetKind::Value,
            host: host.to_string(),
            port: None,
            username: username.to_string(),
            ssh_config_alias: None,
            private_key_path: key.map(str::to_string),
            asset_install_mode: None,
            resource_packages: None,
            password_credential_key: None,
            private_key_passphrase_credential_key: None,
        }
    }

    fn key_of(host: &str, username: &str, path: Option<&str>) -> String {
        build_ssh_remote_host_key(SshRemoteHostKeyTarget::Snapshot(&snapshot(
            host, username, path,
        )))
    }

    fn options(username: &str, password: Option<&str>, key: Option<&str>) -> SSHConnectOptions {
        SSHConnectOptions {
            host: "example.com".to_string(),
            username: username.to_string(),
            password: password.map(str::to_string),
            private_key_path: key.map(str::to_string),
            ..SSHConnectOptions::default()
        }
    }

    #[test]
    fn normalizes_host_port_and_key_path_without_the_filesystem() {
        let mut explicit = snapshot("mac-studio", "root", Some("C:/Users/me/.ssh/id_ed25519"));
        explicit.port = Some(22);
        assert_eq!(
            key_of(
                " Mac-Studio ",
                " root ",
                Some(" c:\\Users\\me\\.ssh\\..\\.ssh\\id_ed25519\\ ")
            ),
            build_ssh_remote_host_key(SshRemoteHostKeyTarget::Snapshot(&explicit))
        );
        assert_eq!(
            key_of("mac-studio", "root", Some("C:/Users/me/.ssh/id_ed25519")),
            r#"["ssh:v1","mac-studio",22,"root","private-key","C:/Users/me/.ssh/id_ed25519"]"#
        );
    }

    #[test]
    fn roots_are_not_removed_by_parent_segments() {
        let k = |path: &str| key_of("example.com", "root", Some(path));
        assert_eq!(k(r"C:\..\keys"), k(r"C:\keys"));
        assert_ne!(k(r"C:\..\keys"), k("keys"));
        assert_eq!(k(r"\\server\share\..\keys"), k(r"\\server\share\keys"));
        assert_eq!(k("/../keys"), k("/keys"));
    }

    #[test]
    fn unresolvable_parent_segments_are_kept() {
        let k = |path: &str| key_of("example.com", "root", Some(path));
        assert_ne!(k("~/../keys"), k("keys"));
        assert_eq!(k("a/../../keys"), k("../keys"));
    }

    #[test]
    fn secrets_never_enter_the_key() {
        let first = options("Alice", Some("first-secret"), None);
        let second = options("Alice", Some("second-secret"), None);
        assert_eq!(
            build_ssh_remote_host_key(SshRemoteHostKeyTarget::Options(&first)),
            build_ssh_remote_host_key(SshRemoteHostKeyTarget::Options(&second))
        );
        let mut with_passphrase = options("Alice", None, Some("~/.ssh/id_ed25519"));
        with_passphrase.private_key_passphrase = Some("first-secret".to_string());
        let mut other_passphrase = with_passphrase.clone();
        other_passphrase.private_key_passphrase = Some("second-secret".to_string());
        assert_eq!(
            build_ssh_remote_host_key(SshRemoteHostKeyTarget::Options(&with_passphrase)),
            build_ssh_remote_host_key(SshRemoteHostKeyTarget::Options(&other_passphrase))
        );
    }

    #[test]
    fn auth_kind_username_case_and_key_identity_stay_distinct() {
        let base = options("Alice", None, None);
        let with_password = options("Alice", Some("secret"), None);
        let lower = options("alice", None, None);
        let key = |target: &SSHConnectOptions| {
            build_ssh_remote_host_key(SshRemoteHostKeyTarget::Options(target))
        };
        assert_ne!(key(&with_password), key(&base));
        assert_ne!(key(&lower), key(&base));
        assert_ne!(
            key(&options("Alice", None, Some("/keys/a"))),
            key(&options("Alice", None, Some("/keys/b")))
        );
    }

    #[test]
    fn a_persisted_credential_reference_means_password_auth() {
        let mut persisted = snapshot("example.com", "root", None);
        persisted.password_credential_key = Some("remote-workspace:one:password".to_string());
        let with_password = options("root", Some("secret"), None);
        assert_eq!(
            build_ssh_remote_host_key(SshRemoteHostKeyTarget::Snapshot(&persisted)),
            build_ssh_remote_host_key(SshRemoteHostKeyTarget::Options(&with_password))
        );
    }
}
