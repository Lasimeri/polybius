//! Port of `apps/zcode-cli/packages/bootstrap/src/app/official-plugin-runtime.ts` (144 lines):
//! how the MCP servers of the bundled plugins are started. This program starts them itself (its
//! command `__zcode-plugin-host` with the server's file), so the manifest in the cache gets this
//! program's path.
//!
//! DIFFERENCES OF FORM
//! - What the original reads from its process is [`PluginHostProcess`]. This program is one file,
//!   as the original's packaged form (SEA) is, so [`PluginHostProcess::of_process`] says so.
//!
//! READ, NOT PROBED: the original puts the plugin's directory into an argument with
//! `String.replaceAll`, where `$$` or `$&` in the directory's name have a meaning; here the name is
//! put in as it is.

use serde_json::{Map, Value, json};
use zc_adapters::config::file_config_adapter::js_json_parse;
use zc_adapters::plugins::source_errors::PluginError;
use zc_adapters::skills::roots::{join, resolve_path};
use zc_contracts::interfaces::mcp_port::{
    McpServerConfig, McpServerConfigBase, McpStdioServerConfig,
};
use zc_contracts::plugins::index::{ZCODE_OFFICIAL_PLUGIN_MARKETPLACE, ZCODE_PLUGIN_HOST_COMMAND};
use zc_json::stringify::{js_entries, js_ordered, to_string_pretty};
use zc_shared::mcp::ZCODE_PLUGIN_ID_ENV_KEY;

use super::official_plugin_cache_fs::{
    OfficialPluginCacheRetryBudget, OfficialPluginError, create_official_plugin_cache_retry_budget,
    write_text_file_atomically_with_retry,
};

const MCP_SERVER_RELATIVE_PATH: &str = "dist/mcp/server.js";
const ELECTRON_RUN_AS_NODE: &str = "ELECTRON_RUN_AS_NODE";

/// What starting a server takes from the process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginHostProcess {
    /// `process.execPath`.
    pub exec_path: String,
    /// `process.execArgv`: the options of the interpreter.
    pub exec_argv: Vec<String>,
    /// `process.argv[1]`: the script the interpreter runs.
    pub entrypoint: Option<String>,
    /// The working directory.
    pub cwd: String,
    /// One program in one file, without an interpreter.
    pub is_sea: bool,
}

impl PluginHostProcess {
    /// This process.
    pub fn of_process() -> PluginHostProcess {
        let text = |path: std::io::Result<std::path::PathBuf>| {
            path.map(|path| path.display().to_string())
                .unwrap_or_default()
        };
        PluginHostProcess {
            exec_path: text(std::env::current_exe()),
            exec_argv: Vec::new(),
            entrypoint: None,
            cwd: text(std::env::current_dir()),
            is_sea: true,
        }
    }
}

/// What a server of a bundled plugin is started with.
#[derive(Debug, Clone, Default)]
pub struct BundledMcpRuntimeConfigInput<'a> {
    /// The server's working directory.
    pub cwd: &'a str,
    /// Its environment.
    pub env: Map<String, Value>,
    /// Its file below the plugin; `dist/mcp/server.js` when nothing is said.
    pub relative_server_path: Option<&'a str>,
    /// The plugin's directory.
    pub root_path: &'a str,
    /// The time limit of a call.
    pub timeout_ms: Option<i64>,
}

/// The configuration of a server that this program runs; `None` when it does not know how to
/// start itself.
pub fn create_bundled_mcp_runtime_config(
    input: BundledMcpRuntimeConfigInput<'_>,
    process: &PluginHostProcess,
) -> Option<McpServerConfig> {
    let mut args = official_plugin_host_prefix_args(process)?;
    let server_path = input
        .relative_server_path
        .unwrap_or(MCP_SERVER_RELATIVE_PATH);
    args.push(join(input.root_path, server_path));
    let mut env = input.env;
    env.insert(ELECTRON_RUN_AS_NODE.to_string(), json!("1"));
    Some(McpServerConfig::Stdio(McpStdioServerConfig {
        base: McpServerConfigBase {
            timeout_ms: input.timeout_ms,
            ..McpServerConfigBase::default()
        },
        command: process.exec_path.clone(),
        args: Some(args),
        cwd: Some(input.cwd.to_string()),
        env: Some(env),
        auth: None,
        official: None,
    }))
}

