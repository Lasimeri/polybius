//! Port of `apps/zcode-cli/packages/adapters/src/config/project-config.adapter.ts`: the project
//! configuration files (`zcode.json`, `.zcode/config.json` of every directory from the nearest
//! `.git` above the working directory down to it, then an explicit file), their diagnostics and
//! the hooks they hold back until the workspace is trusted.
//!
//! Differences from the TypeScript:
//! - `homedir()` is the `home` argument of the file loads; the working directory is required
//!   (the original falls back to `process.cwd()`).
//! - A project file's hooks pass the adapters schema first; the shared hooks schema then gives
//!   the typed side channel. The original throws if the two schemas ever disagreed; here the
//!   candidate is left out instead (they agree for every value, see `schema.rs`).
//! - Patches are JavaScript objects (`serde_json::Value`).

use serde_json::{Map, Value};
use zc_shared::workspace_hook_config::{
    CreateWorkspaceHookSourceInputOptions, DiscoverWorkspaceHookConfigPathsOptions,
    WorkspaceHookSourceInput, WorkspaceHooksConfig, create_workspace_hook_source_input,
    discover_workspace_hook_config_paths, workspace_hooks_config_schema,
};

use super::file_config_adapter::{FileConfigOptions, load_file_config};
use super::schema::{ConfigDiagnostic, ConfigDiagnosticCode, ConfigDiagnosticSeverity, is_truthy};
use crate::skills::roots;

const CURRENT_DIRECTORY: &str = ".";

/// One loaded project configuration file.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectConfigFile {
    /// The directory relative paths of the file resolve against (the parent of `.zcode`).
    pub base_dir: String,
    /// The patch without hooks, MCP stdio `cwd` resolved (`{}` when not loaded).
    pub config: Value,
    pub diagnostics: Vec<ConfigDiagnostic>,
    /// The file's hooks, held back until the workspace is trusted.
    pub hook_candidate: Option<WorkspaceHookSourceInput>,
    pub loaded: bool,
    pub path: String,
}

/// Every project file of a working directory.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectConfigDiscovery {
    /// The loaded files, in discovery order.
    pub files: Vec<ProjectConfigFile>,
    /// The diagnostics of every file, loaded or not.
    pub diagnostics: Vec<ConfigDiagnostic>,
    pub hook_candidates: Vec<WorkspaceHookSourceInput>,
    pub loaded: bool,
    pub paths: Vec<String>,
    pub mcp_server_names: Vec<String>,
}

/// Options of [`load_project_config_file`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadProjectConfigFileOptions {
    pub discovery_order: Option<u64>,
    pub explicit_project_config: Option<bool>,
    pub working_directory: Option<String>,
}

fn process_cwd() -> String {
    std::env::current_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_else(|_| "/".to_owned())
}

/// Discovers and loads the project files of `working_directory`, then the explicit file.
pub fn load_project_configs(
    working_directory: &str,
    explicit_project_config_path: Option<&str>,
    home: &str,
) -> ProjectConfigDiscovery {
    let resolved_working_directory = roots::resolve_path(&process_cwd(), working_directory);
    let refs = discover_workspace_hook_config_paths(&DiscoverWorkspaceHookConfigPathsOptions {
        working_directory: resolved_working_directory.clone(),
        explicit_project_config_path: explicit_project_config_path.map(str::to_owned),
    });
    let files = refs
        .into_iter()
        .enumerate()
        .map(|(discovery_order, config_ref)| {
            load_project_config_file(
                &config_ref.path,
                &LoadProjectConfigFileOptions {
                    discovery_order: Some(discovery_order as u64),
                    explicit_project_config: Some(config_ref.explicit_project_config),
                    working_directory: Some(resolved_working_directory.clone()),
                },
                home,
            )
        })
        .collect();
    summarize_project_configs(files)
}

