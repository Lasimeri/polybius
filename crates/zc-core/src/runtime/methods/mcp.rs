//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/mcp.ts` (242 lines): the session's
//! MCP startup (connecting the configured servers in the background), registering the MCP tools
//! once, refreshing them at a turn boundary after `tools/list_changed`, and the official CUA
//! server names.
//!
//! Compiled now: [`MCP_SESSION_OAUTH_AUTHORIZATION_TIMEOUT_MS`],
//! [`compute_official_cua_server_names`], and (ninth run) [`start_mcp_startup`] with its
//! `empty_snapshot`; (fifteenth run, over lane t6's `register_mcp_tools`, R-T5-13)
//! `registration_options`, [`initialize_mcp`], `build_plugin_id_by_server_name`,
//! `mcp_tools_signature`, [`refresh_mcp_tools_if_changed`]. No gate left in the file.
//!
//! Mapping (lanes/t5/STATUS.md section 2): `this` is `runtime: &AgentRuntime`, one lock per
//! synchronous stretch, released before every port call. The stored startup promise is a
//! `SharedPromise<McpConnectionSnapshot>` (it never rejects: a failure resolves the empty
//! snapshot) whose work runs on a named thread; `Promise.all([status(), listTools()])` reads the
//! two in order on that thread (two independent port reads, the result is the same pair). The
//! port's optional `toolListRevision?.()` is its `tool_list_revision()` (`None` when absent).
//! `Date.now()` is the system clock's wall time.

use std::collections::BTreeSet;

