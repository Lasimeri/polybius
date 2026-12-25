//! Port of `apps/zcode-cli/packages/adapters/src/mcp/network.ts` (119 lines): the environment
//! of a stdio MCP server and the fetch of the HTTP transports.
//!
//! Differences:
//! - `options.env ?? process.env` takes the environment record as a parameter: the caller reads
//!   the process environment (the port never reads it here). Node's `process.env` holds strings
//!   only, so `filterStringEnv` has nothing to drop and is the identity on an [`EnvRecord`].
//! - The default [`RunningNodePathOptions`] use this executable (`std::env::current_exe`) and
//!   `access(X_OK)`; polybius is not named `node`, so by default the PATH is left alone.
//! - `path.posix` / `path.win32` `normalize`, `basename`, `dirname`, `join` are written out here
//!   for the inputs this file gives them (read, not probed for win32).

use std::fmt;
use std::sync::Arc;

use zc_shared::node::node::without_network_capture;
use zc_shared::runtime_env::{EnvRecord, sanitize_zcode_runtime_env};

use crate::network::proxy_fetch::{
    NetworkFetch, NetworkProxyFetchOptions, create_network_proxy_fetch,
};
pub use crate::network::subprocess_env::NetworkEgressEnvPolicy;
use crate::network::subprocess_env::{NetworkEgressEnvOptions, apply_network_egress_env};

/// The options of [`build_mcp_stdio_env`] and [`create_mcp_transport_fetch`].
#[derive(Clone, Default)]
pub struct McpNetworkEnvOptions {
    /// The source environment (`process.env` in the original).
    pub env: EnvRecord,
    pub network: Option<NetworkEgressEnvPolicy>,
}

/// The names of the variables with the length of each value, and whether there is a network policy:
/// a variable can hold a key, and the policy's proxy a password.
impl fmt::Debug for McpNetworkEnvOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        struct Lengths<'a>(&'a EnvRecord);
        impl fmt::Debug for Lengths<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let mut map = f.debug_map();
                for (name, value) in self.0 {
                    map.entry(name, &format_args!("{} bytes", value.len()));
                }
                map.finish()
            }
        }
        let network = match self.network {
            Some(_) => "present",
            None => "absent",
        };
        f.debug_struct("McpNetworkEnvOptions")
            .field("env", &Lengths(&self.env))
            .field("network", &network)
            .finish()
    }
}

/// The environment of a stdio MCP server: the source without the ZCode runtime keys, with the
/// egress variables of the network policy, and the running Node directory on PATH.
pub fn build_mcp_stdio_env(options: &McpNetworkEnvOptions) -> EnvRecord {
    let mut env = sanitize_zcode_runtime_env(&options.env);
    apply_network_egress_env(
        &mut env,
        &NetworkEgressEnvOptions {
            network: options.network.clone(),
            platform: None,
            source_env: Some(options.env.clone()),
            tool_env_passthrough: None,
        },
    );
    prepend_running_node_directory(env, &RunningNodePathOptions::default_for_process())
}

/// The fetch of the HTTP transports: the proxy fetch of the network policy, run outside the
/// network capture.
pub fn create_mcp_transport_fetch(options: &McpNetworkEnvOptions) -> NetworkFetch {
    let network = options.network.clone().unwrap_or_default();
    let fetch = create_network_proxy_fetch(NetworkProxyFetchOptions {
        ca_cert_file: network.ca_cert_file,
        env: Some(options.env.clone()),
        fetch: None,
        http_proxy: network.http_proxy,
        no_proxy: network.no_proxy,
    });
    Arc::new(move |request, cancel| without_network_capture(|| fetch(request, cancel)))
}

/// What [`prepend_running_node_directory`] knows of the running runtime.
pub struct RunningNodePathOptions {
    pub exec_path: String,
    pub is_executable: Box<dyn Fn(&str) -> bool + Send + Sync>,
    /// The Node platform name (`linux`, `darwin`, `win32`).
    pub platform: String,
}

