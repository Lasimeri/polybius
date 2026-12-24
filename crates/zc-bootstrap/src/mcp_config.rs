//! Port of `apps/zcode-cli/packages/bootstrap/src/mcp-config.ts` (218 lines): the MCP server
//! configuration seen by the runtime.
//!
//! Differences from the TypeScript:
//! - The broker socket and refresh marker the original reads from `process.env` come from the
//!   `env` parameter of [`omit_mcp_servers`] (the captured credentials of
//!   `zc_shared::runtime_env` are still read first, as in the original).
//! - `configuredServers[name] === config` (object identity) is value equality: a user or
//!   project override whose value equals the plugin's configuration keeps the plugin's
//!   authority, where the original drops it.

use std::collections::BTreeSet;

use serde_json::Value;
use zc_contracts::interfaces::mcp_port::{
    McpPort, McpServerConfig, McpServerStatus, McpServerStatusKind, McpServerTransportType,
    McpStdioServerConfig,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::shared::JsRecord;
use zc_rt::{Clock, SystemClock};
use zc_shared::mcp::{
    ZCODE_CUA_OFFICIAL_PLUGIN_ID, ZCODE_PLUGIN_ID_ENV_KEY, is_zcode_cua_mcp_command,
    is_zcode_cua_mcp_package_arg,
};
use zc_shared::runtime_env::{
    EnvRecord, ZCODE_CUA_BROKER_SOCKET_ENV_KEY, ZCODE_CUA_NODE_REPL_HOST_ENV_KEY,
    ZCODE_CUA_PLUGIN_AUTHORITY_ENV_KEY, get_captured_zcode_cua_broker_credentials,
};
use zc_shared::zcode_protocol::index::McpServerFailureKind;

pub use zc_shared::runtime_env::ZCODE_CUA_BROKER_SOCKET_ENV_KEY as ZCODE_CUA_BROKER_SOCKET_ENV;

/// Kept for old diagnostic scripts; the migrated configuration path never starts a separate
/// CUA MCP from it.
pub const ZCODE_CUA_BROKER_UNAVAILABLE_ENV: &str = "ZCODE_CUA_PERMISSION_BROKER_UNAVAILABLE";

const NODE_REPL_SERVER_NAME: &str = "node_repl";
const REFRESH_MARKER_ENV: &str = "ZCODE_CUA_PERMISSION_BROKER_REFRESH_MARKER";

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

/// The CLI entry clears the broker credentials first; the trusted configuration of the shared
/// node_repl restores them from the in-process captured snapshot. The captured value wins: a
/// stale socket left in the environment never overrides the trusted snapshot.
fn resolve_zcode_cua_broker_socket(env: &EnvRecord) -> Option<String> {
    get_captured_zcode_cua_broker_credentials()
        .socket
        .filter(|socket| !socket.is_empty())
        .or_else(|| {
            env.get(ZCODE_CUA_BROKER_SOCKET_ENV_KEY)
                .map(|value| js_trim(value).to_string())
        })
}

fn resolve_zcode_cua_broker_token() -> Option<String> {
    None
}

fn stdio_env_value<'a>(config: &'a McpStdioServerConfig, key: &str) -> Option<&'a str> {
    config.env.as_ref()?.get(key)?.as_str()
}