/// Which manifest is written.
#[derive(Clone, Default)]
pub struct OfficialRuntimeManifestInput<'a> {
    /// The manifest as it was bundled. The one in the cache may come from another version of this
    /// program; without the bundled one it is what there is.
    pub source_manifest_contents: Option<&'a str>,
    /// The plugin's name.
    pub plugin_name: &'a str,
    /// The time for repeated writing.
    pub retry_budget: Option<OfficialPluginCacheRetryBudget>,
    /// The plugin's directory in the cache.
    pub root_path: &'a str,
}

/// Writes the plugin's manifest so that its local servers are started by this program. A manifest
/// without servers, and one that would not change, is not touched.
pub fn write_official_plugin_runtime_manifest(
    input: &OfficialRuntimeManifestInput<'_>,
    process: &PluginHostProcess,
) -> Result<(), OfficialPluginError> {
    let manifest_path = join(input.root_path, ".zcode-plugin/plugin.json");
    let current_contents = std::fs::read(&manifest_path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|error| PluginError::system(&error, "open", &manifest_path))?;
    let source = input.source_manifest_contents.unwrap_or(&current_contents);
    let mut manifest = match js_json_parse(source).map_err(OfficialPluginError::new)? {
        Value::Object(manifest) => manifest,
        // The message of the TypeError the original ends with here, in node's wording (recorded
        // under v26.15.0; 24.14.0 is not measured).
        Value::Null => {
            return Err(OfficialPluginError::new(
                "Cannot read properties of null (reading 'mcpServers')",
            ));
        }
        _ => return Ok(()),
    };
    // A plugin of skills or commands only.
    let Some(servers) = manifest.get("mcpServers") else {
        return Ok(());
    };
    let servers = as_record(servers)?;
    let Some(host_prefix_args) = official_plugin_host_prefix_args(process) else {
        return Ok(());
    };

    let mut mcp_servers = servers.clone();
    for (server_key, server) in js_entries(servers) {
        let server = as_record(server)?;
        // A remote server has no file here.
        if server.get("type").is_some_and(|kind| kind != "stdio") {
            continue;
        }
        let server_args = match input.source_manifest_contents {
            None => Some(vec![join(input.root_path, MCP_SERVER_RELATIVE_PATH)]),
            Some(_) => server.get("args").and_then(text_list),
        };
        let server_args = server_args.filter(|args| !args.is_empty()).ok_or_else(|| {
            OfficialPluginError::new("Official plugin manifest has invalid MCP server args.")
        })?;
        let mut args = host_prefix_args.clone();
        args.extend(
            server_args
                .iter()
                .map(|arg| arg.replace("${ZCODE_PLUGIN_ROOT}", input.root_path)),
        );
        let mut env = match server.get("env") {
            Some(Value::Object(env)) => env.clone(),
            _ => Map::new(),
        };
        env.insert(ELECTRON_RUN_AS_NODE.to_string(), json!("1"));
        // The plugin's identity is written here last: neither its manifest nor a user's
        // environment can name another one.
        let id = format!("{}@{ZCODE_OFFICIAL_PLUGIN_MARKETPLACE}", input.plugin_name);
        env.insert(ZCODE_PLUGIN_ID_ENV_KEY.to_string(), json!(id));

        let mut server = server.clone();
        server.insert("command".to_string(), json!(process.exec_path));
        server.insert("args".to_string(), json!(args));
        server.insert("env".to_string(), Value::Object(js_ordered(env)));
        mcp_servers.insert(server_key.clone(), Value::Object(server));
    }
    manifest.insert("mcpServers".to_string(), Value::Object(mcp_servers));

    let next_contents = format!("{}\n", to_string_pretty(&Value::Object(manifest), 2));
    if next_contents == current_contents {
        return Ok(());
    }
    let budget = input.retry_budget.clone();
    write_text_file_atomically_with_retry(
        &manifest_path,
        &next_contents,
        &budget.unwrap_or_else(|| create_official_plugin_cache_retry_budget(None, None)),
    )
}

/// The arguments that make this program run a server's file.
pub fn official_plugin_host_prefix_args(process: &PluginHostProcess) -> Option<Vec<String>> {
    let command = ZCODE_PLUGIN_HOST_COMMAND.to_string();
    if process.is_sea {
        return Some(vec![command]);
    }
    let entrypoint = process.entrypoint.as_ref();
    let entrypoint = entrypoint.filter(|path| !path.is_empty())?;
    let mut args = process.exec_argv.clone();
    args.push(resolve_path(&process.cwd, entrypoint));
    args.push(command);
    Some(args)
}