impl RunningNodePathOptions {
    /// `DEFAULT_RUNNING_NODE_PATH_OPTIONS`: this executable, `access(X_OK)`, this platform.
    pub fn default_for_process() -> Self {
        let exec_path = std::env::current_exe()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        RunningNodePathOptions {
            exec_path,
            is_executable: Box::new(is_executable_file),
            platform: crate::network::subprocess_env::node_platform().to_string(),
        }
    }
}

/// Puts the directory of the running `node` in front of PATH when PATH has no `node`.
pub fn prepend_running_node_directory(
    env: EnvRecord,
    options: &RunningNodePathOptions,
) -> EnvRecord {
    let win = options.platform == "win32";
    let delimiter = if win { ";" } else { ":" };
    let executable_name = path_basename(&options.exec_path, win).to_lowercase();
    if executable_name != "node" && executable_name != "node.exe" {
        return env;
    }

    let path_key = env
        .keys()
        .find(|key| key.to_lowercase() == "path")
        .cloned()
        .unwrap_or_else(|| "PATH".to_string());
    let current_path = env.get(&path_key).cloned().unwrap_or_default();
    let node_directory = path_dirname(&options.exec_path, win);
    let path_entries: Vec<&str> = current_path
        .split(delimiter)
        .filter(|entry| !entry.is_empty())
        .collect();
    if path_entries
        .iter()
        .any(|entry| are_path_entries_equal(entry, &node_directory, win))
    {
        return env;
    }

    let node_executable_name = if win { "node.exe" } else { "node" };
    if path_entries
        .iter()
        .any(|entry| (options.is_executable)(&path_join(entry, node_executable_name, win)))
    {
        return env;
    }

    // The remote agent is started from the server node directory under the data root, but
    // the PATH of the login environment does not contain that directory, so the standard
    // `command: "node"` of a plugin manifest cannot start the MCP server. Reusing the Node
    // directory of the running agent keeps plugin configuration portable across local, SSH,
    // WSL and Docker, without overriding environment the plugin set explicitly.
    let value = if current_path.is_empty() {
        node_directory
    } else {
        format!("{node_directory}{delimiter}{current_path}")
    };
    let mut env = env;
    env.insert(path_key, value);
    env
}

fn are_path_entries_equal(left: &str, right: &str, win: bool) -> bool {
    let normalize = |value: &str| {
        let normalized = path_normalize(value, win);
        if win {
            normalized.to_lowercase()
        } else {
            normalized
        }
    };
    normalize(left) == normalize(right)
}