/// Loads one project file: its hooks become a diagnostic and a held-back candidate, its MCP
/// stdio servers get `cwd` resolved against the file's base directory.
pub fn load_project_config_file(
    path: &str,
    options: &LoadProjectConfigFileOptions,
    home: &str,
) -> ProjectConfigFile {
    let result = load_file_config(Some(path), &FileConfigOptions::default(), home);
    let base_dir = get_project_config_base_dir(&result.path);
    let mut diagnostics = result.diagnostics.clone();
    let hooks = if result.loaded {
        result
            .config
            .get("hooks")
            .filter(|hooks| is_truthy(Some(hooks)))
    } else {
        None
    };

    if hooks.is_some() {
        diagnostics.push(ConfigDiagnostic {
            code: ConfigDiagnosticCode::ConfigProjectHooksPendingTrust,
            file_path: Some(result.path.clone()),
            message: "Project hooks are pending workspace trust and remain blocked".to_owned(),
            path: Some("hooks".to_owned()),
            severity: ConfigDiagnosticSeverity::Warning,
        });
    }

    let hook_candidate = hooks.and_then(|hooks| {
        // The hooks passed the adapters schema in load_file_config; this parse only bridges
        // to the typed side channel.
        let parsed = workspace_hooks_config_schema().parse(hooks).ok()?;
        let typed: WorkspaceHooksConfig = zc_schema::typed::from_value(parsed).ok()?;
        let working_directory = options
            .working_directory
            .clone()
            .unwrap_or_else(|| base_dir.clone());
        Some(create_workspace_hook_source_input(
            CreateWorkspaceHookSourceInputOptions {
                path: result.path.clone(),
                working_directory: roots::resolve_path(&process_cwd(), &working_directory),
                hooks: typed,
                discovery_order: options.discovery_order.unwrap_or(0),
                explicit_project_config: options.explicit_project_config,
            },
        ))
    });

    ProjectConfigFile {
        config: if result.loaded {
            normalize_project_config(&result.config, &base_dir)
        } else {
            Value::Object(Map::new())
        },
        base_dir,
        diagnostics,
        hook_candidate,
        loaded: result.loaded,
        path: result.path,
    }
}

/// The loaded files, every diagnostic, the hook candidates and the MCP server names (first
/// occurrence order).
pub fn summarize_project_configs(files: Vec<ProjectConfigFile>) -> ProjectConfigDiscovery {
    let diagnostics = files
        .iter()
        .flat_map(|file| file.diagnostics.iter().cloned())
        .collect();
    let loaded_files: Vec<ProjectConfigFile> = files.into_iter().filter(|f| f.loaded).collect();
    let mut mcp_server_names: Vec<String> = Vec::new();
    for file in &loaded_files {
        let servers = file
            .config
            .pointer("/mcp/servers")
            .and_then(Value::as_object);
        for name in servers.into_iter().flat_map(Map::keys) {
            if !mcp_server_names.contains(name) {
                mcp_server_names.push(name.clone());
            }
        }
    }

    ProjectConfigDiscovery {
        diagnostics,
        hook_candidates: loaded_files
            .iter()
            .filter_map(|file| file.hook_candidate.clone())
            .collect(),
        loaded: !loaded_files.is_empty(),
        paths: loaded_files.iter().map(|file| file.path.clone()).collect(),
        files: loaded_files,
        mcp_server_names,
    }
}

fn get_project_config_base_dir(path: &str) -> String {
    let config_directory = roots::dirname(path);
    // `.polybius/config.json` or `.zcode/config.json` (ruling R-ROOT-1): the project directory.
    if zc_shared::project_names::is_project_dir_name(&roots::basename(&config_directory)) {
        roots::dirname(&config_directory)
    } else {
        config_directory
    }
}

fn normalize_project_config(config: &Value, base_dir: &str) -> Value {
    let mut normalized = config.as_object().cloned().unwrap_or_default();
    // Project hook declarations live only in the candidate side channel: the executable patch
    // stays free of hooks until a later admission phase.
    normalized.shift_remove("hooks");

    let Some(mcp) = normalized.get("mcp").and_then(Value::as_object).cloned() else {
        return Value::Object(normalized);
    };
    let Some(servers) = mcp.get("servers").and_then(Value::as_object) else {
        return Value::Object(normalized);
    };
    let servers: Map<String, Value> = servers
        .iter()
        .map(|(name, server)| (name.clone(), normalize_project_mcp_server(server, base_dir)))
        .collect();
    let mut next_mcp = mcp.clone();
    next_mcp.insert("servers".to_owned(), Value::Object(servers));
    normalized.insert("mcp".to_owned(), Value::Object(next_mcp));
    Value::Object(normalized)
}

fn normalize_project_mcp_server(server: &Value, base_dir: &str) -> Value {
    let Some(map) = server.as_object() else {
        return server.clone();
    };
    if map.get("type").and_then(Value::as_str) != Some("stdio") {
        return server.clone();
    }
    let cwd = map
        .get("cwd")
        .and_then(Value::as_str)
        .unwrap_or(CURRENT_DIRECTORY);
    let resolved = if cwd.starts_with('/') {
        cwd.to_owned()
    } else {
        roots::resolve_path(base_dir, cwd)
    };
    let mut next = map.clone();
    next.insert("cwd".to_owned(), Value::from(resolved));
    Value::Object(next)
}