/// Derives official CUA provenance from the in-memory plugin registry rather than from
/// serializable MCP fields. A user or project override replaces the configuration in
/// `configured_servers`, so copied names, commands and env values do not inherit the bundled
/// plugin's authority. The names come in the order of `plugin_servers` (the insertion order
/// of the original's `Set`).
pub fn resolve_trusted_official_cua_server_names(
    configured_servers: &JsRecord<McpServerConfig>,
    plugin_servers: &JsRecord<McpServerConfig>,
) -> Vec<String> {
    plugin_servers
        .iter()
        .filter(|(name, config)| {
            configured_servers.get(name) == Some(*config)
                && match config {
                    McpServerConfig::Stdio(stdio) => {
                        stdio_env_value(stdio, ZCODE_PLUGIN_ID_ENV_KEY).is_some_and(|id| {
                            js_trim(id).to_lowercase() == ZCODE_CUA_OFFICIAL_PLUGIN_ID
                        })
                    }
                    _ => false,
                }
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// `listMcpServerStatuses(mcpPort, servers, untrustedServerNames)`: the configured servers in the
/// order of the configuration, each with what the port knows of it or else what the configuration
/// says, then the servers only the port knows. A retired CUA server of the configuration is in
/// neither part.
pub fn list_mcp_server_statuses(
    mcp_port: Option<&dyn McpPort>,
    servers: &JsRecord<McpServerConfig>,
    untrusted_server_names: &BTreeSet<String>,
) -> Result<JsRecord<McpServerStatus>, PortError> {
    let live_statuses = match mcp_port {
        Some(port) => port.status()?,
        None => JsRecord::new(),
    };
    let updated_at = zc_json::date::to_iso(SystemClock::new().wall_ms());
    let mut statuses = JsRecord::new();
    for (name, config) in servers.iter() {
        // An old zcode-cua MCP is only history in the configuration after the migration; the
        // shared node_repl carries CUA, and the settings must not show a removed server.
        if is_retired_cua_mcp_server(name, Some(config)) {
            continue;
        }
        let status = live_statuses.get(name).cloned().unwrap_or_else(|| {
            let configured = get_configured_server_status(name, config, untrusted_server_names);
            McpServerStatus {
                status: configured,
                transport: match config {
                    McpServerConfig::Stdio(_) => McpServerTransportType::Stdio,
                    McpServerConfig::Http(_) => McpServerTransportType::Http,
                    McpServerConfig::Sse(_) => McpServerTransportType::Sse,
                },
                tool_count: 0,
                updated_at: updated_at.clone(),
                error: get_configured_server_error(name, config, untrusted_server_names),
                failure_kind: (configured == McpServerStatusKind::Untrusted)
                    .then_some(McpServerFailureKind::StatusUnavailable),
                server_request_id: None,
                protocol_era: None,
                authorization: None,
            }
        });
        statuses.insert(name.clone(), status);
    }
    for (name, status) in live_statuses.iter() {
        if !statuses.contains_key(name) && !is_retired_cua_mcp_server(name, servers.get(name)) {
            statuses.insert(name.clone(), status.clone());
        }
    }
    Ok(statuses)
}

fn server_enabled(config: &McpServerConfig) -> Option<bool> {
    match config {
        McpServerConfig::Stdio(server) => server.base.enabled,
        McpServerConfig::Http(server) => server.base.enabled,
        McpServerConfig::Sse(server) => server.base.enabled,
    }
}

fn get_configured_server_status(
    name: &str,
    config: &McpServerConfig,
    untrusted_server_names: &BTreeSet<String>,
) -> McpServerStatusKind {
    if server_enabled(config) == Some(false) {
        McpServerStatusKind::Disabled
    } else if untrusted_server_names.contains(name) {
        McpServerStatusKind::Untrusted
    } else {
        McpServerStatusKind::Disconnected
    }
}

fn get_configured_server_error(
    name: &str,
    config: &McpServerConfig,
    untrusted_server_names: &BTreeSet<String>,
) -> Option<String> {
    (server_enabled(config) != Some(false) && untrusted_server_names.contains(name))
        .then(|| "Project MCP server requires explicit connection before use.".to_string())
}

/// `omitMcpServers(servers, omittedNames, trustedOfficialCuaServerNames)`.
pub fn omit_mcp_servers(
    servers: &JsRecord<McpServerConfig>,
    omitted_names: &BTreeSet<String>,
    trusted_official_cua_server_names: &BTreeSet<String>,
    env: &EnvRecord,
) -> JsRecord<McpServerConfig> {
    let kept: JsRecord<McpServerConfig> = servers
        .iter()
        .filter(|(name, config)| {
            !omitted_names.contains(*name) && !is_retired_cua_mcp_server(name, Some(config))
        })
        .map(|(name, config)| (name.clone(), config.clone()))
        .collect();
    inject_zcode_cua_broker_mcp_servers(
        &kept,
        resolve_zcode_cua_broker_socket(env).as_deref(),
        resolve_zcode_cua_broker_token().as_deref(),
        trusted_official_cua_server_names,
        env,
    )
}

/// `injectZCodeCuaBrokerMcpServers(servers, socketPath, token, trustedOfficialCuaServerNames)`.
pub fn inject_zcode_cua_broker_mcp_servers(
    servers: &JsRecord<McpServerConfig>,
    socket_path: Option<&str>,
    token: Option<&str>,
    trusted_official_cua_server_names: &BTreeSet<String>,
    env: &EnvRecord,
) -> JsRecord<McpServerConfig> {
    let normalized_socket_path = socket_path.map(js_trim).filter(|path| !path.is_empty());
    let normalized_token = token.map(js_trim);
    let mut changed = false;
    let mut next = JsRecord::new();
    for (name, config) in servers.iter() {
        if is_retired_cua_mcp_server(name, Some(config)) {
            changed = true;
            continue;
        }
        let Some(socket_path) = normalized_socket_path else {
            next.insert(name.clone(), config.clone());
            continue;
        };
        if name != NODE_REPL_SERVER_NAME || !trusted_official_cua_server_names.contains(name) {
            next.insert(name.clone(), config.clone());
            continue;
        }
        let injected =
            inject_cua_credentials_into_node_repl(config, socket_path, normalized_token, env);
        changed = changed || injected != *config;
        next.insert(name.clone(), injected);
    }
    if changed { next } else { servers.clone() }
}

fn inject_cua_credentials_into_node_repl(
    config: &McpServerConfig,
    socket_path: &str,
    _token: Option<&str>,
    env: &EnvRecord,
) -> McpServerConfig {
    let McpServerConfig::Stdio(stdio) = config else {
        return config.clone();
    };
    let captured = get_captured_zcode_cua_broker_credentials();
    let plugin_authority = captured
        .plugin_authority
        .filter(|authority| !authority.is_empty());
    // The CLI runtime env is cleared before bootstrap. The marker comes from the private
    // credential snapshot like the socket and token; otherwise permission refresh stops
    // silently after the SDK migration while the broker is still alive.
    let refresh_marker = captured
        .refresh_marker
        .filter(|marker| !marker.is_empty())
        .or_else(|| {
            env.get(REFRESH_MARKER_ENV)
                .map(|value| js_trim(value).to_string())
        })
        .filter(|marker| !marker.is_empty());
    let mut next_env = stdio.env.clone().unwrap_or_default();
    let mut set = |key: &str, value: String| {
        next_env.insert(key.to_string(), Value::String(value));
    };
    set(ZCODE_CUA_BROKER_SOCKET_ENV_KEY, socket_path.to_string());
    if let Some(refresh_marker) = refresh_marker {
        set(REFRESH_MARKER_ENV, refresh_marker);
    }
    if let Some(plugin_authority) = plugin_authority {
        set(ZCODE_CUA_PLUGIN_AUTHORITY_ENV_KEY, plugin_authority);
    }
    set(ZCODE_CUA_NODE_REPL_HOST_ENV_KEY, "1".to_string());
    set(
        ZCODE_PLUGIN_ID_ENV_KEY,
        ZCODE_CUA_OFFICIAL_PLUGIN_ID.to_string(),
    );
    let mut next = stdio.clone();
    next.env = Some(next_env);
    McpServerConfig::Stdio(next)
}

fn is_zcode_cua_stdio_server(name: &str, config: &McpServerConfig) -> bool {
    let McpServerConfig::Stdio(stdio) = config else {
        return false;
    };
    if name == "computer-use" {
        return true;
    }
    // The MCP server of the bundled official zcode-cua plugin runs through
    // __zcode-plugin-host, so neither the name, the command nor the package arguments match;
    // the plugin id the adapters resolver writes into env (manifest and user env cannot
    // override it) identifies the official plugin server.
    if stdio_env_value(stdio, ZCODE_PLUGIN_ID_ENV_KEY)
        .is_some_and(|id| js_trim(id).to_lowercase() == ZCODE_CUA_OFFICIAL_PLUGIN_ID)
    {
        return true;
    }
    // One source of truth shared with desktop services in zc_shared.
    if is_zcode_cua_mcp_command(&stdio.command) {
        return true;
    }
    stdio
        .args
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|arg| is_zcode_cua_mcp_package_arg(arg))
}

/// node_repl is the single supported CUA host and may share the CUA plugin's authority marker;
/// every other CUA-shaped MCP entry is retired.
fn is_retired_cua_mcp_server(name: &str, config: Option<&McpServerConfig>) -> bool {
    name != NODE_REPL_SERVER_NAME
        && config.is_some_and(|config| is_zcode_cua_stdio_server(name, config))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use zc_contracts::interfaces::mcp_port::{
        McpCallToolOptions, McpCallToolRequest, McpConnectOptions, McpConnectionSnapshot,
        McpToolCallResult, McpToolDescriptor,
    };
    use zc_core::runtime::types::RuntimeError;
    use zc_rt::CancelToken;

    use super::*;

    /// The port of lanes/t23/mcp_statuses_probe.ts: it knows a fixed table, or fails.
    struct TablePort(Option<JsRecord<McpServerStatus>>);

    impl McpPort for TablePort {
        fn connect_configured_servers(
            &self,
            _servers: &[(String, McpServerConfig)],
            _options: &McpConnectOptions,
            _cancel: &CancelToken,
        ) -> Result<McpConnectionSnapshot, PortError> {
            Err(PortError::failed("no server starts in this test"))
        }

        fn connect_server(
            &self,
            _name: &str,
            _config: &McpServerConfig,
            _options: &McpConnectOptions,
            _cancel: &CancelToken,
        ) -> Result<McpServerStatus, PortError> {
            Err(PortError::failed("no server starts in this test"))
        }

        fn disconnect_server(&self, _name: &str) -> Result<Option<McpServerStatus>, PortError> {
            Ok(None)
        }

        fn status(&self) -> Result<JsRecord<McpServerStatus>, PortError> {
            self.0
                .clone()
                .ok_or_else(|| PortError::failed("status failed"))
        }

        fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, PortError> {
            Ok(Vec::new())
        }

        fn call_tool(
            &self,
            _request: &McpCallToolRequest,
            _options: &McpCallToolOptions,
            _cancel: &CancelToken,
        ) -> Result<McpToolCallResult, PortError> {
            Err(PortError::failed("no tool runs in this test"))
        }

        fn close(&self) -> Result<(), PortError> {
            Ok(())
        }
    }

    /// One row of lanes/t23/mcp_statuses_probe.out.
    pub(crate) struct StatusCase {
        pub(crate) name: String,
        pub(crate) servers: JsRecord<McpServerConfig>,
        pub(crate) untrusted: BTreeSet<String>,
        pub(crate) port: Option<Arc<dyn McpPort>>,
        pub(crate) answer: Value,
    }

    fn entries<T: serde::de::DeserializeOwned>(value: &Value) -> JsRecord<T> {
        serde_json::from_value::<Vec<(String, T)>>(value.clone())
            .expect("a list of named values")
            .into_iter()
            .collect()
    }

    pub(crate) fn status_cases() -> Vec<StatusCase> {
        let cases: Vec<StatusCase> = include_str!("../../../lanes/t23/mcp_statuses_probe.out")
            .lines()
            .map(|line| {
                let row: Value = serde_json::from_str(line).expect("a row is JSON");
                let table = match &row["live"] {
                    Value::Null => None,
                    Value::String(_) => Some(None),
                    table => Some(Some(entries(table))),
                };
                StatusCase {
                    name: row["name"].as_str().expect("a name").to_string(),
                    servers: entries(&row["servers"]),
                    untrusted: serde_json::from_value(row["untrusted"].clone()).expect("names"),
                    port: table.map(|table| Arc::new(TablePort(table)) as Arc<dyn McpPort>),
                    answer: row["answer"].clone(),
                }
            })
            .collect();
        assert_eq!(cases.len(), 17);
        cases
    }

    /// The answer in the form of the record: a time that is not the table's is the clock's.
    pub(crate) fn recorded_form(
        answer: Result<JsRecord<McpServerStatus>, String>,
        started_at: &str,
    ) -> Value {
        match answer {
            Ok(statuses) => statuses
                .into_iter()
                .map(|(name, mut status)| {
                    if status.updated_at != "2026-01-02T03:04:05.006Z" {
                        assert!(status.updated_at.as_str() >= started_at, "{name}");
                        status.updated_at = "NOW".to_string();
                    }
                    json!([name, status])
                })
                .collect(),
            Err(error) => json!({ "error": error }),
        }
    }

    pub(crate) fn now() -> String {
        zc_json::date::to_iso(SystemClock::new().wall_ms())
    }

    #[test]
    fn the_statuses_are_those_of_the_original() {
        for case in status_cases() {
            let started_at = now();
            let answer =
                list_mcp_server_statuses(case.port.as_deref(), &case.servers, &case.untrusted)
                    .map_err(|error| RuntimeError::from(error).message());
            assert_eq!(
                recorded_form(answer, &started_at),
                case.answer,
                "{}",
                case.name
            );
        }
    }
}
