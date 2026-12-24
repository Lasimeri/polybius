//! Port of `apps/zcode-cli/packages/adapters/src/config/config-factory.ts`: loads and merges every
//! configuration source.
//!
//! Priority, lowest to highest: the defaults, the user file (`~/.polybius/cli/config.json`), the
//! project files (from the nearest `.git` down to the working directory, then an explicit
//! file), the `ZCODE_*` environment, the command line overrides. The merge keeps the original's
//! object-replacement quirk (see `config_merger.rs`); MCP servers merge by name with the user
//! file shadowing the project files.
//!
//! Differences from the TypeScript:
//! - The environment and the home directory are fields of [`ConfigFactoryOptions`] (the
//!   original reads `process.env` and `homedir()` when they are not given), so that nothing of
//!   the process leaks into a test.
//! - Diagnostics are logged only through a logger factory the caller passes. The original's
//!   default is its JSONL file logger under `~/.polybius/cli/log`; this port never writes one of
//!   the original's files at load, so without a factory nothing is logged (the screen shows the
//!   diagnostics as notices instead, the coordinator's answer 8).
//! - The result also carries [`ConfigResult::config_json`], the effective configuration as the
//!   JavaScript object, next to the typed [`ConfigResult::config`].
//! - A workspace hook snapshot that the contract schema refuses is left out (the original
//!   throws; the snapshot is built from values that passed the same rules).
//! - Added: [`create_config_with_layers`] returns the merged layers ([`ConfigLayer`]) beside the
//!   result, and [`config_key_source_layers`] answers which of them set a key (the original's
//!   port reports `system` for every key; pinned by `lanes/t4/config_sources_probe.ts`).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zc_contracts::config::index::{ConfigScope, RuntimeConfig};
use zc_contracts::hooks::workspace_hook_trust::{
    WorkspaceHookBundleSnapshot, create_workspace_hook_bundle_snapshot,
};
use zc_contracts::interfaces::shared::JsRecord;
use zc_contracts::logging::logger::{LogContext, LoggerFactory};
use zc_json::stringify::js_entries;
use zc_shared::workspace_hook_config::{
    WorkspaceHookRootSettings, WorkspaceHookRuntimeRoot, resolve_workspace_hook_runtime_root,
};
use zc_shared::workspace_hook_digest::{
    BuildWorkspaceHookBundleSnapshotInput, build_workspace_hook_bundle_snapshot,
};

use super::config_merger::{PrioritizedConfig, create_prioritized_config, merge_configs, spread};
use super::env_config_adapter::{EnvConfigOptions, parse_env_config};
use super::file_config_adapter::{
    FileConfigOptions, LoadedConfig, get_default_config_path, load_file_config,
};
use super::index::{ConfigPortImpl, create_config_port, default_runtime_config_json};
use super::project_config_adapter::{
    LoadProjectConfigFileOptions, ProjectConfigDiscovery, ProjectConfigFile,
    load_project_config_file, load_project_configs, summarize_project_configs,
};
use super::schema::{ConfigDiagnostic, ConfigDiagnosticCode};
use crate::skills::roots;

/// The options of [`create_config`].
#[derive(Clone, Default)]
pub struct ConfigFactoryOptions {
    /// The user configuration file (default: `<home>/.polybius/cli/config.json`).
    pub user_config_path: Option<String>,
    /// An explicit project configuration file.
    pub project_config_path: Option<String>,
    /// The working directory whose project files are discovered.
    pub working_directory: Option<String>,
    /// An opaque workspace identity; local callers fall back to the workspace path.
    pub workspace_identity: Option<String>,
    /// The environment, in the order the process enumerates it.
    pub env: Vec<(String, String)>,
    /// The command line overrides (a `RuntimeConfigPatch` object; highest priority).
    pub cli_overrides: Option<Value>,
    /// Skip loading the user configuration file.
    pub skip_user_config: bool,
    /// Where diagnostics are logged (none: not logged).
    pub logger_factory: Option<Arc<dyn LoggerFactory>>,
    /// The home directory `~` stands for.
    pub home: String,
}

/// The source of an effective MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpServerConfigSource {
    #[serde(rename = "system")]
    System,
    #[serde(rename = "project")]
    Project,
    #[serde(rename = "user")]
    User,
    #[serde(rename = "env")]
    Env,
    #[serde(rename = "cli")]
    Cli,
}

/// `"user" | "workspace"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginConfigScope {
    #[serde(rename = "user")]
    User,
    #[serde(rename = "workspace")]
    Workspace,
}

/// The plugin directories of each scope.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginConfigDirs {
    pub user: Vec<String>,
    pub workspace: Vec<String>,
}

/// The files of each scope.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginConfigPaths {
    pub user: String,
    pub workspace: Option<String>,
}

/// Which scope set each plugin setting.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PluginConfigSources {
    pub dirs: PluginConfigDirs,
    pub enabled: JsRecord<PluginConfigScope>,
    pub marketplaces: JsRecord<PluginConfigScope>,
    pub options: JsRecord<JsRecord<PluginConfigScope>>,
    pub paths: PluginConfigPaths,
}

/// What the user file contributed.
#[derive(Debug, Clone, PartialEq)]
pub struct UserConfigSourceInfo {
    pub diagnostics: Vec<ConfigDiagnostic>,
    pub path: String,
    pub loaded: bool,
    pub has_mcp_servers: bool,
    pub has_ui_locale: bool,
    pub has_ui_theme: bool,
    pub mcp_server_names: Vec<String>,
}

/// What the project files contributed.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectConfigSourceInfo {
    pub diagnostics: Vec<ConfigDiagnostic>,
    /// The last loaded project file.
    pub path: Option<String>,
    pub paths: Vec<String>,
    pub loaded: bool,
    pub has_ui_locale: bool,
    pub has_ui_theme: bool,
    pub has_mcp_servers: bool,
    pub mcp_server_names: Vec<String>,
    pub ui_locale_path: Option<String>,
    pub ui_theme_path: Option<String>,
    pub workspace_hook_snapshot: Option<WorkspaceHookBundleSnapshot>,
    /// The runtime root the snapshot used, exported so that later consumers reuse the same
    /// value (two derivations once forked the bundle digest).
    pub workspace_hook_runtime_root: WorkspaceHookRuntimeRoot,
}

/// The MCP server sources.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct McpConfigSourceInfo {
    pub server_sources: JsRecord<McpServerConfigSource>,
}

/// Where the configuration came from.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigSources {
    pub user: UserConfigSourceInfo,
    pub project: ProjectConfigSourceInfo,
    pub plugins: PluginConfigSources,
    pub mcp: McpConfigSourceInfo,
    pub env: bool,
    pub cli: bool,
}

/// The merged configuration.
pub struct ConfigResult {
    pub config_port: Arc<ConfigPortImpl>,
    /// `configPort.getAll()` in the contract's types.
    pub config: RuntimeConfig,
    /// `configPort.getAll()` as the JavaScript object.
    pub config_json: Value,
    pub sources: ConfigSources,
}

/// One patch of the merge, in the order [`create_config`] merges them (defaults, user file,
/// project files in discovery order, `ZCODE_*` environment, command line overrides), with the
/// file it was read from. Not in the original (its factory keeps the patches local); exported so
/// that a caller can ask which layer set a key ([`config_key_source_layers`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigLayer {
    pub scope: ConfigScope,
    /// The file of a user or project layer.
    pub path: Option<String>,
    /// The patch exactly as merged (hooks marked with their source).
    pub config: Value,
}

struct OptionalPathLoadedConfig {
    config: Value,
    path: Option<String>,
    loaded: bool,
}

fn process_cwd() -> String {
    std::env::current_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_else(|_| "/".to_owned())
}

fn has_path(value: &Value, path: &str) -> bool {
    value.pointer(path).is_some()
}

