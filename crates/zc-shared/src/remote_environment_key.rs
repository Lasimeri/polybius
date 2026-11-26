//! Port of `packages/shared/src/remoteEnvironmentKey.ts`: the stable identity of a remote
//! environment.
//!
//! `parsed.protocol = "http:"` (from `ws:`, and `https:` from `wss:`) is done by rewriting the
//! scheme and parsing again: `zc_net::url::Url` has no scheme setter, and both pairs share
//! their default ports, so the result is the same URL.

use zc_json::number::is_js_whitespace;
use zc_net::url::Url;

use crate::remote_ssh_host_key::{SshRemoteHostKeyTarget, build_ssh_remote_host_key};
use crate::remote_target::RemoteTarget;

fn trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// The stable identity of environment-level state such as Provider Provisioning; it must never
/// be mixed up with workspace / session identities.
pub fn build_remote_environment_key(target: &RemoteTarget) -> String {
    match target {
        RemoteTarget::Ssh(options) => format!(
            "ssh:{}",
            build_ssh_remote_host_key(SshRemoteHostKeyTarget::Options(options))
        ),
        RemoteTarget::Wsl(options) => {
            let distro = options.distro.as_deref().map(trim).unwrap_or("");
            let user = options.user.as_deref().map(trim).unwrap_or("");
            format!(
                "wsl:{}\0{}",
                if distro.is_empty() {
                    "<default>"
                } else {
                    distro
                },
                if user.is_empty() { "<default>" } else { user }
            )
        }
        RemoteTarget::Docker(options) => format!("docker:{}", trim(&options.container)),
        RemoteTarget::Server(options) => {
            let server_id = options.server_id.as_deref().map(trim).unwrap_or("");
            if server_id.is_empty() {
                format!("server:{}", normalize_server_endpoint(&options.url))
            } else {
                format!("server:{server_id}")
            }
        }
    }
}

fn normalize_server_endpoint(url: &str) -> String {
    let fallback = || trim(url).trim_end_matches('/').to_owned();
    let Ok(parsed) = Url::parse(trim(url)) else {
        return fallback();
    };
    let replacement = match parsed.scheme() {
        "ws" => Some("http"),
        "wss" => Some("https"),
        _ => None,
    };
    let mut parsed = match replacement {
        Some(scheme) => {
            let href = parsed.href();
            let rest = &href[parsed.scheme().len()..];
            match Url::parse(&format!("{scheme}{rest}")) {
                Ok(rewritten) => rewritten,
                Err(_) => return fallback(),
            }
        }
        None => parsed,
    };
    parsed.set_fragment(None);
    parsed.set_query(None);
    let path = parsed.pathname().trim_end_matches('/').to_owned();
    let new_path = match path.strip_suffix("/ws") {
        Some(stripped) if !stripped.is_empty() => stripped.to_owned(),
        Some(_) => "/".to_owned(),
        None if path.is_empty() => "/".to_owned(),
        None => path,
    };
    parsed.set_path(&new_path);
    let href = parsed.href();
    href.strip_suffix('/').map(str::to_owned).unwrap_or(href)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn target(value: serde_json::Value) -> RemoteTarget {
        serde_json::from_value(value).expect("a remote target")
    }

    // From test/remoteEnvironmentKey.test.ts.
    #[test]
    fn normalizes_every_target_kind() {
        assert_eq!(
            build_remote_environment_key(&target(
                json!({"kind": "ssh", "host": "EXAMPLE.COM", "username": "dev"})
            )),
            build_remote_environment_key(&target(
                json!({"kind": "ssh", "host": "example.com", "port": 22, "username": "dev"})
            ))
        );
        assert_eq!(
            build_remote_environment_key(&target(
                json!({"kind": "wsl", "distro": " Ubuntu ", "user": "dev"})
            )),
            "wsl:Ubuntu\0dev"
        );
        assert_eq!(
            build_remote_environment_key(&target(
                json!({"kind": "docker", "container": " zcode-dev "})
            )),
            "docker:zcode-dev"
        );
        assert_eq!(
            build_remote_environment_key(&target(
                json!({"kind": "server", "url": "wss://host.example/ws?token=x"})
            )),
            "server:https://host.example"
        );
        assert_eq!(
            build_remote_environment_key(&target(
                json!({"kind": "server", "serverId": "srv-1", "url": "https://ignored"})
            )),
            "server:srv-1"
        );
    }

    #[test]
    fn server_endpoints_keep_meaningful_paths() {
        let cases = [
            ("ws://h:8080/a/ws/", "http://h:8080/a"),
            ("https://h/base//", "https://h/base"),
            ("not a url//", "not a url"),
            ("wsl:Ubuntu", "wsl:Ubuntu"),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_server_endpoint(input), expected, "{input}");
        }
    }
}
