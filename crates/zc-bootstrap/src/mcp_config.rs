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
//! - Not written in this run (no file of lane t17 needs them yet): `listMcpServerStatuses`,
//!   `getConfiguredServerStatus`, `getConfiguredServerError` (original lines 64 to 93 and 199
//!   to 218).

use std::collections::BTreeSet;

use serde_json::Value;
use zc_contracts::interfaces::mcp_port::{McpServerConfig, McpStdioServerConfig};
use zc_contracts::interfaces::shared::JsRecord;
use zc_shared::mcp::{
    ZCODE_CUA_OFFICIAL_PLUGIN_ID, ZCODE_PLUGIN_ID_ENV_KEY, is_zcode_cua_mcp_command,
    is_zcode_cua_mcp_package_arg,
};
use zc_shared::runtime_env::{
    EnvRecord, ZCODE_CUA_BROKER_SOCKET_ENV_KEY, ZCODE_CUA_NODE_REPL_HOST_ENV_KEY,
    ZCODE_CUA_PLUGIN_AUTHORITY_ENV_KEY, get_captured_zcode_cua_broker_credentials,
};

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
