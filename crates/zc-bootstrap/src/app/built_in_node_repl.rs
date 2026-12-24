//! Port of `apps/zcode-cli/packages/bootstrap/src/app/built-in-node-repl.ts` (52 lines): the MCP
//! server `node_repl`, which the plugins for the browser and for the computer share.
//!
//! DIFFERENCE OF FORM: what the original reads from its process is a [`PluginHostProcess`] handed
//! in, as in official_plugin_runtime.rs.

use serde_json::{Map, json};
use zc_contracts::interfaces::mcp_port::{McpProtocolVersion, McpServerConfig, McpServerIsolation};
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::plugins::index::PluginMetadata;

use super::official_plugin_definitions::{
    OFFICIAL_BROWSER_USE_PLUGIN_ID, OFFICIAL_CUA_PLUGIN_ID, OFFICIAL_NODE_REPL_HOST_PLUGIN_ID,
};
use super::official_plugin_runtime::{
    BundledMcpRuntimeConfigInput, PluginHostProcess, create_bundled_mcp_runtime_config,
};

/// The name of the server.
pub const BUILT_IN_NODE_REPL_SERVER_NAME: &str = "node_repl";

/// `node_repl` is the host tool that the bundled abilities share, not an MCP server that a plugin's
/// manifest declares. Its file comes with a seed unit of its own, `node-repl-host` (without a
/// listing, never shown to the user); Browser Use and Computer Use each bring only their own skill,
/// their documents and the root of their native dependencies.
///
/// The answer is a record of servers, empty when the server cannot or need not run.
pub fn resolve_built_in_node_repl_mcp_servers(
    plugins: &[PluginMetadata],
    working_directory: &str,
    process: &PluginHostProcess,
) -> JsRecord<McpServerConfig> {
    let mut servers = JsRecord::new();
    if let Some(server) = node_repl_server(plugins, working_directory, process) {
        servers.insert(BUILT_IN_NODE_REPL_SERVER_NAME, server);
    }
    servers
}

fn node_repl_server(
    plugins: &[PluginMetadata],
    working_directory: &str,
    process: &PluginHostProcess,
) -> Option<McpServerConfig> {
    let enabled = |id: &str| {
        plugins
            .iter()
            .find(|plugin| plugin.id == id && plugin.enabled)
    };
    let browser_use_package = enabled(OFFICIAL_BROWSER_USE_PLUGIN_ID);
    let cua_package = enabled(OFFICIAL_CUA_PLUGIN_ID);
    if browser_use_package.is_none() && cua_package.is_none() {
        return None;
    }
    // Whether the host itself is enabled is not asked: it has no skill and is never shown to the
    // user. Without it there is nothing to run, so the server is safely left out; there is no way
    // back to an older file inside one of the plugins.
    let host_package = plugins
        .iter()
        .find(|plugin| plugin.id == OFFICIAL_NODE_REPL_HOST_PLUGIN_ID)?;

    // Each root goes in on its own, and only with its ability enabled: by them the host decides
    // which half of the documents can be used.
    let mut env = Map::new();
    for (name, package) in [
        ("ZCODE_PLUGIN_ROOT", browser_use_package),
        ("ZCODE_CUA_PLUGIN_ROOT", cua_package),
    ] {
        if let Some(package) = package {
            env.insert(name.to_string(), json!(package.root_path));
        }
    }
    let input = BundledMcpRuntimeConfigInput {
        cwd: working_directory,
        env,
        relative_server_path: None,
        root_path: &host_package.root_path,
        timeout_ms: Some(600_000),
    };
    let mut server = create_bundled_mcp_runtime_config(input, process)?;
    let base = match &mut server {
        McpServerConfig::Stdio(server) => &mut server.base,
        McpServerConfig::Http(server) => &mut server.base,
        McpServerConfig::Sse(server) => &mut server.base,
    };
    base.isolation = Some(McpServerIsolation::Workspace);
    base.protocol_version = Some(McpProtocolVersion::V20260728);
    Some(server)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn plugin(row: &Value) -> PluginMetadata {
        serde_json::from_value(json!({
            "id": row[0], "enabled": row[1], "rootPath": row[2],
            "commandRootCount": 0, "components": [], "dataPath": "", "declaredMcpServerNames": [],
            "hookDetails": [], "manifestPath": "", "marketplace": "", "mcpServerNames": [],
            "name": "", "skillCount": 0, "skillRootCount": 0, "source": "official",
        }))
        .expect("the metadata of a plugin")
    }

    /// The first member that differs, of the records or of the server in them.
    fn first_difference(left: &Value, right: &Value) -> Option<String> {
        if left == right {
            return None;
        }
        let server = |value: &Value| value[BUILT_IN_NODE_REPL_SERVER_NAME].as_object().cloned();
        let (Some(left), Some(right)) = (server(left), server(right)) else {
            return Some("the server itself".to_string());
        };
        let mut keys = left.keys().chain(right.keys());
        let key = keys.find(|key| left.get(*key) != right.get(*key));
        Some(key.map_or("the other names", String::as_str).to_string())
    }

    /// The rows of node_repl_probe.out; EXEC is the program's path.
    #[test]
    fn the_server_is_the_one_of_the_original() {
        let mut servers = Vec::new();
        for line in include_str!("../../../../lanes/t23/node_repl_probe.out").lines() {
            let row: Value = serde_json::from_str(line).expect("a JSON row");
            let name = row["name"].as_str().expect("a name");
            let plugins = row["plugins"].as_array().expect("the plugins");
            let plugins: Vec<PluginMetadata> = plugins.iter().map(plugin).collect();
            let process = PluginHostProcess {
                exec_path: "EXEC".to_string(),
                exec_argv: serde_json::from_value(row["execArgv"].clone()).expect("a list"),
                entrypoint: row["entry"].as_str().map(str::to_string),
                cwd: "/elsewhere".to_string(),
                is_sea: false,
            };
            let cwd = row["cwd"].as_str().expect("a directory");
            let answer = resolve_built_in_node_repl_mcp_servers(&plugins, cwd, &process);
            let answer = serde_json::to_value(&answer).expect("a JSON value");
            assert_eq!(first_difference(&answer, &row["answer"]), None, "{name}");
            // Two maps are equal whatever the order of their keys: the names are compared apart.
            let env = answer[BUILT_IN_NODE_REPL_SERVER_NAME]["env"].as_object();
            let order = env.map(|env| env.keys().cloned().collect::<Vec<_>>());
            assert_eq!(json!(order), row["order"], "{name}");
            servers.push(order.is_some());
        }
        let with_a_server = servers.iter().filter(|server| **server).count();
        assert_eq!((servers.len(), with_a_server), (21, 13));
    }
}