fn object_keys(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_object)
        .map(|map| {
            js_entries(map)
                .into_iter()
                .map(|(key, _)| key.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Loads every source and merges them.
pub fn create_config(options: &ConfigFactoryOptions) -> ConfigResult {
    create_config_with_layers(options).0
}

/// [`create_config`], with the layers it merged (in merge order).
pub fn create_config_with_layers(
    options: &ConfigFactoryOptions,
) -> (ConfigResult, Vec<ConfigLayer>) {
    let home = options.home.as_str();
    // 1. System defaults
    let mut layers = vec![ConfigLayer {
        scope: ConfigScope::System,
        path: None,
        config: default_runtime_config_json(),
    }];

    // 2. User config file
    let user_config_result = if options.skip_user_config {
        LoadedConfig {
            config: Value::Object(Map::new()),
            diagnostics: Vec::new(),
            path: get_default_config_path(home),
            loaded: false,
        }
    } else {
        load_file_config(
            options.user_config_path.as_deref(),
            &FileConfigOptions::default(),
            home,
        )
    };
    if user_config_result.loaded {
        layers.push(ConfigLayer {
            scope: ConfigScope::User,
            path: Some(user_config_result.path.clone()),
            config: with_hook_config_source(
                &user_config_result.config,
                &json!({ "kind": "user", "path": user_config_result.path }),
            ),
        });
    }

    // 3. Project config files
    let discovered: ProjectConfigDiscovery = match (
        options.working_directory.as_deref(),
        options.project_config_path.as_deref(),
    ) {
        (Some(working_directory), explicit) => {
            load_project_configs(working_directory, explicit, home)
        }
        (None, Some(explicit)) => summarize_project_configs(vec![load_project_config_file(
            explicit,
            &LoadProjectConfigFileOptions {
                discovery_order: Some(0),
                explicit_project_config: Some(true),
                working_directory: None,
            },
            home,
        )]),
        (None, None) => summarize_project_configs(Vec::new()),
    };
    let project_config_files = &discovered.files;
    log_config_diagnostics(
        options.logger_factory.as_deref(),
        &discovered.diagnostics,
        &user_config_result.diagnostics,
    );
    let project_config_result = summarize_optional_project_config(project_config_files);
    let last_path_with = |pointer: &str| {
        project_config_files
            .iter()
            .rev()
            .find(|file| has_path(&file.config, pointer))
            .map(|file| file.path.clone())
    };
    let project_ui_locale_path = last_path_with("/ui/locale");
    let project_ui_theme_path = last_path_with("/ui/theme");

    for project_config in project_config_files {
        layers.push(ConfigLayer {
            scope: ConfigScope::Project,
            path: Some(project_config.path.clone()),
            config: project_config.config.clone(),
        });
    }

    // 4. Environment variables
    let env_config = parse_env_config(&options.env, &EnvConfigOptions::default());
    let env_used = env_config.as_object().is_some_and(|map| !map.is_empty());
    let internal = json!({ "kind": "internal" });
    if env_used {
        layers.push(ConfigLayer {
            scope: ConfigScope::Env,
            path: None,
            config: with_hook_config_source(&env_config, &internal),
        });
    }

    // 5. CLI overrides (applied last = highest priority)
    if let Some(cli_overrides) = &options.cli_overrides {
        layers.push(ConfigLayer {
            scope: ConfigScope::Cli,
            path: None,
            config: with_hook_config_source(cli_overrides, &internal),
        });
    }

    let root_settings = |hooks: Option<&Value>| {
        hooks.map(|hooks| WorkspaceHookRootSettings {
            enabled: hooks.get("enabled").and_then(Value::as_bool),
            timeout_ms: hooks.get("timeoutMs").and_then(Value::as_f64),
            max_output_bytes: hooks.get("maxOutputBytes").and_then(Value::as_f64),
        })
    };
    let defaults = default_runtime_config_json();
    let mut roots_in_order = vec![
        root_settings(defaults.get("hooks")),
        root_settings(user_config_result.config.get("hooks")),
    ];
    roots_in_order.extend(
        discovered
            .hook_candidates
            .iter()
            .map(|candidate| Some(WorkspaceHookRootSettings::from(&candidate.hooks))),
    );
    roots_in_order.push(root_settings(env_config.get("hooks")));
    roots_in_order.push(root_settings(
        options
            .cli_overrides
            .as_ref()
            .and_then(|cli| cli.get("hooks")),
    ));
    let workspace_hook_runtime_root = resolve_workspace_hook_runtime_root(&roots_in_order);
    let workspace_path = roots::resolve_path(
        &process_cwd(),
        options.working_directory.as_deref().unwrap_or("."),
    );
    let identity = options
        .workspace_identity
        .as_deref()
        .map(str::trim)
        .filter(|identity| !identity.is_empty())
        .unwrap_or(&workspace_path);
    let workspace_hook_snapshot =
        build_workspace_hook_bundle_snapshot(BuildWorkspaceHookBundleSnapshotInput {
            workspace_identity: identity,
            workspace_path: &workspace_path,
            sources: &discovered.hook_candidates,
            runtime_root: workspace_hook_runtime_root,
            discovered_at: None,
        })
        .and_then(|data| serde_json::to_value(data).ok())
        .and_then(|value| create_workspace_hook_bundle_snapshot(&value).ok());

    // Project hook events stay outside this executable merge: the snapshot above is the only
    // side channel and the configured runner never sees it.
    let (merged, server_sources) = merge_layers(&layers);
    let plugin_config_sources = resolve_plugin_config_sources(
        &project_config_result.config,
        project_config_result.path.as_deref(),
        &user_config_result.config,
        &user_config_result.path,
    );

    let config_port = Arc::new(create_config_port(Some(&merged)));
    let config_json = config_port.get_all_json();
    let config = zc_contracts::config::index::ConfigPort::get_all(config_port.as_ref());

    let user_config = &user_config_result.config;
    let project_config = &project_config_result.config;
    let result = ConfigResult {
        config_port,
        config,
        config_json,
        sources: ConfigSources {
            user: UserConfigSourceInfo {
                diagnostics: user_config_result.diagnostics.clone(),
                path: user_config_result.path.clone(),
                loaded: user_config_result.loaded,
                has_mcp_servers: has_path(user_config, "/mcp/servers"),
                has_ui_locale: has_path(user_config, "/ui/locale"),
                has_ui_theme: has_path(user_config, "/ui/theme"),
                mcp_server_names: object_keys(user_config.pointer("/mcp/servers")),
            },
            project: ProjectConfigSourceInfo {
                diagnostics: discovered.diagnostics.clone(),
                path: project_config_result.path.clone(),
                paths: discovered.paths.clone(),
                loaded: project_config_result.loaded,
                has_ui_locale: has_path(project_config, "/ui/locale"),
                has_ui_theme: has_path(project_config, "/ui/theme"),
                has_mcp_servers: has_path(project_config, "/mcp/servers"),
                mcp_server_names: discovered.mcp_server_names.clone(),
                ui_locale_path: project_ui_locale_path,
                ui_theme_path: project_ui_theme_path,
                workspace_hook_snapshot,
                workspace_hook_runtime_root,
            },
            plugins: plugin_config_sources,
            mcp: McpConfigSourceInfo { server_sources },
            env: env_used,
            cli: options.cli_overrides.is_some(),
        },
    };
    (result, layers)
}

/// The merge of [`create_config`] over its layers: `mergeConfigs` (with the object-replacement
/// quirk), then `mcp.servers` replaced by the effective servers (the user file shadowing the
/// merged project files, `resolveEffectiveMcpServers`). One function for the load and for
/// [`config_key_source_layers`], so that both merge alike.
fn merge_layers(layers: &[ConfigLayer]) -> (Value, JsRecord<McpServerConfigSource>) {
    let prioritized = |scope: Option<ConfigScope>| -> Vec<PrioritizedConfig> {
        layers
            .iter()
            .filter(|layer| scope.is_none_or(|scope| layer.scope == scope))
            .map(|layer| create_prioritized_config(layer.config.clone(), layer.scope))
            .collect()
    };
    let mut merged = merge_configs(&prioritized(None));
    let project_config = merge_configs(&prioritized(Some(ConfigScope::Project)));
    let last = |scope: ConfigScope| {
        layers
            .iter()
            .rev()
            .find(|layer| layer.scope == scope)
            .map(|layer| &layer.config)
    };
    let empty = Value::Object(Map::new());
    let (servers, server_sources) = resolve_effective_mcp_servers(
        last(ConfigScope::Cli),
        last(ConfigScope::Env).unwrap_or(&empty),
        &project_config,
        last(ConfigScope::User).unwrap_or(&empty),
    );
    if let Value::Object(map) = &mut merged {
        let mut mcp = spread(&[map.get("mcp")]);
        mcp.insert("servers".to_owned(), Value::Object(servers));
        map.insert("mcp".to_owned(), Value::Object(mcp));
    }
    (merged, server_sources)
}

/// The effective configuration (`configPort.getAll()` as the JavaScript object) of these layers.
pub fn effective_config_json(layers: &[ConfigLayer]) -> Value {
    create_config_port(Some(&merge_layers(layers).0)).get_all_json()
}

/// A JSON pointer from key path segments (`~` and `/` escaped).
fn pointer_of(path: &[&str]) -> String {
    path.iter()
        .map(|segment| format!("/{}", segment.replace('~', "~0").replace('/', "~1")))
        .collect()
}

/// A value of the same JSON kind that differs from `value` (an object or a list stays truthy).
fn differing(value: &Value) -> Value {
    match value {
        Value::Bool(flag) => Value::Bool(!flag),
        Value::Number(number) => match (number.as_i64(), number.as_f64()) {
            (Some(integer), _) => Value::from(integer.checked_add(1).unwrap_or(integer - 1)),
            (None, Some(float)) => {
                let next = if float + 1.0 != float {
                    float + 1.0
                } else {
                    float * 2.0
                };
                serde_json::Number::from_f64(next).map_or(Value::Null, Value::Number)
            }
            (None, None) => Value::Null,
        },
        Value::String(text) => Value::String(format!("{text}-differs")),
        Value::Array(items) => {
            let mut items = items.clone();
            items.push(Value::String("\u{0}differs".to_owned()));
            Value::Array(items)
        }
        Value::Object(map) => {
            let mut map = map.clone();
            map.insert("\u{0}differs".to_owned(), Value::Bool(true));
            Value::Object(map)
        }
        Value::Null => Value::Bool(true),
    }
}

/// Which layers set the key at `path` (segments of nested object keys, e.g.
/// `["modelStream", "idleTimeoutMs"]`): the indices of the layers (the System defaults
/// excluded) that state the path and whose change to a different value changes the effective
/// value at the path. Empty when no layer does; the effective value then is the default (or
/// absent). Not in the original, whose `configPort.getSources(key)` answers `system` for every
/// key after `createConfig` (the port is created from the merged patch); this is the same flip
/// test `lanes/t4/config_sources_probe.ts` runs on the original's `createConfig` (each layer's
/// file rewritten with a different valid value), run here on [`effective_config_json`]: one
/// layer for a key the merge replaces (the object-replacement quirk included: a later layer
/// naming the object without the key leaves the default), several for a merged list
/// (`plugins.dirs`). The changed value need not pass the schema: the layers were validated at
/// load, and the merge and the port test only the truthiness of objects, the identity of
/// booleans and the truthiness of four strings (`permission.mode`, `storage.dir`,
/// `storage.sessionDbPath`, `logging.level`). For that last test a layer stating a scalar
/// counts only when its value IS the effective value: `ZCODE_STORAGE_DIR=""` states an empty
/// `storage.dir` that the port skips (the default stays), and a different, non-empty value
/// would change the effective value without that layer having set it.
pub fn config_key_source_layers(layers: &[ConfigLayer], path: &[&str]) -> Vec<usize> {
    let pointer = pointer_of(path);
    let effective = effective_config_json(layers);
    let Some(current) = effective.pointer(&pointer) else {
        return Vec::new();
    };
    let mut sources = Vec::new();
    for (index, layer) in layers.iter().enumerate() {
        if layer.scope == ConfigScope::System {
            continue;
        }
        let Some(stated) = layer.config.pointer(&pointer) else {
            continue;
        };
        if !stated.is_object() && !stated.is_array() && stated != current {
            continue;
        }
        let mut changed = layers.to_vec();
        if let Some(slot) = changed[index].config.pointer_mut(&pointer) {
            *slot = differing(stated);
        }
        if effective_config_json(&changed).pointer(&pointer) != Some(current) {
            sources.push(index);
        }
    }
    sources
}

fn resolve_plugin_config_sources(
    project_config: &Value,
    project_path: Option<&str>,
    user_config: &Value,
    user_path: &str,
) -> PluginConfigSources {
    let mut enabled = JsRecord::new();
    let mut marketplaces = JsRecord::new();
    let mut options: JsRecord<JsRecord<PluginConfigScope>> = JsRecord::new();

    for plugin_id in object_keys(user_config.pointer("/plugins/enabledPlugins")) {
        enabled.insert(plugin_id, PluginConfigScope::User);
    }
    for plugin_id in object_keys(project_config.pointer("/plugins/enabledPlugins")) {
        enabled.insert(plugin_id, PluginConfigScope::Workspace);
    }
    for marketplace_id in object_keys(user_config.pointer("/plugins/extraKnownMarketplaces")) {
        marketplaces.insert(marketplace_id, PluginConfigScope::User);
    }
    let entries = |config: &Value| -> Vec<(String, Vec<String>)> {
        config
            .pointer("/plugins/options")
            .and_then(Value::as_object)
            .map(|map| {
                js_entries(map)
                    .into_iter()
                    .map(|(id, values)| (id.clone(), object_keys(Some(values))))
                    .collect()
            })
            .unwrap_or_default()
    };
    for (plugin_id, keys) in entries(user_config) {
        let mut by_key = JsRecord::new();
        for key in keys {
            by_key.insert(key, PluginConfigScope::User);
        }
        options.insert(plugin_id, by_key);
    }
    for (plugin_id, keys) in entries(project_config) {
        if !options.contains_key(&plugin_id) {
            options.insert(plugin_id.clone(), JsRecord::new());
        }
        if let Some(by_key) = options.get_mut(&plugin_id) {
            for key in keys {
                by_key.insert(key, PluginConfigScope::Workspace);
            }
        }
    }

    let dirs = |config: &Value| -> Vec<String> {
        config
            .pointer("/plugins/dirs")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    PluginConfigSources {
        dirs: PluginConfigDirs {
            user: dirs(user_config),
            workspace: dirs(project_config),
        },
        enabled,
        marketplaces,
        options,
        paths: PluginConfigPaths {
            user: user_path.to_owned(),
            workspace: project_path.map(str::to_owned),
        },
    }
}

/// Marks every hook of a patch with the source it came from (unless it names one).
fn with_hook_config_source(config: &Value, source: &Value) -> Value {
    let Some(Value::Object(events)) = config.pointer("/hooks/events") else {
        return config.clone();
    };
    let mut next_events = Map::new();
    for (event_name, matchers) in js_entries(events) {
        let marked = match matchers {
            Value::Array(list) => Value::Array(
                list.iter()
                    .map(|matcher| {
                        let mut next = spread(&[Some(matcher)]);
                        let hooks = matcher.get("hooks").and_then(Value::as_array);
                        let hooks: Vec<Value> = hooks
                            .into_iter()
                            .flatten()
                            .map(|hook| {
                                let mut entry = spread(&[Some(hook)]);
                                let own = hook.get("source").filter(|value| !value.is_null());
                                entry.insert(
                                    "source".to_owned(),
                                    own.cloned().unwrap_or_else(|| source.clone()),
                                );
                                Value::Object(entry)
                            })
                            .collect();
                        next.insert("hooks".to_owned(), Value::Array(hooks));
                        Value::Object(next)
                    })
                    .collect(),
            ),
            other => other.clone(),
        };
        next_events.insert(event_name.clone(), marked);
    }
    let mut hooks = spread(&[config.get("hooks")]);
    hooks.insert("events".to_owned(), Value::Object(next_events));
    let mut next = spread(&[Some(config)]);
    next.insert("hooks".to_owned(), Value::Object(hooks));
    Value::Object(next)
}

/// The storage directory of a workspace: `ZCODE_STORAGE_DIR`, else the last project file that
/// names `storage.dir`, else the user and default configuration.
pub fn resolve_workspace_storage_dir(
    env: &[(String, String)],
    working_directory: &str,
    home: &str,
) -> String {
    let base = create_config(&ConfigFactoryOptions {
        env: env.to_vec(),
        home: home.to_owned(),
        ..ConfigFactoryOptions::default()
    });
    let base_storage_dir = base.config.storage.dir;
    let project_config = load_project_configs(working_directory, None, home);
    let mut project_storage_dir: Option<String> = None;
    for file in &project_config.files {
        if let Some(dir) = file.config.pointer("/storage/dir").and_then(Value::as_str) {
            project_storage_dir = Some(dir.to_owned());
        }
    }
    let env_storage_dir = parse_env_config(env, &EnvConfigOptions::default())
        .pointer("/storage/dir")
        .and_then(Value::as_str)
        .map(str::to_owned);
    env_storage_dir
        .or(project_storage_dir)
        .unwrap_or(base_storage_dir)
}

/// MCP server discovery has its own rule: the user file shadows the project files (this does
/// not change the precedence of model, permission or UI fields).
fn resolve_effective_mcp_servers(
    cli_overrides: Option<&Value>,
    env_config: &Value,
    project_config: &Value,
    user_config: &Value,
) -> (Map<String, Value>, JsRecord<McpServerConfigSource>) {
    let mut servers = Map::new();
    let mut sources = JsRecord::new();
    let defaults = default_runtime_config_json();
    let layers = [
        (McpServerConfigSource::System, Some(&defaults)),
        (McpServerConfigSource::Project, Some(project_config)),
        (McpServerConfigSource::User, Some(user_config)),
        (McpServerConfigSource::Env, Some(env_config)),
        (McpServerConfigSource::Cli, cli_overrides),
    ];
    for (source, patch) in layers {
        let Some(Value::Object(layer)) = patch.and_then(|patch| patch.pointer("/mcp/servers"))
        else {
            continue;
        };
        for (name, server) in js_entries(layer) {
            servers.insert(name.clone(), server.clone());
            sources.insert(name.clone(), source);
        }
    }
    (servers, sources)
}

fn log_config_diagnostics(
    logger_factory: Option<&dyn LoggerFactory>,
    project_diagnostics: &[ConfigDiagnostic],
    user_diagnostics: &[ConfigDiagnostic],
) {
    let diagnostics: Vec<(&ConfigDiagnostic, &str)> = user_diagnostics
        .iter()
        .map(|diagnostic| (diagnostic, "user"))
        .chain(
            project_diagnostics
                .iter()
                .map(|diagnostic| (diagnostic, "project")),
        )
        .collect();
    let Some(logger_factory) = logger_factory.filter(|_| !diagnostics.is_empty()) else {
        return;
    };
    let logger = logger_factory.create_logger("zcode").child(&LogContext {
        module: Some("adapters.config".to_owned()),
        ..LogContext::default()
    });
    for (diagnostic, scope) in diagnostics {
        let mut extra = Map::new();
        if let Some(path) = &diagnostic.file_path {
            extra.insert("configPath".to_owned(), Value::from(path.as_str()));
        }
        extra.insert("configScope".to_owned(), Value::from(scope));
        extra.insert(
            "diagnosticCode".to_owned(),
            Value::from(diagnostic.code.as_str()),
        );
        extra.insert(
            "diagnosticMessage".to_owned(),
            Value::from(diagnostic.message.as_str()),
        );
        if let Some(path) = &diagnostic.path {
            extra.insert("diagnosticPath".to_owned(), Value::from(path.as_str()));
        }
        extra.insert(
            "severity".to_owned(),
            serde_json::to_value(diagnostic.severity).unwrap_or(Value::Null),
        );
        logger.warn(
            resolve_config_diagnostic_log_message(diagnostic.code),
            Some(&LogContext {
                event: Some(resolve_config_diagnostic_log_event(diagnostic.code).to_owned()),
                extra,
                ..LogContext::default()
            }),
        );
    }
}

/// The log message of a diagnostic code.
pub fn resolve_config_diagnostic_log_message(code: ConfigDiagnosticCode) -> &'static str {
    match code {
        ConfigDiagnosticCode::ConfigMcpServerInvalid => "MCP server config skipped",
        ConfigDiagnosticCode::ConfigProjectHooksPendingTrust => {
            "Project hooks pending workspace trust"
        }
        ConfigDiagnosticCode::ConfigFileInvalid => "Config file failed to load",
    }
}

/// The log event of a diagnostic code.
pub fn resolve_config_diagnostic_log_event(code: ConfigDiagnosticCode) -> &'static str {
    match code {
        ConfigDiagnosticCode::ConfigMcpServerInvalid => "config.mcp_server.skipped",
        ConfigDiagnosticCode::ConfigProjectHooksPendingTrust => {
            "config.project_hooks.pending_trust"
        }
        ConfigDiagnosticCode::ConfigFileInvalid => "config.file.invalid",
    }
}

fn summarize_optional_project_config(files: &[ProjectConfigFile]) -> OptionalPathLoadedConfig {
    let Some(last) = files.last() else {
        return OptionalPathLoadedConfig {
            config: Value::Object(Map::new()),
            path: None,
            loaded: false,
        };
    };
    let config = merge_configs(
        &files
            .iter()
            .map(|file| create_prioritized_config(file.config.clone(), ConfigScope::Project))
            .collect::<Vec<_>>(),
    );
    OptionalPathLoadedConfig {
        config,
        path: Some(last.path.clone()),
        loaded: true,
    }
}

#[cfg(test)]
mod tests {
    //! Replays `lanes/t4/config_probe.ts` (68 `createConfig` cases of the original over scratch
    //! files) and compares every printed line with the probe's printout
    //! (`lanes/t4/scratch/config-out/1796161812992.txt`, pasted below without the 8
    //! `prepareCliRuntimeEnv` lines, which belong to `cli/src/env.ts`). The harness mirrors the
    //! probe: a case directory holds `repo/.git`, `user/config.json` and the case's files; each
    //! case prints the effective keys that differ from the defaults, the diagnostics and the
    //! sources. Two harness details stand in for what JavaScript gives for free: the defaults
    //! carry `network.httpProxy`, `noProxy` and `caCertFile` as `undefined`-valued keys (they
    //! fix the row order), and a diagnostic prints its keys in the order the original built
    //! the object (an MCP diagnostic gets `filePath` last, appended by the file adapter). The
    //! probe's scratch tree lay inside a git repository, so its "no .git" case walked up to that
    //! repository; the scratch root here holds a `.git` to stand for it.

    use std::path::PathBuf;

    use serde_json::{Value, json};
    use zc_json::stringify::{js_entries, to_string, to_string_pretty};

    use super::*;
    use crate::config::env_config_adapter::{get_tool_concurrency_config, parse_env_config};
    use crate::config::schema::ConfigDiagnosticCode;

    const UNDEFINED: &str = "\u{0}undefined";

    fn scratch(name: &str) -> PathBuf {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let dir = exe
            .parent()
            .expect("the test executable lies in a directory")
            .join(format!("t4-config-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the scratch directory can be created");
        dir
    }

    fn js(value: Option<&Value>) -> String {
        match value {
            None => "undefined".to_owned(),
            Some(Value::String(text)) if text == UNDEFINED => "undefined".to_owned(),
            Some(value) => to_string(value),
        }
    }

    fn diff(a: Option<&Value>, b: Option<&Value>, path: &str, rows: &mut Vec<String>) {
        if let (Some(Value::Object(a)), Some(Value::Object(b))) = (a, b) {
            let mut keys: Vec<&String> = js_entries(a).into_iter().map(|(key, _)| key).collect();
            for (key, _) in js_entries(b) {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
            for key in keys {
                let next = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                diff(a.get(key), b.get(key), &next, rows);
            }
            return;
        }
        if js(a) != js(b) {
            rows.push(format!("{path}={}", js(b)));
        }
    }

    enum Text {
        Json(Value),
        Raw(&'static str),
    }

    #[derive(Default)]
    struct Spec {
        user: Option<Text>,
        files: Vec<(&'static str, Text)>,
        env: Vec<(&'static str, &'static str)>,
        cli: Option<Value>,
        cwd: Option<&'static str>,
        project_config_path: Option<&'static str>,
    }

    struct Harness {
        root: String,
        home: String,
        lines: Vec<String>,
        defaults: Value,
    }

    impl Harness {
        fn out(&mut self, label: &str, text: &str) {
            let masked = text
                .replace(&self.root, "<ROOT>")
                .replace(&self.home, "<HOME>");
            let units = zc_json::utf16::code_units(&masked).count();
            let shown = if units > 1500 {
                format!("{}...({units})", &masked[..1500])
            } else {
                masked
            };
            self.lines.push(format!("{label}\t{shown}"));
        }

        fn write(path: &str, text: &Text) {
            let parent = crate::skills::roots::dirname(path);
            std::fs::create_dir_all(&parent).expect("the parent directory can be created");
            let content = match text {
                Text::Json(value) => format!("{}\n", to_string_pretty(value, 2)),
                Text::Raw(raw) => (*raw).to_owned(),
            };
            std::fs::write(path, content).expect("the scratch file can be written");
        }

        fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect()
        }

        fn run(&mut self, name: &str, spec: Spec) {
            let dir = format!("{}/{name}", self.root);
            std::fs::create_dir_all(format!("{dir}/repo/.git")).expect("repo/.git");
            let user_path = format!("{dir}/user/config.json");
            if let Some(user) = &spec.user {
                Harness::write(&user_path, user);
            }
            for (rel, text) in &spec.files {
                Harness::write(&format!("{dir}/{rel}"), text);
            }
            let cwd = format!("{dir}/{}", spec.cwd.unwrap_or("repo"));
            std::fs::create_dir_all(&cwd).expect("the working directory can be created");
            let result = create_config(&ConfigFactoryOptions {
                working_directory: Some(cwd),
                env: Harness::env(&spec.env),
                user_config_path: Some(user_path),
                cli_overrides: spec.cli,
                project_config_path: spec.project_config_path.map(|p| format!("{dir}/{p}")),
                home: self.home.clone(),
                ..ConfigFactoryOptions::default()
            });
            let mut rows = Vec::new();
            diff(
                Some(&self.defaults),
                Some(&result.config_json),
                "",
                &mut rows,
            );
            self.out(&format!("{name}.config"), &to_string(&json!(rows)));
            let diagnostics: Vec<Value> = result
                .sources
                .user
                .diagnostics
                .iter()
                .chain(result.sources.project.diagnostics.iter())
                .map(diagnostic_json)
                .collect();
            if !diagnostics.is_empty() {
                self.out(
                    &format!("{name}.diagnostics"),
                    &to_string(&Value::Array(diagnostics)),
                );
            }
            let sources = json!({
                "userLoaded": result.sources.user.loaded,
                "projectPaths": result.sources.project.paths,
                "env": result.sources.env,
                "cli": result.sources.cli,
                "mcpSources": serde_json::to_value(&result.sources.mcp.server_sources)
                    .expect("the sources serialize"),
            });
            self.out(&format!("{name}.sources"), &to_string(&sources));
        }
    }

    /// A diagnostic with its keys in the order the original built it.
    fn diagnostic_json(diagnostic: &ConfigDiagnostic) -> Value {
        let mut map = serde_json::Map::new();
        let code = serde_json::to_value(diagnostic.code).expect("the code serializes");
        let severity = serde_json::to_value(diagnostic.severity).expect("the severity serializes");
        map.insert("code".to_owned(), code);
        let late_file_path = diagnostic.code == ConfigDiagnosticCode::ConfigMcpServerInvalid;
        if !late_file_path && let Some(path) = &diagnostic.file_path {
            map.insert("filePath".to_owned(), Value::from(path.as_str()));
        }
        map.insert(
            "message".to_owned(),
            Value::from(diagnostic.message.as_str()),
        );
        if let Some(path) = &diagnostic.path {
            map.insert("path".to_owned(), Value::from(path.as_str()));
        }
        map.insert("severity".to_owned(), severity);
        if late_file_path && let Some(path) = &diagnostic.file_path {
            map.insert("filePath".to_owned(), Value::from(path.as_str()));
        }
        Value::Object(map)
    }

    fn user(value: Value) -> Spec {
        Spec {
            user: Some(Text::Json(value)),
            ..Spec::default()
        }
    }

    fn every_key() -> Value {
        json!({
            "$schema": "https://example.invalid/schema.json",
            "modelStream": { "idleTimeoutMs": 1234 },
            "permission": { "mode": "plan", "allowedTools": ["Read"], "disallowedTools": ["Bash"], "autoApproveHighRisk": true, "allowMediumRiskInAuto": true },
            "storage": { "dir": "/s/dir", "sessionDbPath": "/s/db.sqlite" },
            "network": { "httpProxy": "http://127.0.0.1:3128", "noProxy": "localhost", "caCertFile": "/s/ca.pem", "timeout": 5000 },
            "features": { "compact": false, "rewind": false, "subagent": false, "memory": false, "skill": false, "mcp": false },
            "memory": { "use": false },
            "mcp": { "servers": { "one": { "type": "stdio", "command": "echo", "args": ["x"] } } },
            "plugins": { "enabled": false, "dirs": ["/p1"], "enabledPlugins": { "a@m": true }, "extraKnownMarketplaces": { "m": { "source": { "source": "directory", "path": "/m" } } }, "options": { "a@m": { "k": 1 } }, "suppressedBuiltins": ["b@m"] },
            "skills": { "enabled": false, "includeInstructions": false, "metadataBudget": 999, "roots": ["/r"] },
            "skill": { "/abs/SKILL.md": { "enable": false } },
            "command": { "/abs/cmd.md": { "enable": false } },
            "logging": { "level": "debug", "format": "json" },
            "ui": { "locale": "zh-CN", "theme": "dark" },
            "toolConcurrency": { "maxConcurrency": 3 },
            "modelAnomalyGuard": { "toolCallWarningThreshold": 7, "repeatedToolCallWarningThreshold": 2, "maxBudgetWarningsPerTurn": 0 },
            "hooks": { "enabled": true, "timeoutMs": 1000, "maxOutputBytes": 100, "events": { "Stop": [{ "hooks": [{ "type": "command", "command": "true" }] }] } }
        })
    }

    fn run_all(harness: &mut Harness) {
        harness.run("everykey-user", user(every_key()));
        harness.run(
            "everykey-project",
            Spec {
                files: vec![("repo/zcode.json", Text::Json(every_key()))],
                ..Spec::default()
            },
        );

        let pairs: Vec<(&str, Value, Value)> = vec![
            (
                "modelStream",
                json!({ "idleTimeoutMs": 1 }),
                json!({ "idleTimeoutMs": 2 }),
            ),
            (
                "permission",
                json!({ "mode": "plan", "allowedTools": ["Read"] }),
                json!({ "disallowedTools": ["Bash"] }),
            ),
            (
                "storage",
                json!({ "dir": "/u/dir", "sessionDbPath": "/u/db" }),
                json!({ "sessionDbPath": "/p/db" }),
            ),
            (
                "network",
                json!({ "httpProxy": "http://u:1", "timeout": 111 }),
                json!({ "noProxy": "p" }),
            ),
            (
                "features",
                json!({ "compact": false, "mcp": false }),
                json!({ "rewind": false }),
            ),
            (
                "skills",
                json!({ "enabled": false, "metadataBudget": 5 }),
                json!({ "roots": ["/p"] }),
            ),
            (
                "logging",
                json!({ "level": "debug", "format": "json" }),
                json!({ "level": "warn" }),
            ),
            (
                "ui",
                json!({ "locale": "zh-CN", "theme": "dark" }),
                json!({ "theme": "light" }),
            ),
            (
                "toolConcurrency",
                json!({ "maxConcurrency": 2 }),
                json!({ "maxConcurrency": 4 }),
            ),
            (
                "modelAnomalyGuard",
                json!({ "toolCallWarningThreshold": 9, "maxBudgetWarningsPerTurn": 1 }),
                json!({ "repeatedToolCallWarningThreshold": 8 }),
            ),
            (
                "skill",
                json!({ "/u/SKILL.md": { "enable": false } }),
                json!({ "/p/SKILL.md": { "enable": false } }),
            ),
            (
                "command",
                json!({ "/u/c.md": { "enable": false } }),
                json!({ "/p/c.md": { "enable": false } }),
            ),
            (
                "plugins",
                json!({ "dirs": ["/u"], "enabledPlugins": { "u@m": true }, "options": { "x@m": { "a": 1, "b": 2 } } }),
                json!({ "dirs": ["/p"], "enabledPlugins": { "p@m": false }, "options": { "x@m": { "b": 3 } }, "extraKnownMarketplaces": { "pm": { "source": { "source": "directory", "path": "/pm" } } } }),
            ),
            (
                "hooks",
                json!({ "enabled": true, "events": { "Stop": [{ "hooks": [{ "type": "command", "command": "u" }] }] } }),
                json!({ "enabled": false, "events": { "Stop": [{ "hooks": [{ "type": "command", "command": "p" }] }] } }),
            ),
            (
                "mcp",
                json!({ "servers": { "u": { "command": "u" }, "both": { "command": "u-both" } } }),
                json!({ "servers": { "p": { "command": "p" }, "both": { "command": "p-both" } } }),
            ),
            ("memory", json!({ "use": false }), json!({})),
        ];
        for (key, user_value, project_value) in pairs {
            let mut user_file = serde_json::Map::new();
            user_file.insert(key.to_owned(), user_value);
            let mut project_file = serde_json::Map::new();
            project_file.insert(key.to_owned(), project_value);
            harness.run(
                &format!("merge-{key}"),
                Spec {
                    user: Some(Text::Json(Value::Object(user_file))),
                    files: vec![("repo/zcode.json", Text::Json(Value::Object(project_file)))],
                    ..Spec::default()
                },
            );
        }

        harness.run(
            "project-four-files",
            Spec {
                cwd: Some("repo/sub"),
                files: vec![
                    ("repo/zcode.json", Text::Json(json!({ "permission": { "mode": "plan" }, "logging": { "level": "debug" }, "mcp": { "servers": { "a": { "command": "a" } } }, "ui": { "theme": "dark" } }))),
                    ("repo/.zcode/config.json", Text::Json(json!({ "permission": { "allowedTools": ["Read"] }, "network": { "timeout": 7 } }))),
                    ("repo/sub/zcode.json", Text::Json(json!({ "logging": { "format": "json" }, "mcp": { "servers": { "b": { "command": "b" } } }, "toolConcurrency": { "maxConcurrency": 2 } }))),
                    ("repo/sub/.zcode/config.json", Text::Json(json!({ "features": { "compact": false }, "ui": { "locale": "zh-CN" } }))),
                ],
                ..Spec::default()
            },
        );
        harness.run(
            "project-no-git",
            Spec {
                cwd: Some("nogit/inner"),
                files: vec![
                    (
                        "nogit/zcode.json",
                        Text::Json(json!({ "logging": { "level": "warn" } })),
                    ),
                    (
                        "nogit/inner/zcode.json",
                        Text::Json(json!({ "ui": { "theme": "light" } })),
                    ),
                ],
                ..Spec::default()
            },
        );
        harness.run(
            "project-explicit-path",
            Spec {
                project_config_path: Some("elsewhere/x.json"),
                files: vec![
                    (
                        "elsewhere/x.json",
                        Text::Json(json!({ "logging": { "level": "error" } })),
                    ),
                    (
                        "repo/zcode.json",
                        Text::Json(
                            json!({ "logging": { "level": "warn" }, "ui": { "theme": "dark" } }),
                        ),
                    ),
                ],
                ..Spec::default()
            },
        );
        harness.run(
            "project-git-file",
            Spec {
                cwd: Some("wt/sub"),
                files: vec![
                    ("wt/.git", Text::Raw("gitdir: /nowhere\n")),
                    (
                        "wt/zcode.json",
                        Text::Json(json!({ "logging": { "level": "warn" } })),
                    ),
                ],
                ..Spec::default()
            },
        );

        harness.run(
            "layers-mode",
            Spec {
                user: Some(Text::Json(json!({ "permission": { "mode": "plan" } }))),
                files: vec![(
                    "repo/zcode.json",
                    Text::Json(json!({ "permission": { "mode": "edit" } })),
                )],
                cli: Some(json!({ "permission": { "mode": "guarded" } })),
                ..Spec::default()
            },
        );
        harness.run(
            "layers-cli-permission-replaces",
            Spec {
                user: Some(Text::Json(
                    json!({ "permission": { "mode": "plan", "allowedTools": ["Read"] } }),
                )),
                cli: Some(json!({ "permission": { "disallowedTools": ["Bash"] } })),
                ..Spec::default()
            },
        );
        harness.run(
            "layers-cli-locale",
            Spec {
                user: Some(Text::Json(
                    json!({ "ui": { "locale": "zh-CN", "theme": "dark" } }),
                )),
                cli: Some(json!({ "ui": { "locale": "en-US" } })),
                ..Spec::default()
            },
        );
        harness.run(
            "layers-env-storage",
            Spec {
                user: Some(Text::Json(json!({ "storage": { "dir": "/u/dir" } }))),
                files: vec![(
                    "repo/zcode.json",
                    Text::Json(json!({ "storage": { "sessionDbPath": "/p/db" } })),
                )],
                env: vec![("ZCODE_SESSION_DB_PATH", "/e/db")],
                ..Spec::default()
            },
        );
        harness.run(
            "layers-env-network",
            Spec {
                user: Some(Text::Json(json!({ "network": { "httpProxy": "http://u:1", "caCertFile": "/u/ca", "timeout": 9 } }))),
                env: vec![("ZCODE_NO_PROXY", "e")],
                ..Spec::default()
            },
        );

        let env_cases: Vec<(&str, Vec<(&'static str, &'static str)>)> = vec![
            (
                "all",
                vec![
                    ("ZCODE_STORAGE_DIR", "/e/s"),
                    ("ZCODE_SESSION_DB_PATH", "/e/db"),
                    ("ZCODE_HTTP_PROXY", "http://e:1"),
                    ("ZCODE_NO_PROXY", "e"),
                    ("ZCODE_AGENT_CA_CERT", "/e/ca"),
                    ("ZCODE_HTTP_TIMEOUT", "42"),
                    ("ZCODE_LOG_FORMAT", "JSON"),
                    ("ZCODE_MAX_TOOL_CONCURRENCY", "6"),
                ],
            ),
            (
                "aliases",
                vec![("ZCODE_SESSION_DB", "/e/alias-db"), ("ZCODE_TIMEOUT", "43")],
            ),
            (
                "both_db_names_order1",
                vec![
                    ("ZCODE_SESSION_DB_PATH", "/e/first"),
                    ("ZCODE_SESSION_DB", "/e/second"),
                ],
            ),
            (
                "bad_numbers",
                vec![
                    ("ZCODE_HTTP_TIMEOUT", "abc"),
                    ("ZCODE_MAX_TOOL_CONCURRENCY", "-3"),
                ],
            ),
            (
                "empty_values",
                vec![
                    ("ZCODE_STORAGE_DIR", ""),
                    ("ZCODE_HTTP_TIMEOUT", ""),
                    ("ZCODE_LOG_FORMAT", ""),
                ],
            ),
            ("log_format_other", vec![("ZCODE_LOG_FORMAT", "xml")]),
            (
                "zcodium_names",
                vec![
                    ("ZCODIUM_STORAGE_DIR", "/e/zcodium-s"),
                    ("ZCODIUM_DATA_BASE_DIR", "/e/base"),
                ],
            ),
            (
                "unrelated",
                vec![
                    ("ZCODE_LOG_LEVEL", "debug"),
                    ("ZCODE_PERMISSION_MODE", "plan"),
                    ("ZCODE_UI_LOCALE", "zh-CN"),
                ],
            ),
        ];
        for (name, env) in env_cases {
            let parsed = parse_env_config(&Harness::env(&env), &EnvConfigOptions::default());
            harness.out(&format!("env-{name}.parseEnvConfig"), &to_string(&parsed));
            harness.run(
                &format!("env-{name}"),
                Spec {
                    env,
                    ..Spec::default()
                },
            );
        }
        let concurrency = get_tool_concurrency_config(&[]).max_concurrency;
        harness.out(
            "env.getToolConcurrencyConfig(process.env)",
            &to_string(&json!({ "maxConcurrency": zc_json::number::canonical(concurrency) })),
        );

        let wrong: Vec<(&str, Value)> = vec![
            (
                "permission.mode",
                json!({ "permission": { "mode": "bogus" } }),
            ),
            (
                "permission.mode.auto",
                json!({ "permission": { "mode": "auto" } }),
            ),
            ("network.timeout", json!({ "network": { "timeout": -1 } })),
            (
                "network.httpProxy.empty",
                json!({ "network": { "httpProxy": "" } }),
            ),
            ("features.mcp", json!({ "features": { "mcp": "yes" } })),
            (
                "features.unknown",
                json!({ "features": { "telemetry": true } }),
            ),
            ("logging.level", json!({ "logging": { "level": "trace" } })),
            ("ui.locale", json!({ "ui": { "locale": "de-DE" } })),
            ("ui.locale.fa", json!({ "ui": { "locale": "fa-IR" } })),
            (
                "skills.metadataBudget",
                json!({ "skills": { "metadataBudget": 0 } }),
            ),
            (
                "skills.abs-path-toggle",
                json!({ "skills": { "/abs/one/SKILL.md": { "enable": false }, "relative": { "enable": true } } }),
            ),
            (
                "toolConcurrency",
                json!({ "toolConcurrency": { "maxConcurrency": 0 } }),
            ),
            (
                "modelAnomalyGuard",
                json!({ "modelAnomalyGuard": { "toolCallWarningThreshold": 1.5 } }),
            ),
            (
                "modelStream",
                json!({ "modelStream": { "idleTimeoutMs": "1" } }),
            ),
            ("storage.dir.empty", json!({ "storage": { "dir": "" } })),
            (
                "hooks.bad-event",
                json!({ "hooks": { "events": { "Bogus": [] } } }),
            ),
            ("hooks.unknown-key", json!({ "hooks": { "foo": 1 } })),
            (
                "top.unknown-keys",
                json!({ "model": "x/y", "provider": { "x": {} }, "foo": 1, "theme": "dark" }),
            ),
            ("top.array", json!([1, 2])),
            ("top.null", Value::Null),
            ("mcp.servers.array", json!({ "mcp": { "servers": [] } })),
            (
                "mcp.server.bad",
                json!({ "mcp": { "servers": { "good": { "command": "ok" }, "bad": { "type": "stdio" }, "nourl": { "type": "http" } } } }),
            ),
            (
                "mcp.server.legacy",
                json!({ "mcp": { "servers": { "l": { "command": "c", "environment": { "A": "1" }, "enable": false, "enabled": true, "timeout": 5, "startup_timeout_sec": 9 }, "r": { "type": "remote", "url": "http://127.0.0.1:1", "http_headers": { "H": "v" } }, "u": { "url": "http://127.0.0.1:2" } } } }),
            ),
            (
                "mcp.server.extra-key",
                json!({ "mcp": { "servers": { "x": { "command": "c", "bogus": 1 } } } }),
            ),
            (
                "plugins.legacy-cua",
                json!({ "plugins": { "enabledPlugins": { "zcode-cua@zcode-plugins-official": true }, "suppressedBuiltins": ["zcode-cua@zcode-plugins-official"], "options": { "zcode-cua@zcode-plugins-official": { "a": 1 } } } }),
            ),
        ];
        for (name, value) in wrong {
            harness.run(&format!("wrong-{name}"), user(value));
        }
        let raw = |text: &'static str| Spec {
            user: Some(Text::Raw(text)),
            ..Spec::default()
        };
        harness.run(
            "wrong-json-syntax",
            raw("{ \"permission\": { \"mode\": \"plan\" }, }\n"),
        );
        harness.run(
            "wrong-json-comment",
            raw("// comment\n{ \"permission\": { \"mode\": \"plan\" } }\n"),
        );
        harness.run("wrong-empty-file", raw(""));
        harness.run(
            "wrong-bom",
            raw("\u{feff}{ \"permission\": { \"mode\": \"plan\" } }\n"),
        );
        harness.run(
            "project-hooks-pending",
            Spec {
                files: vec![("repo/zcode.json", Text::Json(json!({ "hooks": { "events": { "Stop": [{ "hooks": [{ "type": "command", "command": "true" }] }] } }, "logging": { "level": "warn" } })))],
                ..Spec::default()
            },
        );
        harness.run(
            "project-bad-file-others-kept",
            Spec {
                cwd: Some("repo/sub"),
                files: vec![
                    (
                        "repo/zcode.json",
                        Text::Json(json!({ "logging": { "level": "warn" } })),
                    ),
                    ("repo/sub/zcode.json", Text::Raw("{ bad")),
                ],
                ..Spec::default()
            },
        );
        harness.run(
            "project-mcp-cwd",
            Spec {
                files: vec![
                    ("repo/zcode.json", Text::Json(json!({ "mcp": { "servers": { "rel": { "command": "c", "cwd": "tools" }, "none": { "command": "c" }, "abs": { "command": "c", "cwd": "/abs" } } } }))),
                    ("repo/.zcode/config.json", Text::Json(json!({}))),
                ],
                ..Spec::default()
            },
        );
        harness.run(
            "user-mcp-cwd",
            user(json!({ "mcp": { "servers": { "rel": { "command": "c", "cwd": "tools" } } } })),
        );

        let dir = format!("{}/storage-dir/repo", harness.root);
        std::fs::create_dir_all(format!("{dir}/.git")).expect("storage-dir/repo/.git");
        std::fs::write(
            format!("{dir}/zcode.json"),
            r#"{"storage":{"dir":"/p/storage"}}"#,
        )
        .expect("the project file can be written");
        let home = harness.home.clone();
        let project = resolve_workspace_storage_dir(&[], &dir, &home);
        harness.out("resolveWorkspaceStorageDir.project", &project);
        let env = Harness::env(&[("ZCODE_STORAGE_DIR", "/e/storage")]);
        let from_env = resolve_workspace_storage_dir(&env, &dir, &home);
        harness.out("resolveWorkspaceStorageDir.env", &from_env);
        let empty = format!("{}/empty", harness.root);
        let none = resolve_workspace_storage_dir(&[], &empty, &home);
        harness.out("resolveWorkspaceStorageDir.none", &none);
    }

    #[test]
    fn the_68_create_config_cases_print_what_the_original_printed() {
        let root_dir = scratch("cases");
        let root = root_dir.display().to_string();
        std::fs::create_dir_all(format!("{root}/.git")).expect("root .git");
        std::fs::create_dir_all(format!("{root}/empty")).expect("root/empty");
        let home = format!("{root}/home");
        std::fs::create_dir_all(&home).expect("scratch home");
        let defaults_result = create_config(&ConfigFactoryOptions {
            working_directory: Some(format!("{root}/empty")),
            skip_user_config: true,
            home: home.clone(),
            ..ConfigFactoryOptions::default()
        });
        let mut defaults = defaults_result.config_json.clone();
        let timeout = defaults["network"]["timeout"].clone();
        defaults["network"] = json!({
            "httpProxy": UNDEFINED, "noProxy": UNDEFINED, "caCertFile": UNDEFINED, "timeout": timeout
        });
        let mut harness = Harness {
            root,
            home,
            lines: Vec::new(),
            defaults,
        };
        let defaults_line = to_string(&defaults_result.config_json);
        harness.out("defaults", &defaults_line);
        run_all(&mut harness);

        let actual_file = root_dir.join("actual.txt");
        std::fs::write(&actual_file, harness.lines.join("\n") + "\n").expect("actual printout");
        let expected: Vec<String> = EXPECTED
            .lines()
            .map(|line| line.replace("<BOM>", "\u{feff}"))
            .collect();
        let cases = harness
            .lines
            .iter()
            .filter(|line| {
                line.split('\t')
                    .next()
                    .is_some_and(|l| l.ends_with(".sources"))
            })
            .count();
        assert_eq!(cases, 68, "case count");
        for (index, (actual, expected)) in harness.lines.iter().zip(&expected).enumerate() {
            assert_eq!(
                actual,
                expected,
                "line {} differs (whole printout: {})",
                index + 1,
                actual_file.display()
            );
        }
        assert_eq!(harness.lines.len(), expected.len(), "line count");
    }

    /// One case of section K of `lanes/t4/config_sources_probe.ts`: the files of a case
    /// directory (`home/.polybius/cli/config.json` is the user file), the variables, the command
    /// line patch, the working directory and the key paths asked.
    struct SourceCase {
        name: &'static str,
        user: Option<Value>,
        files: Vec<(&'static str, Value)>,
        env: Vec<(&'static str, &'static str)>,
        cli: Option<Value>,
        cwd: &'static str,
        paths: &'static [&'static str],
    }

    fn source_case(name: &'static str, paths: &'static [&'static str]) -> SourceCase {
        SourceCase {
            name,
            user: None,
            files: Vec::new(),
            env: Vec::new(),
            cli: None,
            cwd: "repo",
            paths,
        }
    }

    /// The probe's cases, in its order.
    fn source_cases() -> Vec<SourceCase> {
        const IDLE: &str = "modelStream.idleTimeoutMs";
        let server = |command: &str| json!({ "command": command });
        vec![
            source_case("none", &[IDLE, "ui.locale"]),
            SourceCase {
                user: Some(json!({ "modelStream": { "idleTimeoutMs": 600000 } })),
                ..source_case("user-600000", &[IDLE])
            },
            SourceCase {
                user: Some(json!({ "modelStream": { "idleTimeoutMs": 600000 } })),
                files: vec![("repo/zcode.json", json!({ "modelStream": {} }))],
                ..source_case("user-600000-project-empty", &[IDLE])
            },
            SourceCase {
                user: Some(json!({ "modelStream": { "idleTimeoutMs": 5000 } })),
                files: vec![(
                    "repo/zcode.json",
                    json!({ "modelStream": { "idleTimeoutMs": 7000 } }),
                )],
                ..source_case("user-project", &[IDLE])
            },
            SourceCase {
                user: Some(json!({ "modelStream": { "idleTimeoutMs": 5000 } })),
                files: vec![
                    (
                        "repo/zcode.json",
                        json!({ "modelStream": { "idleTimeoutMs": 7000 } }),
                    ),
                    (
                        "repo/sub/.zcode/config.json",
                        json!({ "ui": { "theme": "dark" } }),
                    ),
                ],
                cwd: "repo/sub",
                ..source_case("deeper-file-without-key", &[IDLE, "ui.theme", "ui.locale"])
            },
            SourceCase {
                user: Some(json!({ "modelStream": { "idleTimeoutMs": -1 } })),
                ..source_case("user-invalid", &[IDLE])
            },
            SourceCase {
                user: Some(json!({ "ui": { "locale": "zh-CN" } })),
                files: vec![("repo/zcode.json", json!({ "ui": { "theme": "light" } }))],
                ..source_case("ui-object-replaced", &["ui.locale", "ui.theme"])
            },
            SourceCase {
                user: Some(json!({ "storage": { "dir": "~/a", "sessionDbPath": "~/s.db" } })),
                env: vec![("ZCODE_STORAGE_DIR", "/x")],
                ..source_case("env-storage", &["storage.dir", "storage.sessionDbPath"])
            },
            SourceCase {
                user: Some(json!({ "permission": { "mode": "build", "allowedTools": ["Read"] } })),
                cli: Some(json!({ "permission": { "mode": "plan" } })),
                ..source_case(
                    "cli-permission",
                    &["permission.mode", "permission.allowedTools"],
                )
            },
            SourceCase {
                user: Some(json!({ "features": { "mcp": false } })),
                files: vec![("repo/zcode.json", json!({ "features": { "mcp": true } }))],
                ..source_case("features", &["features.mcp", "features.compact"])
            },
            SourceCase {
                user: Some(json!({ "plugins": { "dirs": ["/u"] } })),
                files: vec![("repo/zcode.json", json!({ "plugins": { "dirs": ["/p"] } }))],
                ..source_case("plugin-dirs", &["plugins.dirs", "plugins.enabled"])
            },
            SourceCase {
                files: vec![
                    (
                        "repo/zcode.json",
                        json!({ "mcp": { "servers": { "p": server("a") } } }),
                    ),
                    (
                        "repo/sub/zcode.json",
                        json!({ "mcp": { "servers": { "q": server("b") } } }),
                    ),
                ],
                cwd: "repo/sub",
                ..source_case("mcp-deeper-servers", &["mcp.servers.p", "mcp.servers.q"])
            },
            SourceCase {
                files: vec![
                    (
                        "repo/zcode.json",
                        json!({ "mcp": { "servers": { "p": server("a") } } }),
                    ),
                    ("repo/sub/zcode.json", json!({ "ui": { "theme": "dark" } })),
                ],
                cwd: "repo/sub",
                ..source_case("mcp-deeper-ui", &["mcp.servers.p"])
            },
            SourceCase {
                user: Some(json!({ "mcp": { "servers": { "u": server("user") } } })),
                files: vec![(
                    "repo/zcode.json",
                    json!({ "mcp": { "servers": { "u": server("project") } } }),
                )],
                ..source_case("mcp-user-shadows", &["mcp.servers.u"])
            },
            SourceCase {
                user: Some(json!({ "toolConcurrency": { "maxConcurrency": 3 } })),
                env: vec![("ZCODE_MAX_TOOL_CONCURRENCY", "4")],
                ..source_case("env-concurrency", &["toolConcurrency.maxConcurrency"])
            },
        ]
    }

    fn write_json(path: &str, value: &Value) {
        if let Some(parent) = std::path::Path::new(path).parent() {
            std::fs::create_dir_all(parent).expect("the parent directory can be created");
        }
        std::fs::write(path, to_string_pretty(value, 2) + "\n").expect("the file can be written");
    }

    #[test]
    fn the_source_of_a_key_is_the_layer_the_originals_flip_test_names() {
        let root_dir = scratch("sources");
        let root = root_dir.display().to_string();
        let mut lines = Vec::new();
        for case in source_cases() {
            let dir = format!("{root}/K/{}", case.name);
            std::fs::create_dir_all(format!("{dir}/repo/.git")).expect("the case .git");
            let user_path = format!("{dir}/home/.polybius/cli/config.json");
            if let Some(user) = &case.user {
                write_json(&user_path, user);
            }
            for (relative, value) in &case.files {
                write_json(&format!("{dir}/{relative}"), value);
            }
            let cwd = format!("{dir}/{}", case.cwd);
            std::fs::create_dir_all(&cwd).expect("the case working directory");
            let (result, layers) = create_config_with_layers(&ConfigFactoryOptions {
                working_directory: Some(cwd),
                user_config_path: Some(user_path),
                env: case
                    .env
                    .iter()
                    .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                    .collect(),
                cli_overrides: case.cli.clone(),
                home: format!("{dir}/home"),
                ..ConfigFactoryOptions::default()
            });
            assert_eq!(
                effective_config_json(&layers),
                result.config_json,
                "{}: the layers merge to the loaded value",
                case.name
            );
            let prefix = format!("{dir}/");
            for dotted in case.paths {
                let path: Vec<&str> = dotted.split('.').collect();
                let value = result.config_json.pointer(&pointer_of(&path));
                let mut labels: Vec<String> = config_key_source_layers(&layers, &path)
                    .into_iter()
                    .map(|index| {
                        let layer = &layers[index];
                        let file = layer.path.as_deref().unwrap_or_default();
                        match layer.scope {
                            ConfigScope::User => "user".to_owned(),
                            ConfigScope::Project => {
                                format!("project:{}", file.strip_prefix(&prefix).unwrap_or(file))
                            }
                            ConfigScope::Env => "env".to_owned(),
                            ConfigScope::Cli => "cli".to_owned(),
                            _ => "system".to_owned(),
                        }
                    })
                    .collect();
                if value.is_some() && labels.is_empty() {
                    labels.push("default".to_owned());
                }
                let labels = to_string(&json!(labels));
                let row = match value {
                    Some(value) => {
                        format!("{{\"value\":{},\"sources\":{labels}}}", to_string(value))
                    }
                    None => format!("{{\"sources\":{labels}}}"),
                };
                lines.push(format!(
                    "K.{}.{dotted}\t{}",
                    case.name,
                    row.replace(&root, "<ROOT>")
                ));
            }
        }
        let expected: Vec<&str> = EXPECTED_SOURCES.lines().collect();
        for (index, (actual, expected)) in lines.iter().zip(&expected).enumerate() {
            assert_eq!(actual, expected, "line {}", index + 1);
        }
        assert_eq!(lines.len(), expected.len(), "line count");
        assert_eq!(lines.len(), 24, "the probe's K lines");
    }

    /// Section K of the probe's printout (`lanes/t4/scratch/sources-out/1796210154291.txt`).
    const EXPECTED_SOURCES: &str = r##"K.none.modelStream.idleTimeoutMs	{"value":600000,"sources":["default"]}
K.none.ui.locale	{"value":"en-US","sources":["default"]}
K.user-600000.modelStream.idleTimeoutMs	{"value":600000,"sources":["user"]}
K.user-600000-project-empty.modelStream.idleTimeoutMs	{"value":600000,"sources":["default"]}
K.user-project.modelStream.idleTimeoutMs	{"value":7000,"sources":["project:repo/zcode.json"]}
K.deeper-file-without-key.modelStream.idleTimeoutMs	{"value":7000,"sources":["project:repo/zcode.json"]}
K.deeper-file-without-key.ui.theme	{"value":"dark","sources":["project:repo/sub/.zcode/config.json"]}
K.deeper-file-without-key.ui.locale	{"value":"en-US","sources":["default"]}
K.user-invalid.modelStream.idleTimeoutMs	{"value":600000,"sources":["default"]}
K.ui-object-replaced.ui.locale	{"value":"en-US","sources":["default"]}
K.ui-object-replaced.ui.theme	{"value":"light","sources":["project:repo/zcode.json"]}
K.env-storage.storage.dir	{"value":"/x","sources":["env"]}
K.env-storage.storage.sessionDbPath	{"value":"~/.polybius/cli/db/db.sqlite","sources":["default"]}
K.cli-permission.permission.mode	{"value":"plan","sources":["cli"]}
K.cli-permission.permission.allowedTools	{"value":[],"sources":["default"]}
K.features.features.mcp	{"value":true,"sources":["project:repo/zcode.json"]}
K.features.features.compact	{"value":true,"sources":["default"]}
K.plugin-dirs.plugins.dirs	{"value":["/u","/p"],"sources":["user","project:repo/zcode.json"]}
K.plugin-dirs.plugins.enabled	{"value":true,"sources":["default"]}
K.mcp-deeper-servers.mcp.servers.p	{"sources":[]}
K.mcp-deeper-servers.mcp.servers.q	{"value":{"type":"stdio","command":"b","cwd":"<ROOT>/K/mcp-deeper-servers/repo/sub"},"sources":["project:repo/sub/zcode.json"]}
K.mcp-deeper-ui.mcp.servers.p	{"value":{"type":"stdio","command":"a","cwd":"<ROOT>/K/mcp-deeper-ui/repo"},"sources":["project:repo/zcode.json"]}
K.mcp-user-shadows.mcp.servers.u	{"value":{"type":"stdio","command":"user"},"sources":["user"]}
K.env-concurrency.toolConcurrency.maxConcurrency	{"value":4,"sources":["env"]}
"##;

    /// The probe's printout (`<BOM>` stands for U+FEFF). It was taken under bun; the five messages
    /// of a file that is no JSON are node's for the same inputs (engine_errors_probe.out of lane
    /// t23, node v26.15.0; 24.14.0, which the original's package names, is not measured).
    const EXPECTED: &str = r##"defaults	{"modelStream":{"idleTimeoutMs":600000},"permission":{"mode":"build","allowedTools":[],"disallowedTools":[],"autoApproveHighRisk":false,"allowMediumRiskInAuto":false},"storage":{"dir":"~/.polybius","sessionDbPath":"~/.polybius/cli/db/db.sqlite"},"network":{"timeout":180000},"features":{"compact":true,"rewind":true,"subagent":true,"memory":true,"skill":true,"mcp":true},"memory":{"use":true},"mcp":{"servers":{}},"plugins":{"dirs":[],"enabled":true,"enabledPlugins":{},"extraKnownMarketplaces":{},"options":{},"suppressedBuiltins":[]},"skills":{"enabled":true,"includeInstructions":true,"metadataBudget":20000,"roots":[]},"skillOverrides":{},"commandOverrides":{},"logging":{"level":"info","format":"text"},"toolConcurrency":{"maxConcurrency":10},"modelAnomalyGuard":{"maxBudgetWarningsPerTurn":3,"repeatedToolCallWarningThreshold":3},"hooks":{"enabled":false,"events":{},"maxOutputBytes":32768,"timeoutMs":60000},"ui":{"locale":"en-US","theme":"auto"}}
everykey-user.config	["modelStream.idleTimeoutMs=1234","permission.mode=\"plan\"","permission.allowedTools=[\"Read\"]","permission.disallowedTools=[\"Bash\"]","permission.autoApproveHighRisk=true","permission.allowMediumRiskInAuto=true","storage.dir=\"/s/dir\"","storage.sessionDbPath=\"/s/db.sqlite\"","network.httpProxy=\"http://127.0.0.1:3128\"","network.noProxy=\"localhost\"","network.caCertFile=\"/s/ca.pem\"","network.timeout=5000","features.compact=false","features.rewind=false","features.subagent=false","features.memory=false","features.skill=false","features.mcp=false","memory.use=false","mcp.servers.one={\"type\":\"stdio\",\"command\":\"echo\",\"args\":[\"x\"]}","plugins.dirs=[\"/p1\"]","plugins.enabled=false","plugins.enabledPlugins.a@m=true","plugins.extraKnownMarketplaces.m={\"source\":{\"source\":\"directory\",\"path\":\"/m\"}}","plugins.options.a@m={\"k\":1}","plugins.suppressedBuiltins=[\"b@m\"]","skills.enabled=false","skills.includeInstructions=false","skills.metadataBudget=999","skills.roots=[\"/r\"]","skillOverrides./abs/SKILL.md={\"enable\":false}","commandOverrides./abs/cmd.md={\"enable\":false}","logging.level=\"debug\"","logging.format=\"json\"","toolConcurrency.maxConcurrency=3","modelAnomalyGuard.maxBudgetWarningsPerTurn=0","modelAnomalyGuard.repeatedToolCallWarningThreshold=2","modelAnomalyGuard.toolCallWarningThreshold=7","hooks.enabled=true","hooks.events.Stop=[{\"hooks\":[{\"type\":\"command\",\"command\":\"true\",\"source\":{\"kind\":\"user\",\"path\":\"<ROOT>/everykey...(1623)
everykey-user.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{"one":"user"}}
everykey-project.config	["modelStream.idleTimeoutMs=1234","permission.mode=\"plan\"","permission.allowedTools=[\"Read\"]","permission.disallowedTools=[\"Bash\"]","permission.autoApproveHighRisk=true","permission.allowMediumRiskInAuto=true","storage.dir=\"/s/dir\"","storage.sessionDbPath=\"/s/db.sqlite\"","network.httpProxy=\"http://127.0.0.1:3128\"","network.noProxy=\"localhost\"","network.caCertFile=\"/s/ca.pem\"","network.timeout=5000","features.compact=false","features.rewind=false","features.subagent=false","features.memory=false","features.skill=false","features.mcp=false","memory.use=false","mcp.servers.one={\"type\":\"stdio\",\"command\":\"echo\",\"args\":[\"x\"],\"cwd\":\"<ROOT>/everykey-project/repo\"}","plugins.dirs=[\"/p1\"]","plugins.enabled=false","plugins.enabledPlugins.a@m=true","plugins.options.a@m={\"k\":1}","plugins.suppressedBuiltins=[\"b@m\"]","skills.enabled=false","skills.includeInstructions=false","skills.metadataBudget=999","skills.roots=[\"/r\"]","skillOverrides./abs/SKILL.md={\"enable\":false}","commandOverrides./abs/cmd.md={\"enable\":false}","logging.level=\"debug\"","logging.format=\"json\"","toolConcurrency.maxConcurrency=3","modelAnomalyGuard.maxBudgetWarningsPerTurn=0","modelAnomalyGuard.repeatedToolCallWarningThreshold=2","modelAnomalyGuard.toolCallWarningThreshold=7","ui.locale=\"zh-CN\"","ui.theme=\"dark\""]
everykey-project.diagnostics	[{"code":"config_project_hooks_pending_trust","filePath":"<ROOT>/everykey-project/repo/zcode.json","message":"Project hooks are pending workspace trust and remain blocked","path":"hooks","severity":"warning"}]
everykey-project.sources	{"userLoaded":false,"projectPaths":["<ROOT>/everykey-project/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{"one":"project"}}
merge-modelStream.config	["modelStream.idleTimeoutMs=2"]
merge-modelStream.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-modelStream/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-permission.config	["permission.disallowedTools=[\"Bash\"]"]
merge-permission.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-permission/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-storage.config	["storage.sessionDbPath=\"/p/db\""]
merge-storage.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-storage/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-network.config	["network.noProxy=\"p\""]
merge-network.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-network/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-features.config	["features.rewind=false"]
merge-features.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-features/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-skills.config	["skills.roots=[\"/p\"]"]
merge-skills.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-skills/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-logging.config	["logging.level=\"warn\""]
merge-logging.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-logging/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-ui.config	["ui.theme=\"light\""]
merge-ui.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-ui/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-toolConcurrency.config	["toolConcurrency.maxConcurrency=4"]
merge-toolConcurrency.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-toolConcurrency/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-modelAnomalyGuard.config	["modelAnomalyGuard.repeatedToolCallWarningThreshold=8"]
merge-modelAnomalyGuard.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-modelAnomalyGuard/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-skill.config	["skillOverrides./p/SKILL.md={\"enable\":false}"]
merge-skill.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-skill/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-command.config	["commandOverrides./p/c.md={\"enable\":false}"]
merge-command.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-command/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-plugins.config	["plugins.dirs=[\"/u\",\"/p\"]","plugins.enabledPlugins.u@m=true","plugins.enabledPlugins.p@m=false","plugins.options.x@m={\"a\":1,\"b\":3}"]
merge-plugins.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-plugins/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-hooks.config	["hooks.enabled=true","hooks.events.Stop=[{\"hooks\":[{\"type\":\"command\",\"command\":\"u\",\"source\":{\"kind\":\"user\",\"path\":\"<ROOT>/merge-hooks/user/config.json\"}}]}]"]
merge-hooks.diagnostics	[{"code":"config_project_hooks_pending_trust","filePath":"<ROOT>/merge-hooks/repo/zcode.json","message":"Project hooks are pending workspace trust and remain blocked","path":"hooks","severity":"warning"}]
merge-hooks.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-hooks/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
merge-mcp.config	["mcp.servers.p={\"type\":\"stdio\",\"command\":\"p\",\"cwd\":\"<ROOT>/merge-mcp/repo\"}","mcp.servers.both={\"type\":\"stdio\",\"command\":\"u-both\"}","mcp.servers.u={\"type\":\"stdio\",\"command\":\"u\"}"]
merge-mcp.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-mcp/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{"p":"project","both":"user","u":"user"}}
merge-memory.config	[]
merge-memory.sources	{"userLoaded":true,"projectPaths":["<ROOT>/merge-memory/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
project-four-files.config	["permission.allowedTools=[\"Read\"]","network.timeout=7","features.compact=false","mcp.servers.b={\"type\":\"stdio\",\"command\":\"b\",\"cwd\":\"<ROOT>/project-four-files/repo/sub\"}","logging.format=\"json\"","toolConcurrency.maxConcurrency=2","ui.locale=\"zh-CN\""]
project-four-files.sources	{"userLoaded":false,"projectPaths":["<ROOT>/project-four-files/repo/zcode.json","<ROOT>/project-four-files/repo/.zcode/config.json","<ROOT>/project-four-files/repo/sub/zcode.json","<ROOT>/project-four-files/repo/sub/.zcode/config.json"],"env":false,"cli":false,"mcpSources":{"b":"project"}}
project-no-git.config	["logging.level=\"warn\"","ui.theme=\"light\""]
project-no-git.sources	{"userLoaded":false,"projectPaths":["<ROOT>/project-no-git/nogit/zcode.json","<ROOT>/project-no-git/nogit/inner/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
project-explicit-path.config	["logging.level=\"error\"","ui.theme=\"dark\""]
project-explicit-path.sources	{"userLoaded":false,"projectPaths":["<ROOT>/project-explicit-path/repo/zcode.json","<ROOT>/project-explicit-path/elsewhere/x.json"],"env":false,"cli":false,"mcpSources":{}}
project-git-file.config	["logging.level=\"warn\""]
project-git-file.sources	{"userLoaded":false,"projectPaths":["<ROOT>/project-git-file/wt/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
layers-mode.config	["permission.mode=\"guarded\""]
layers-mode.sources	{"userLoaded":true,"projectPaths":["<ROOT>/layers-mode/repo/zcode.json"],"env":false,"cli":true,"mcpSources":{}}
layers-cli-permission-replaces.config	["permission.disallowedTools=[\"Bash\"]"]
layers-cli-permission-replaces.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":true,"mcpSources":{}}
layers-cli-locale.config	[]
layers-cli-locale.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":true,"mcpSources":{}}
layers-env-storage.config	["storage.sessionDbPath=\"/e/db\""]
layers-env-storage.sources	{"userLoaded":true,"projectPaths":["<ROOT>/layers-env-storage/repo/zcode.json"],"env":true,"cli":false,"mcpSources":{}}
layers-env-network.config	["network.noProxy=\"e\""]
layers-env-network.sources	{"userLoaded":true,"projectPaths":[],"env":true,"cli":false,"mcpSources":{}}
env-all.parseEnvConfig	{"storage":{"dir":"/e/s","sessionDbPath":"/e/db"},"network":{"httpProxy":"http://e:1","noProxy":"e","caCertFile":"/e/ca","timeout":42},"logging":{"format":"json"},"toolConcurrency":{"maxConcurrency":6}}
env-all.config	["storage.dir=\"/e/s\"","storage.sessionDbPath=\"/e/db\"","network.httpProxy=\"http://e:1\"","network.noProxy=\"e\"","network.caCertFile=\"/e/ca\"","network.timeout=42","logging.format=\"json\"","toolConcurrency.maxConcurrency=6"]
env-all.sources	{"userLoaded":false,"projectPaths":[],"env":true,"cli":false,"mcpSources":{}}
env-aliases.parseEnvConfig	{"storage":{"sessionDbPath":"/e/alias-db"},"network":{"timeout":43}}
env-aliases.config	["storage.sessionDbPath=\"/e/alias-db\"","network.timeout=43"]
env-aliases.sources	{"userLoaded":false,"projectPaths":[],"env":true,"cli":false,"mcpSources":{}}
env-both_db_names_order1.parseEnvConfig	{"storage":{"sessionDbPath":"/e/second"}}
env-both_db_names_order1.config	["storage.sessionDbPath=\"/e/second\""]
env-both_db_names_order1.sources	{"userLoaded":false,"projectPaths":[],"env":true,"cli":false,"mcpSources":{}}
env-bad_numbers.parseEnvConfig	{"network":{"timeout":0},"toolConcurrency":{"maxConcurrency":-3}}
env-bad_numbers.config	["network.timeout=0","toolConcurrency.maxConcurrency=-3"]
env-bad_numbers.sources	{"userLoaded":false,"projectPaths":[],"env":true,"cli":false,"mcpSources":{}}
env-empty_values.parseEnvConfig	{"storage":{"dir":""},"network":{"timeout":0},"logging":{"format":"text"}}
env-empty_values.config	["network.timeout=0"]
env-empty_values.sources	{"userLoaded":false,"projectPaths":[],"env":true,"cli":false,"mcpSources":{}}
env-log_format_other.parseEnvConfig	{"logging":{"format":"text"}}
env-log_format_other.config	[]
env-log_format_other.sources	{"userLoaded":false,"projectPaths":[],"env":true,"cli":false,"mcpSources":{}}
env-zcodium_names.parseEnvConfig	{}
env-zcodium_names.config	[]
env-zcodium_names.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
env-unrelated.parseEnvConfig	{}
env-unrelated.config	[]
env-unrelated.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
env.getToolConcurrencyConfig(process.env)	{"maxConcurrency":10}
wrong-permission.mode.config	[]
wrong-permission.mode.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-permission.mode/user/config.json","message":"permission.mode: Invalid option: expected one of \"plan\"|\"build\"|\"edit\"|\"yolo\"|\"guarded\"|\"auto\"","severity":"error"}]
wrong-permission.mode.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-permission.mode.auto.config	["permission.mode=\"auto\""]
wrong-permission.mode.auto.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-network.timeout.config	[]
wrong-network.timeout.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-network.timeout/user/config.json","message":"network.timeout: Too small: expected number to be >0","severity":"error"}]
wrong-network.timeout.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-network.httpProxy.empty.config	[]
wrong-network.httpProxy.empty.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-network.httpProxy.empty/user/config.json","message":"network.httpProxy: Too small: expected string to have >=1 characters","severity":"error"}]
wrong-network.httpProxy.empty.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-features.mcp.config	[]
wrong-features.mcp.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-features.mcp/user/config.json","message":"features.mcp: Invalid input: expected boolean, received string","severity":"error"}]
wrong-features.mcp.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-features.unknown.config	[]
wrong-features.unknown.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-logging.level.config	[]
wrong-logging.level.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-logging.level/user/config.json","message":"logging.level: Invalid option: expected one of \"debug\"|\"info\"|\"warn\"|\"error\"","severity":"error"}]
wrong-logging.level.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-ui.locale.config	[]
wrong-ui.locale.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-ui.locale/user/config.json","message":"ui.locale: Invalid option: expected one of \"auto\"|\"en-US\"|\"zh-CN\"|\"fa-IR\"","severity":"error"}]
wrong-ui.locale.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-ui.locale.fa.config	["ui.locale=\"fa-IR\""]
wrong-ui.locale.fa.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-skills.metadataBudget.config	[]
wrong-skills.metadataBudget.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-skills.metadataBudget/user/config.json","message":"skills.metadataBudget: Too small: expected number to be >0","severity":"error"}]
wrong-skills.metadataBudget.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-skills.abs-path-toggle.config	["skillOverrides./abs/one/SKILL.md={\"enable\":false}"]
wrong-skills.abs-path-toggle.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-toolConcurrency.config	[]
wrong-toolConcurrency.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-toolConcurrency/user/config.json","message":"toolConcurrency.maxConcurrency: Too small: expected number to be >0","severity":"error"}]
wrong-toolConcurrency.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-modelAnomalyGuard.config	[]
wrong-modelAnomalyGuard.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-modelAnomalyGuard/user/config.json","message":"modelAnomalyGuard.toolCallWarningThreshold: Invalid input: expected int, received number","severity":"error"}]
wrong-modelAnomalyGuard.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-modelStream.config	[]
wrong-modelStream.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-modelStream/user/config.json","message":"modelStream.idleTimeoutMs: Invalid input: expected number, received string","severity":"error"}]
wrong-modelStream.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-storage.dir.empty.config	[]
wrong-storage.dir.empty.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-storage.dir.empty/user/config.json","message":"storage.dir: Too small: expected string to have >=1 characters","severity":"error"}]
wrong-storage.dir.empty.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-hooks.bad-event.config	[]
wrong-hooks.bad-event.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-hooks.bad-event/user/config.json","message":"hooks.events: Unrecognized key: \"Bogus\"","severity":"error"}]
wrong-hooks.bad-event.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-hooks.unknown-key.config	[]
wrong-hooks.unknown-key.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-hooks.unknown-key/user/config.json","message":"hooks: Unrecognized key: \"foo\"","severity":"error"}]
wrong-hooks.unknown-key.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-top.unknown-keys.config	[]
wrong-top.unknown-keys.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-top.array.config	[]
wrong-top.array.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-top.array/user/config.json","message":"<config>: Invalid input: expected object, received array","severity":"error"}]
wrong-top.array.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-top.null.config	[]
wrong-top.null.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-top.null/user/config.json","message":"<config>: Invalid input: expected object, received null","severity":"error"}]
wrong-top.null.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-mcp.servers.array.config	[]
wrong-mcp.servers.array.diagnostics	[{"code":"config_mcp_server_invalid","message":"mcp.servers must be a JSON object; ignoring all MCP servers.","path":"mcp.servers","severity":"warning","filePath":"<ROOT>/wrong-mcp.servers.array/user/config.json"}]
wrong-mcp.servers.array.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-mcp.server.bad.config	["mcp.servers.good={\"type\":\"stdio\",\"command\":\"ok\"}"]
wrong-mcp.server.bad.diagnostics	[{"code":"config_mcp_server_invalid","message":"command: Invalid input: expected string, received undefined","path":"mcp.servers.bad","severity":"warning","filePath":"<ROOT>/wrong-mcp.server.bad/user/config.json"},{"code":"config_mcp_server_invalid","message":"url: Invalid input: expected string, received undefined","path":"mcp.servers.nourl","severity":"warning","filePath":"<ROOT>/wrong-mcp.server.bad/user/config.json"}]
wrong-mcp.server.bad.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{"good":"user"}}
wrong-mcp.server.legacy.config	["mcp.servers.l={\"enabled\":false,\"type\":\"stdio\",\"command\":\"c\",\"env\":{\"A\":\"1\"}}","mcp.servers.r={\"type\":\"http\",\"url\":\"http://127.0.0.1:1\",\"headers\":{\"H\":\"v\"}}","mcp.servers.u={\"type\":\"http\",\"url\":\"http://127.0.0.1:2\"}"]
wrong-mcp.server.legacy.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{"l":"user","r":"user","u":"user"}}
wrong-mcp.server.extra-key.config	[]
wrong-mcp.server.extra-key.diagnostics	[{"code":"config_mcp_server_invalid","message":"<server>: Unrecognized key: \"bogus\"","path":"mcp.servers.x","severity":"warning","filePath":"<ROOT>/wrong-mcp.server.extra-key/user/config.json"}]
wrong-mcp.server.extra-key.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-plugins.legacy-cua.config	["plugins.enabledPlugins.computer-use@zcode-plugins-official=true","plugins.options.computer-use@zcode-plugins-official={\"a\":1}","plugins.suppressedBuiltins=[\"computer-use@zcode-plugins-official\"]"]
wrong-plugins.legacy-cua.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-json-syntax.config	[]
wrong-json-syntax.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-json-syntax/user/config.json","message":"Expected double-quoted property name in JSON at position 36 (line 1 column 37)","severity":"error"}]
wrong-json-syntax.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-json-comment.config	[]
wrong-json-comment.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-json-comment/user/config.json","message":"Unexpected token '/', \"// comment\"... is not valid JSON","severity":"error"}]
wrong-json-comment.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-empty-file.config	[]
wrong-empty-file.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-empty-file/user/config.json","message":"Unexpected end of JSON input","severity":"error"}]
wrong-empty-file.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
wrong-bom.config	[]
wrong-bom.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/wrong-bom/user/config.json","message":"Unexpected token '<BOM>', \"<BOM>{ \"permis\"... is not valid JSON","severity":"error"}]
wrong-bom.sources	{"userLoaded":false,"projectPaths":[],"env":false,"cli":false,"mcpSources":{}}
project-hooks-pending.config	["logging.level=\"warn\""]
project-hooks-pending.diagnostics	[{"code":"config_project_hooks_pending_trust","filePath":"<ROOT>/project-hooks-pending/repo/zcode.json","message":"Project hooks are pending workspace trust and remain blocked","path":"hooks","severity":"warning"}]
project-hooks-pending.sources	{"userLoaded":false,"projectPaths":["<ROOT>/project-hooks-pending/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
project-bad-file-others-kept.config	["logging.level=\"warn\""]
project-bad-file-others-kept.diagnostics	[{"code":"config_file_invalid","filePath":"<ROOT>/project-bad-file-others-kept/repo/sub/zcode.json","message":"Expected property name or '}' in JSON at position 2 (line 1 column 3)","severity":"error"}]
project-bad-file-others-kept.sources	{"userLoaded":false,"projectPaths":["<ROOT>/project-bad-file-others-kept/repo/zcode.json"],"env":false,"cli":false,"mcpSources":{}}
project-mcp-cwd.config	["mcp.servers.rel={\"type\":\"stdio\",\"command\":\"c\",\"cwd\":\"<ROOT>/project-mcp-cwd/repo/tools\"}","mcp.servers.none={\"type\":\"stdio\",\"command\":\"c\",\"cwd\":\"<ROOT>/project-mcp-cwd/repo\"}","mcp.servers.abs={\"type\":\"stdio\",\"command\":\"c\",\"cwd\":\"/abs\"}"]
project-mcp-cwd.sources	{"userLoaded":false,"projectPaths":["<ROOT>/project-mcp-cwd/repo/zcode.json","<ROOT>/project-mcp-cwd/repo/.zcode/config.json"],"env":false,"cli":false,"mcpSources":{"rel":"project","none":"project","abs":"project"}}
user-mcp-cwd.config	["mcp.servers.rel={\"type\":\"stdio\",\"command\":\"c\",\"cwd\":\"tools\"}"]
user-mcp-cwd.sources	{"userLoaded":true,"projectPaths":[],"env":false,"cli":false,"mcpSources":{"rel":"user"}}
resolveWorkspaceStorageDir.project	/p/storage
resolveWorkspaceStorageDir.env	/e/storage
resolveWorkspaceStorageDir.none	~/.polybius
"##;
}