use zc_contracts::interfaces::shared::JsRecord;
use zc_shared::mcp::{McpServerConfig, ZCODE_CUA_OFFICIAL_PLUGIN_ID, ZCODE_PLUGIN_ID_ENV_KEY};
use zc_shared::runtime_env::{
    ZCODE_CUA_PLUGIN_AUTHORITY_ENV_KEY, get_captured_zcode_cua_broker_credentials,
};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::deps::trace_log_context;
use crate::runtime::methods::residency::track_residency_blocking_work_detached;
use crate::runtime::types::{RuntimeError, SharedPromise};
use zc_contracts::interfaces::mcp_port::{
    McpConnectOptions, McpConnectionSnapshot, McpServerConfig as PortMcpServerConfig,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::value::{Map, json};
use zc_rt::{CancelToken, Clock, SystemClock};

// `register_mcp_tools` with the registry and the four options (lane t6, R-T5-13): the
// top-level `crate::mcp::index::RegisterMcpToolsOptions` is the screen's two-field struct.
use crate::mcp::index::on_registry::RegisterMcpToolsOptions;
use crate::mcp::index::register_mcp_tools;
use crate::runtime::methods::config::on_runtime::invalidate_tool_cache;
use std::collections::BTreeMap;
use zc_contracts::interfaces::mcp_port::McpToolDescriptor;
use zc_contracts::plugins::index::PluginReferenceCatalog;

/// `MCP_SESSION_OAUTH_AUTHORIZATION_TIMEOUT_MS`.
pub const MCP_SESSION_OAUTH_AUTHORIZATION_TIMEOUT_MS: i64 = 15_000;

/// Only a server that carries both the official plugin id the resolver injected and this
/// process's private authority may share the Computer Use project grant. Server names, tool
/// names and manifest env can be imitated by third parties and are never trusted alone.
pub fn compute_official_cua_server_names(
    servers: &JsRecord<McpServerConfig>,
    trusted_server_names: &BTreeSet<String>,
) -> BTreeSet<String> {
    let expected_authority = get_captured_zcode_cua_broker_credentials().plugin_authority;
    let mut names = BTreeSet::new();
    let Some(expected_authority) = expected_authority.filter(|authority| !authority.is_empty())
    else {
        return names;
    };

    for (name, config) in servers.iter() {
        if !trusted_server_names.contains(name) {
            continue;
        }
        if config.type_.as_deref() != Some("stdio") {
            continue;
        }
        let env_value = |key: &str| {
            config
                .env
                .as_ref()
                .and_then(|env| env.get(key))
                .map(|value| {
                    value
                        .trim_matches(zc_json::number::is_js_whitespace)
                        .to_string()
                })
        };
        if env_value(ZCODE_PLUGIN_ID_ENV_KEY).map(|plugin_id| plugin_id.to_lowercase())
            != Some(ZCODE_CUA_OFFICIAL_PLUGIN_ID.to_string())
            || env_value(ZCODE_CUA_PLUGIN_AUTHORITY_ENV_KEY) != Some(expected_authority.clone())
        {
            continue;
        }
        names.insert(name.clone());
    }
    names
}

/// The empty snapshot a failed startup resolves.
fn empty_snapshot() -> McpConnectionSnapshot {
    McpConnectionSnapshot {
        statuses: JsRecord::new(),
        tools: Vec::new(),
    }
}

/// `startMcpStartup(traceContext)`.
pub fn start_mcp_startup(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Option<SharedPromise<McpConnectionSnapshot>> {
    let (mcp_port, servers, logger, working_directory, workspace_identity) = {
        let mut internal = runtime.lock();
        if internal.mcp_initialized {
            return internal.mcp_startup_promise.clone();
        }
        internal.mcp_initialized = true;

        let enabled = internal.config.mcp.as_ref().and_then(|mcp| mcp.enabled) != Some(false);
        let Some(mcp_port) = internal.mcp_port.clone().filter(|_| enabled) else {
            internal.mcp_tools_registered = true;
            return None;
        };
        (
            mcp_port,
            internal
                .config
                .mcp
                .as_ref()
                .and_then(|mcp| mcp.servers.clone())
                .unwrap_or_default(),
            internal.logger.clone(),
            internal.working_directory.clone(),
            internal.config.workspace_identity.clone(),
        )
    };

    if servers.is_empty() {
        let trace_context = trace_context.clone();
        let startup =
            track_residency_blocking_work_detached(runtime, "mcp-existing-tools", move || {
                let discovered = mcp_port
                    .status()
                    .and_then(|statuses| mcp_port.list_tools().map(|tools| (statuses, tools)));
                match discovered {
                    Ok((statuses, tools)) => McpConnectionSnapshot { statuses, tools },
                    Err(error) => {
                        if let Some(logger) = &logger {
                            logger.warn(
                                "MCP existing tool discovery failed",
                                Some(&trace_log_context(
                                    &trace_context,
                                    json!({
                                        "error": RuntimeError::from(error).message(),
                                        "event": "mcp.existing_tools.failed",
                                        "module": "core.runtime",
                                        "status": "failed",
                                    }),
                                )),
                            );
                        }
                        empty_snapshot()
                    }
                }
            });
        runtime.lock().mcp_startup_promise = Some(startup.clone());
        return Some(startup);
    }

    let started_at = SystemClock::new().wall_ms();
    let server_count = servers.len();
    let startup = {
        let trace_context = trace_context.clone();
        let logger = logger.clone();
        // The runtime config holds zc-shared's `McpServerConfig`, the port takes the contracts'
        // mirror of the same TypeScript type: the value crosses as its JSON.
        let server_list: Result<Vec<(String, PortMcpServerConfig)>, RuntimeError> = servers
            .iter()
            .map(|(name, config)| {
                serde_json::to_value(config)
                    .and_then(serde_json::from_value)
                    .map(|config| (name.clone(), config))
                    .map_err(|error| RuntimeError::new(error.to_string()))
            })
            .collect();
        track_residency_blocking_work_detached(runtime, "mcp-startup", move || {
            let connected = server_list.and_then(|server_list| {
                mcp_port
                    .connect_configured_servers(
                        &server_list,
                        &McpConnectOptions {
                            // An authorization_code MCP whose browser authorization nobody completes
                            // used to hold the session start for the default 5 minutes, delaying the
                            // model request; the session waits 15 s, and the settings page's mcp/list
                            // shows the authorization entry.
                            oauth_authorization_timeout_ms: Some(
                                MCP_SESSION_OAUTH_AUTHORIZATION_TIMEOUT_MS,
                            ),
                            trace: Some(trace_context.clone()),
                            working_directory: Some(working_directory),
                            workspace_identity,
                            ..McpConnectOptions::default()
                        },
                        &CancelToken::new(),
                    )
                    .map_err(RuntimeError::from)
            });
            match connected {
                Ok(snapshot) => {
                    let mut status_counts = Map::new();
                    for status in snapshot.statuses.values() {
                        let key = serde_json::to_value(status.status)
                            .ok()
                            .and_then(|value| value.as_str().map(str::to_string))
                            .unwrap_or_default();
                        let count = status_counts
                            .get(&key)
                            .and_then(|count| count.as_i64())
                            .unwrap_or(0);
                        status_counts.insert(key, json!(count + 1));
                    }
                    if let Some(logger) = &logger {
                        logger.info(
                            "MCP startup completed",
                            Some(&trace_log_context(
                                &trace_context,
                                json!({
                                    "durationMs": SystemClock::new().wall_ms() - started_at,
                                    "event": "mcp.startup.completed",
                                    "module": "core.runtime",
                                    "serverCount": server_count,
                                    "status": "completed",
                                    "statusCounts": status_counts,
                                    "toolCount": snapshot.tools.len(),
                                }),
                            )),
                        );
                    }
                    snapshot
                }
                Err(error) => {
                    if let Some(logger) = &logger {
                        logger.warn(
                            "MCP startup failed",
                            Some(&trace_log_context(
                                &trace_context,
                                json!({
                                    "durationMs": SystemClock::new().wall_ms() - started_at,
                                    "error": error.message(),
                                    "event": "mcp.startup.failed",
                                    "module": "core.runtime",
                                    "status": "failed",
                                }),
                            )),
                        );
                    }
                    empty_snapshot()
                }
            }
        })
    };
    runtime.lock().mcp_startup_promise = Some(startup.clone());
    if let Some(logger) = &logger {
        logger.debug(
            "MCP startup scheduled",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "event": "mcp.startup.scheduled",
                    "module": "core.runtime",
                    "serverCount": server_count,
                    "status": "started",
                }),
            )),
        );
    }
    Some(startup)
}