fn is_executable_file(path: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    // access(X_OK): an existing entry with an execute bit (directories included).
    std::fs::metadata(path)
        .map(|meta| meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn is_sep(c: char, win: bool) -> bool {
    c == '/' || (win && c == '\\')
}

fn path_basename(path: &str, win: bool) -> String {
    let trimmed = path.trim_end_matches(|c| is_sep(c, win));
    match trimmed.rfind(|c| is_sep(c, win)) {
        Some(index) => trimmed[index + 1..].to_string(),
        None => trimmed.to_string(),
    }
}

fn path_dirname(path: &str, win: bool) -> String {
    let trimmed = path.trim_end_matches(|c| is_sep(c, win));
    match trimmed.rfind(|c| is_sep(c, win)) {
        Some(0) => path[..1].to_string(),
        Some(index) => trimmed[..index].to_string(),
        None => ".".to_string(),
    }
}

fn path_join(left: &str, right: &str, win: bool) -> String {
    let sep = if win { "\\" } else { "/" };
    path_normalize(&format!("{left}{sep}{right}"), win)
}

/// `path.posix.normalize` (and the separator handling of `path.win32.normalize`).
fn path_normalize(path: &str, win: bool) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let absolute = path.starts_with(|c| is_sep(c, win));
    let trailing = path.ends_with(|c| is_sep(c, win));
    let mut parts: Vec<&str> = Vec::new();
    for segment in path.split(|c| is_sep(c, win)) {
        match segment {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let sep = if win { "\\" } else { "/" };
    let mut out = parts.join(sep);
    if out.is_empty() && !absolute {
        out.push('.');
    }
    if trailing && !out.is_empty() {
        out.push_str(sep);
    }
    if absolute { format!("{sep}{out}") } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: &str = include_str!("../../../../lanes/t22/leaves_probe.out");

    fn record(json: &str) -> EnvRecord {
        let value: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(json).expect("probe rows are JSON objects");
        value
            .into_iter()
            .map(|(k, v)| (k, v.as_str().unwrap_or_default().to_string()))
            .collect()
    }

    #[test]
    fn the_debug_text_of_the_options_holds_no_value() {
        let options = McpNetworkEnvOptions {
            env: record(r#"{"API_KEY":"invented-key","HOME":"/h"}"#),
            network: Some(NetworkEgressEnvPolicy {
                http_proxy: Some("http://u:invented-password@h.test".to_string()),
                ..NetworkEgressEnvPolicy::default()
            }),
        };
        let text = format!("{options:?}");
        let leaks: Vec<&str> = [
            ("invented-key", "a variable's value"),
            ("invented-password", "the password of the proxy"),
        ]
        .into_iter()
        .filter(|(word, _)| text.contains(word))
        .map(|(_, what)| what)
        .collect();
        assert!(leaks.is_empty(), "the text holds {leaks:?}");
        assert!(
            text == r#"McpNetworkEnvOptions { env: {"API_KEY": 12 bytes, "HOME": 2 bytes}, network: "present" }"#,
            "the text is not the names with their lengths and the network as present"
        );
        assert!(
            format!("{:?}", McpNetworkEnvOptions::default()).ends_with(r#"network: "absent" }"#)
        );
    }

    #[test]
    fn prepend_running_node_directory_matches_probe() {
        let cases = [
            ("not node", r#"{"PATH":"/usr/bin"}"#, "/usr/bin/bun"),
            (
                "already there",
                r#"{"PATH":"/usr/bin:/n/bin"}"#,
                "/n/bin/node",
            ),
            (
                "already there unnormalized",
                r#"{"PATH":"/usr/bin:/n/bin/"}"#,
                "/n/bin/node",
            ),
            (
                "other node on path",
                r#"{"PATH":"/x:/usr/bin"}"#,
                "/n/bin/node",
            ),
            ("prepend", r#"{"PATH":"/usr/bin"}"#, "/n/bin/node"),
            ("empty path", r#"{"HOME":"/h"}"#, "/n/bin/node"),
            ("lowercase key", r#"{"Path":"/usr/bin"}"#, "/n/bin/node"),
            ("empty entries", r#"{"PATH":"::/usr/bin:"}"#, "/n/bin/node"),
            ("upper NODE", r#"{"PATH":"/usr/bin"}"#, "/n/bin/NODE"),
            (
                "node.exe on linux",
                r#"{"PATH":"/usr/bin"}"#,
                "/n/bin/node.exe",
            ),
        ];
        let mut equal = 0;
        for (name, env, exec_path) in cases {
            let options = RunningNodePathOptions {
                exec_path: exec_path.to_string(),
                is_executable: Box::new(|p| p == "/opt/a/node" || p == "/x/node"),
                platform: "linux".to_string(),
            };
            let out = prepend_running_node_directory(record(env), &options);
            let prefix = format!("network\t{name}\t");
            let line = PROBE
                .lines()
                .find(|line| line.starts_with(&prefix))
                .expect("every case has a probe row");
            assert_eq!(out, record(&line[prefix.len()..]), "{name}");
            equal += 1;
        }
        assert_eq!(equal, 10);
    }

    #[test]
    fn normalize_keeps_trailing_separator() {
        assert_eq!(path_normalize("/n/bin/", false), "/n/bin/");
        assert_eq!(path_normalize("/a/./b/../c", false), "/a/c");
        assert_eq!(path_dirname("/node", false), "/");
    }
}