fn as_record(value: &Value) -> Result<&Map<String, Value>, OfficialPluginError> {
    value
        .as_object()
        .ok_or_else(|| OfficialPluginError::new("Official plugin manifest has invalid mcpServers."))
}

/// A list of texts and of nothing else.
fn text_list(value: &Value) -> Option<Vec<String>> {
    let items = value.as_array()?.iter();
    items
        .map(|item| item.as_str().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt;

    use super::*;
    use crate::app::official_plugin_cache_fs::probe::{failure, names, rows, scratch};

    /// The rows `manifest` of plugin_seed_leaves_probe.out; EXEC is the program's path.
    #[test]
    fn the_manifest_starts_the_servers_as_the_original_writes_it() {
        let scratch = scratch("manifest");
        for row in rows("manifest", 17) {
            let name = row["case"].as_str().expect("a name");
            let directory = scratch.join(name);
            let root = directory.display().to_string();
            let path = directory.join(".zcode-plugin/plugin.json");
            std::fs::create_dir_all(directory.join(".zcode-plugin")).expect("a directory");
            let before = row["before"].as_str().expect("a text");
            std::fs::write(&path, before).expect("a file");
            let process = PluginHostProcess {
                exec_path: "EXEC".to_string(),
                exec_argv: serde_json::from_value(row["execArgv"].clone()).expect("a list"),
                entrypoint: row["entry"].as_str().map(str::to_string),
                cwd: root.clone(),
                is_sea: false,
            };
            let input = OfficialRuntimeManifestInput {
                source_manifest_contents: row["source"].as_str(),
                plugin_name: "demo",
                retry_budget: None,
                root_path: &root,
            };
            let read = || std::fs::read_to_string(&path).expect("the manifest");
            let write = || write_official_plugin_runtime_manifest(&input, &process);
            let error = write().err().map(|error| failure(&error));
            assert_eq!(error.as_ref(), row.get("error"), "{name}");
            assert_eq!(read().replace(&root, "SCRATCH"), row["after"], "{name}");
            if error.is_none() {
                let inode = |path: &std::path::Path| std::fs::metadata(path).expect("a file").ino();
                let first = inode(&path);
                write().expect("a second time");
                let touched = inode(&path) != first;
                assert_eq!(json!(touched), row["secondWriteTouches"], "{name}");
            }
            let left = names(&directory.join(".zcode-plugin").display().to_string());
            assert_eq!(left, row["left"], "{name}");

            let mut env = Map::new();
            env.insert("B".to_string(), json!("2"));
            env.insert(ELECTRON_RUN_AS_NODE.to_string(), json!("0"));
            let plain = BundledMcpRuntimeConfigInput {
                cwd: "/work",
                root_path: &root,
                ..BundledMcpRuntimeConfigInput::default()
            };
            let full = BundledMcpRuntimeConfigInput {
                env,
                relative_server_path: Some("a/../b.js"),
                timeout_ms: Some(5),
                ..plain.clone()
            };
            let servers =
                [plain, full].map(|input| create_bundled_mcp_runtime_config(input, &process));
            let servers = json!(servers).to_string().replace(&root, "SCRATCH");
            let servers: Value = serde_json::from_str(&servers).expect("a JSON text");
            assert_eq!(servers, row["server"], "{name}");
        }
    }

    #[test]
    fn a_missing_manifest_is_an_error() {
        let root = scratch("manifest-missing").display().to_string();
        let input = OfficialRuntimeManifestInput {
            plugin_name: "demo",
            root_path: &root,
            ..OfficialRuntimeManifestInput::default()
        };
        let process = PluginHostProcess::of_process();
        let mut error = write_official_plugin_runtime_manifest(&input, &process)
            .expect_err("there is no manifest");
        error.message = error.message.replace(&root, "SCRATCH");
        assert_eq!(failure(&error), rows("manifest-missing", 1)[0]["error"]);
    }

    /// Read, not probed: the packaged form of the original needs no script.
    #[test]
    fn this_program_starts_itself_without_a_script() {
        assert_eq!(
            official_plugin_host_prefix_args(&PluginHostProcess::of_process()),
            Some(vec![ZCODE_PLUGIN_HOST_COMMAND.to_string()])
        );
    }
}