/// The registration options both paths build.
fn registration_options(runtime: &AgentRuntime) -> RegisterMcpToolsOptions {
    let internal = runtime.lock();
    let servers = internal
        .config
        .mcp
        .as_ref()
        .and_then(|mcp| mcp.servers.clone())
        .unwrap_or_default();
    let trusted: BTreeSet<String> = internal
        .config
        .mcp
        .as_ref()
        .and_then(|mcp| mcp.trusted_official_cua_server_names.clone())
        .unwrap_or_default()
        .into_iter()
        .collect();
    RegisterMcpToolsOptions {
        allowed_tools: internal.config.tool_allowlist.clone(),
        disallowed_tools: internal.config.tool_disallowlist.clone(),
        official_cua_server_names: Some(compute_official_cua_server_names(&servers, &trusted)),
        // Plugin UI: display.ui needs the server to pluginId ownership; the catalog is the
        // session-frozen single authority.
        plugin_id_by_server_name: Some(build_plugin_id_by_server_name(
            internal.config.plugin_reference_catalog.as_ref(),
        )),
    }
}

/// `initializeMcp(traceContext)`.
pub fn initialize_mcp(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    if runtime.lock().mcp_tools_registered {
        return Ok(());
    }

    let startup = start_mcp_startup(runtime, trace_context);
    let (mcp_port, server_count, registry, logger) = {
        let internal = runtime.lock();
        (
            internal.mcp_port.clone(),
            internal
                .config
                .mcp
                .as_ref()
                .and_then(|mcp| mcp.servers.as_ref())
                .map_or(0, JsRecord::len),
            internal.registry.clone(),
            internal.logger.clone(),
        )
    };
    let (Some(startup), Some(mcp_port)) = (startup, mcp_port) else {
        runtime.lock().mcp_tools_registered = true;
        return Ok(());
    };

    match startup.wait(&CancelToken::new()) {
        Ok(snapshot) => {
            let registered = register_mcp_tools(
                registry.as_ref(),
                &mcp_port,
                &snapshot.tools,
                registration_options(runtime),
            );
            if !registered.is_empty() {
                invalidate_tool_cache(runtime);
            }
            // A7: remember the registered set and its signature; refreshMcpToolsIfChanged
            // decides at a turn boundary from them whether to register again.
            {
                let mut internal = runtime.lock();
                internal.registered_mcp_tool_names = Some(registered.clone());
                internal.mcp_tools_signature = Some(mcp_tools_signature(&snapshot.tools));
                internal.mcp_tool_list_revision = mcp_port.tool_list_revision();
            }
            if let Some(logger) = &logger {
                logger.info(
                    "MCP tools registered",
                    Some(&trace_log_context(
                        trace_context,
                        json!({
                            "event": "mcp.tools.registered",
                            "module": "core.runtime",
                            "registeredToolCount": registered.len(),
                            "serverCount": server_count,
                            "status": "completed",
                        }),
                    )),
                );
            }
        }
        Err(error) => {
            runtime.lock().mcp_tools_registered = true;
            if let Some(logger) = &logger {
                logger.warn(
                    "MCP initialization failed",
                    Some(&trace_log_context(
                        trace_context,
                        json!({
                            "error": RuntimeError::from(error).message(),
                            "event": "mcp.initialization.failed",
                            "module": "core.runtime",
                            "status": "failed",
                        }),
                    )),
                );
            }
        }
    }
    runtime.lock().mcp_tools_registered = true;
    Ok(())
}

/// Server name to the plugin's stable id. A disabled plugin's `mcpServerNames` in the catalog
/// is empty and takes no part; conflicting plugins of one name have distinct server names
/// (prefixed with the plugin name), so no deduplication is needed.
fn build_plugin_id_by_server_name(
    catalog: Option<&PluginReferenceCatalog>,
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for plugin in catalog
        .map(|catalog| catalog.plugins.as_slice())
        .unwrap_or_default()
    {
        for server_name in &plugin.mcp_server_names {
            map.insert(server_name.clone(), plugin.plugin_id.clone());
        }
    }
    map
}

/// `mcpToolsSignature(descriptors)`: each `server\u{1}tool\u{1}description`, sorted by UTF-16
/// code units, joined with newlines.
fn mcp_tools_signature(descriptors: &[McpToolDescriptor]) -> String {
    let mut lines: Vec<String> = descriptors
        .iter()
        .map(|tool| {
            format!(
                "{}\u{1}{}\u{1}{}",
                tool.server_name,
                tool.tool_name,
                tool.description.as_deref().unwrap_or("")
            )
        })
        .collect();
    lines.sort_by(|left, right| left.encode_utf16().cmp(right.encode_utf16()));
    lines.join("\n")
}

/// Refreshes the MCP tool table before a turn starts. Only when the port reports a changed
/// `tools/list_changed` count are the tools listed again (the adapter re-lists the servers that
/// sent the notification); the signature is compared, and when it changed the old tools are
/// unregistered, the new ones registered and the tool cache invalidated. A port without
/// `toolListRevision` (mock / static servers) never refreshes; nothing refreshes inside a turn
/// (decided).
pub fn refresh_mcp_tools_if_changed(
    runtime: &AgentRuntime,
    trace_context: &TraceContext,
) -> Result<(), RuntimeError> {
    let (mcp_port, current_revision, registry, logger) = {
        let internal = runtime.lock();
        let Some(mcp_port) = internal.mcp_port.clone() else {
            return Ok(());
        };
        if !internal.mcp_tools_registered {
            return Ok(());
        }
        (
            mcp_port,
            internal.mcp_tool_list_revision,
            internal.registry.clone(),
            internal.logger.clone(),
        )
    };
    let Some(revision) = mcp_port.tool_list_revision() else {
        return Ok(());
    };
    if Some(revision) == current_revision {
        return Ok(());
    }
    let Ok(descriptors) = mcp_port.list_tools() else {
        return Ok(());
    };
    let previous: Vec<String> = {
        let mut internal = runtime.lock();
        internal.mcp_tool_list_revision = Some(revision);
        let signature = mcp_tools_signature(&descriptors);
        if internal.mcp_tools_signature.as_deref() == Some(signature.as_str()) {
            return Ok(());
        }
        let mut previous: Vec<String> = Vec::new();
        for name in internal
            .registered_mcp_tool_names
            .clone()
            .unwrap_or_default()
        {
            if !previous.contains(&name) {
                previous.push(name);
            }
        }
        previous
    };
    for name in &previous {
        registry.unregister(name);
    }
    let registered = register_mcp_tools(
        registry.as_ref(),
        &mcp_port,
        &descriptors,
        registration_options(runtime),
    );
    {
        let mut internal = runtime.lock();
        internal.registered_mcp_tool_names = Some(registered.clone());
        internal.mcp_tools_signature = Some(mcp_tools_signature(&descriptors));
    }
    invalidate_tool_cache(runtime);
    if let Some(logger) = &logger {
        logger.info(
            "MCP tools re-registered after list_changed",
            Some(&trace_log_context(
                trace_context,
                json!({
                    "event": "mcp.tools.reregistered",
                    "module": "core.runtime",
                    "removedToolCount": previous.len(),
                    "registeredToolCount": registered.len(),
                    "status": "completed",
                }),
            )),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pinned by `lanes/t5/part2_probe.ts` (section `mcp`): without a captured broker authority
    /// no server is official, whatever its env says.
    #[test]
    fn no_server_is_official_without_the_captured_authority() {
        let config: McpServerConfig = serde_json::from_value(serde_json::json!({
            "type": "stdio",
            "command": "x",
            "env": {
                "ZCODE_PLUGIN_ID": " computer-use@zcode-plugins-official ",
                "ZCODE_CUA_PLUGIN_AUTHORITY": "secret"
            }
        }))
        .expect("the server config fixture parses");
        let mut servers = JsRecord::new();
        servers.insert("cua", config);
        let trusted: BTreeSet<String> = ["cua".to_string()].into_iter().collect();
        assert!(compute_official_cua_server_names(&servers, &trusted).is_empty());
        assert_eq!(MCP_SESSION_OAUTH_AUTHORIZATION_TIMEOUT_MS, 15000);
    }
}

/// Tests over the runtime; values pinned by `lanes/t5/runtime_tests_probe.ts` (2026-12-08,
/// rows `mcp.*`): the constructor already ran the startup, so a runtime without an MCP port
/// is initialized and registered before the first explicit call, and every call answers
/// nothing.
#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::runtime::agent_runtime::test_support::{test_runtime, test_trace};
    use crate::runtime::types::AgentRuntimeConfig;

    #[test]
    fn without_a_port_the_startup_answers_nothing() {
        let runtime = test_runtime(AgentRuntimeConfig::default());
        let state = |runtime: &AgentRuntime| {
            let internal = runtime.lock();
            (
                internal.mcp_initialized,
                internal.mcp_tools_registered,
                internal.mcp_startup_promise.is_none(),
            )
        };
        assert_eq!(state(&runtime), (true, true, true));
        assert!(start_mcp_startup(&runtime, &test_trace()).is_none());
        assert_eq!(state(&runtime), (true, true, true));
        assert!(start_mcp_startup(&runtime, &test_trace()).is_none());
    }
}
