//! Port of `apps/zcode-cli/packages/adapters/src/config/file-config.adapter.ts`: loading one JSON
//! configuration file, and the patches the original writes into the user file on an explicit
//! action (`/locale`, the plugin commands).
//!
//! Differences from the TypeScript:
//! - `homedir()` is the `home` argument (the screen injects it; tests pass a scratch directory).
//!   A relative path still resolves against the process working directory, as `resolve` does.
//! - The plugin id migration that the original WRITES BACK into the file at load
//!   (`migratePluginConfigInFile` + `persistPluginConfigMigration`, temp file + rename, mode
//!   0600) is not ported: this port never writes one of the original's files at load (the
//!   coordinator's answer 2). The migration still happens in memory, in the schema's
//!   `normalizePluginConfig`, so the loaded values are the same; only the rewrite is missing.
//! - `async` functions are blocking functions; the errors are [`ConfigFileError`] with the
//!   original's message texts.
//! - `JSON.parse` is [`js_json_parse`] of `zc_json::js_parse`, handed on from here: it accepts what
//!   `JSON.parse` accepts and words a syntax error as node does. Its header names what differs (the
//!   nesting limit, half a surrogate pair, a number beyond the double range: JavaScript reads
//!   `1e400` as Infinity, which every number key then refuses with `expected number, received
//!   Infinity`).
//! - A file that exists but cannot be read gives the Rust I/O error text in its diagnostic
//!   (Node words it as `EISDIR: illegal operation on a directory, read` and the like).

use std::fmt;
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value};
use zc_contracts::config::index::UiLocale;
pub use zc_json::js_parse::js_json_parse;
use zc_json::stringify::to_string_pretty;

use super::schema::{
    ConfigDiagnostic, ConfigDiagnosticCode, ConfigDiagnosticSeverity, canonicalize_plugin_id,
    format_issues, parse_config_file_to_runtime_patch_with_diagnostics, plugin_id_aliases,
};
use crate::skills::roots;

/// Where [`load_file_config`] looks when no path is given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileConfigOptions {
    pub base_dir: Option<String>,
    pub config_file_name: Option<String>,
}

/// One loaded configuration file.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedConfig {
    /// The `RuntimeConfigPatch` (a JSON object; `{}` when not loaded).
    pub config: Value,
    pub diagnostics: Vec<ConfigDiagnostic>,
    pub path: String,
    pub loaded: bool,
}

/// What `/locale` wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiLocalePatchResult {
    pub locale: UiLocale,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginEnabledPatchResult {
    pub enabled: bool,
    pub path: String,
    pub plugin_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginOptionsPatchResult {
    pub cleared_option_keys: Vec<String>,
    pub options: Map<String, Value>,
    pub path: String,
    pub plugin_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRemovePatchResult {
    pub path: String,
    pub plugin_id: String,
    pub removed_enabled: bool,
    pub removed_options: bool,
}

/// The result of [`remove_plugin_enabled_from_file_config`] (an inline type in the original).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginEnabledRemovePatchResult {
    pub path: String,
    pub plugin_id: String,
    pub removed_enabled: bool,
}

/// The result of [`enable_plugins_by_default_in_file_config`] (an inline type in the original).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginsEnabledByDefaultResult {
    pub enabled_ids: Vec<String>,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuppressedBuiltinPatchResult {
    pub path: String,
    pub plugin_id: String,
    pub suppressed: bool,
}

/// A failed read or write of a configuration file (the original throws an `Error` with this
/// message and the underlying error as its `cause`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFileError {
    pub message: String,
    /// The text of the underlying error.
    pub cause: Option<String>,
    /// The underlying error was "no such file" (`ENOENT`).
    pub not_found: bool,
}

impl ConfigFileError {
    fn new(message: String, cause: Option<&std::io::Error>) -> ConfigFileError {
        ConfigFileError {
            message,
            cause: cause.map(ToString::to_string),
            not_found: cause.is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound),
        }
    }
}

impl fmt::Display for ConfigFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConfigFileError {}

const DEFAULT_CONFIG_FILE: &str = "config.json";
const DEFAULT_BASE_DIR: &str = concat!("~/", zc_shared::data_root_dir_name!(), "/cli");

fn process_cwd() -> String {
    std::env::current_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_else(|_| "/".to_owned())
}

/// `resolvePath`: `~/` expands to `home`; anything else is resolved to an absolute path.
pub fn resolve_path(path: &str, home: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => roots::join(home, rest),
        None => roots::resolve_path(&process_cwd(), path),
    }
}

/// Loads a configuration file: `{loaded: false}` without diagnostics when it does not exist,
/// `{loaded: false}` with a `config_file_invalid` diagnostic when it cannot be read, is not
/// JSON, or holds a wrong value anywhere outside an MCP server.
pub fn load_file_config(
    file_path: Option<&str>,
    options: &FileConfigOptions,
    home: &str,
) -> LoadedConfig {
    let resolved_path = match file_path {
        Some(path) => resolve_path(path, home),
        None => roots::join(
            &resolve_path(
                options.base_dir.as_deref().unwrap_or(DEFAULT_BASE_DIR),
                home,
            ),
            options
                .config_file_name
                .as_deref()
                .unwrap_or(DEFAULT_CONFIG_FILE),
        ),
    };

    if !Path::new(&resolved_path).exists() {
        return LoadedConfig {
            config: Value::Object(Map::new()),
            diagnostics: Vec::new(),
            path: resolved_path,
            loaded: false,
        };
    }

    let failed = |message: String| LoadedConfig {
        config: Value::Object(Map::new()),
        diagnostics: vec![create_config_file_invalid_diagnostic(
            message,
            &resolved_path,
        )],
        path: resolved_path.clone(),
        loaded: false,
    };
    let content = match std::fs::read(&resolved_path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) => return failed(error.to_string()),
    };
    let parsed = match js_json_parse(&content) {
        Ok(parsed) => parsed,
        Err(message) => return failed(message),
    };
    match parse_config_file_to_runtime_patch_with_diagnostics(&parsed) {
        Ok(result) => LoadedConfig {
            config: result.config,
            diagnostics: attach_diagnostic_file_path(result.diagnostics, &resolved_path),
            path: resolved_path,
            loaded: true,
        },
        Err(error) => failed(format_issues(&error, "<config>")),
    }
}

fn create_config_file_invalid_diagnostic(message: String, file_path: &str) -> ConfigDiagnostic {
    ConfigDiagnostic {
        code: ConfigDiagnosticCode::ConfigFileInvalid,
        file_path: Some(file_path.to_owned()),
        message,
        path: None,
        severity: ConfigDiagnosticSeverity::Error,
    }
}

fn attach_diagnostic_file_path(
    diagnostics: Vec<ConfigDiagnostic>,
    file_path: &str,
) -> Vec<ConfigDiagnostic> {
    diagnostics
        .into_iter()
        .map(|mut diagnostic| {
            if diagnostic.file_path.is_none() {
                diagnostic.file_path = Some(file_path.to_owned());
            }
            diagnostic
        })
        .collect()
}

/// Patches only the UI locale selection in a JSON configuration file (the `/locale` save).
pub fn update_ui_locale_in_file_config(
    file_path: &str,
    locale: UiLocale,
    home: &str,
) -> Result<UiLocalePatchResult, ConfigFileError> {
    let resolved_path = resolve_path(file_path, home);
    let parsed = read_json_config_file_or_empty(&resolved_path)?;
    let next = patch_ui_locale(parsed, locale);
    atomic_write_json(&resolved_path, &next)?;
    Ok(UiLocalePatchResult {
        locale,
        path: resolved_path,
    })
}

/// Patches the user plugin enabled map without touching plugin installation state.
pub fn update_plugin_enabled_in_file_config(
    file_path: &str,
    plugin_id: &str,
    enabled: bool,
    home: &str,
) -> Result<PluginEnabledPatchResult, ConfigFileError> {
    let resolved_path = resolve_path(file_path, home);
    let parsed = read_json_config_file_or_empty(&resolved_path)?;
    let next = patch_plugin_enabled(parsed, plugin_id, enabled);
    atomic_write_json(&resolved_path, &next)?;
    Ok(PluginEnabledPatchResult {
        enabled,
        path: resolved_path,
        plugin_id: plugin_id.to_owned(),
    })
}

/// Marks freshly installed plugins as enabled by default, in a single atomic write. Only ids the
/// user file does not declare yet are written as `true`: an explicit earlier `false` (disabled,
/// then reinstalled) is respected. Returns the ids that were newly enabled.
pub fn enable_plugins_by_default_in_file_config(
    file_path: &str,
    plugin_ids: &[String],
    home: &str,
) -> Result<PluginsEnabledByDefaultResult, ConfigFileError> {
    let resolved_path = resolve_path(file_path, home);
    if plugin_ids.is_empty() {
        return Ok(PluginsEnabledByDefaultResult {
            enabled_ids: Vec::new(),
            path: resolved_path,
        });
    }
    let mut parsed = read_json_config_file_or_empty(&resolved_path)?;
    let mut plugins = record_of(parsed.get("plugins"));
    let mut enabled_plugins = record_of(plugins.get("enabledPlugins"));
    let enabled_ids: Vec<String> = plugin_ids
        .iter()
        .filter(|id| !enabled_plugins.contains_key(id.as_str()))
        .cloned()
        .collect();
    if enabled_ids.is_empty() {
        return Ok(PluginsEnabledByDefaultResult {
            enabled_ids,
            path: resolved_path,
        });
    }
    for id in &enabled_ids {
        enabled_plugins.insert(id.clone(), Value::Bool(true));
    }
    plugins.insert("enabledPlugins".to_owned(), Value::Object(enabled_plugins));
    parsed.insert("plugins".to_owned(), Value::Object(plugins));
    atomic_write_json(&resolved_path, &parsed)?;
    Ok(PluginsEnabledByDefaultResult {
        enabled_ids,
        path: resolved_path,
    })
}

/// Patches plugin user options without touching plugin installation state.
pub fn update_plugin_options_in_file_config(
    file_path: &str,
    plugin_id: &str,
    options: &Map<String, Value>,
    clear_option_keys: &[String],
    home: &str,
) -> Result<PluginOptionsPatchResult, ConfigFileError> {
    let resolved_path = resolve_path(file_path, home);
    let parsed = read_json_config_file_or_empty(&resolved_path)?;
    let next = patch_plugin_options(parsed, plugin_id, options, clear_option_keys);
    atomic_write_json(&resolved_path, &next)?;
    Ok(PluginOptionsPatchResult {
        cleared_option_keys: clear_option_keys.to_vec(),
        options: options.clone(),
        path: resolved_path,
        plugin_id: plugin_id.to_owned(),
    })
}

/// Removes a plugin's user configuration footprint when it is uninstalled: both the
/// `plugins.enabledPlugins[id]` flag and any saved `plugins.options[id]`, so that a reinstall
/// starts clean. Writes only when something was removed.
pub fn remove_plugin_from_file_config(
    file_path: &str,
    plugin_id: &str,
    home: &str,
) -> Result<PluginRemovePatchResult, ConfigFileError> {
    let resolved_path = resolve_path(file_path, home);
    let parsed = read_json_config_file_or_empty(&resolved_path)?;
    let (next, removed_enabled, removed_options) = patch_plugin_removed(parsed, plugin_id);
    if removed_enabled || removed_options {
        atomic_write_json(&resolved_path, &next)?;
    }
    Ok(PluginRemovePatchResult {
        path: resolved_path,
        plugin_id: plugin_id.to_owned(),
        removed_enabled,
        removed_options,
    })
}

/// Removes only a plugin's enabled override and keeps its options (the workspace "inherit
/// again" action must not delete separately saved options or secrets).
pub fn remove_plugin_enabled_from_file_config(
    file_path: &str,
    plugin_id: &str,
    home: &str,
) -> Result<PluginEnabledRemovePatchResult, ConfigFileError> {
    let resolved_path = resolve_path(file_path, home);
    let mut parsed = read_json_config_file_or_empty(&resolved_path)?;
    let mut plugins = record_of(parsed.get("plugins"));
    let mut enabled_plugins = record_of(plugins.get("enabledPlugins"));
    let aliases = plugin_id_aliases(plugin_id);
    let removed_enabled = aliases.iter().any(|id| enabled_plugins.contains_key(*id));
    if !removed_enabled {
        return Ok(PluginEnabledRemovePatchResult {
            path: resolved_path,
            plugin_id: plugin_id.to_owned(),
            removed_enabled: false,
        });
    }
    for id in &aliases {
        enabled_plugins.shift_remove(*id);
    }
    plugins.insert("enabledPlugins".to_owned(), Value::Object(enabled_plugins));
    parsed.insert("plugins".to_owned(), Value::Object(plugins));
    atomic_write_json(&resolved_path, &parsed)?;
    Ok(PluginEnabledRemovePatchResult {
        path: resolved_path,
        plugin_id: plugin_id.to_owned(),
        removed_enabled: true,
    })
}

/// Persists that a built-in (official) plugin is uninstalled, so that seeding skips it across
/// restarts and upgrades. Idempotent.
pub fn add_suppressed_builtin_in_file_config(
    file_path: &str,
    plugin_id: &str,
    home: &str,
) -> Result<SuppressedBuiltinPatchResult, ConfigFileError> {
    let resolved_path = resolve_path(file_path, home);
    let mut parsed = read_json_config_file_or_empty(&resolved_path)?;
    let mut plugins = record_of(parsed.get("plugins"));
    let canonical_plugin_id = canonicalize_plugin_id(plugin_id).to_owned();
    let aliases = plugin_id_aliases(&canonical_plugin_id);
    let current = string_list(plugins.get("suppressedBuiltins"));
    let mut retained: Vec<String> = current
        .iter()
        .filter(|id| !aliases.contains(&id.as_str()))
        .cloned()
        .collect();
    let done = SuppressedBuiltinPatchResult {
        path: resolved_path.clone(),
        plugin_id: plugin_id.to_owned(),
        suppressed: true,
    };
    if retained.len() == current.len() && current.contains(&canonical_plugin_id) {
        return Ok(done);
    }
    retained.push(canonical_plugin_id);
    plugins.insert(
        "suppressedBuiltins".to_owned(),
        Value::Array(retained.into_iter().map(Value::String).collect()),
    );
    parsed.insert("plugins".to_owned(), Value::Object(plugins));
    atomic_write_json(&resolved_path, &parsed)?;
    Ok(done)
}

/// Restores a built-in plugin by dropping its suppression marker.
pub fn remove_suppressed_builtin_in_file_config(
    file_path: &str,
    plugin_id: &str,
    home: &str,
) -> Result<SuppressedBuiltinPatchResult, ConfigFileError> {
    let resolved_path = resolve_path(file_path, home);
    let mut parsed = read_json_config_file_or_empty(&resolved_path)?;
    let mut plugins = record_of(parsed.get("plugins"));
    let aliases = plugin_id_aliases(plugin_id);
    let current = string_list(plugins.get("suppressedBuiltins"));
    let next: Vec<String> = current
        .iter()
        .filter(|id| !aliases.contains(&id.as_str()))
        .cloned()
        .collect();
    let done = SuppressedBuiltinPatchResult {
        path: resolved_path.clone(),
        plugin_id: plugin_id.to_owned(),
        suppressed: false,
    };
    if next.len() == current.len() {
        return Ok(done);
    }
    plugins.insert(
        "suppressedBuiltins".to_owned(),
        Value::Array(next.into_iter().map(Value::String).collect()),
    );
    parsed.insert("plugins".to_owned(), Value::Object(plugins));
    atomic_write_json(&resolved_path, &parsed)?;
    Ok(done)
}

/// The default user configuration file: `<home>/.polybius/cli/config.json`.
pub fn get_default_config_path(home: &str) -> String {
    roots::join(&resolve_path(DEFAULT_BASE_DIR, home), DEFAULT_CONFIG_FILE)
}

/// Whether the default user configuration file exists.
pub fn has_default_config_file(home: &str) -> bool {
    Path::new(&get_default_config_path(home)).exists()
}

fn read_json_config_file(file_path: &str) -> Result<Map<String, Value>, ConfigFileError> {
    let content = std::fs::read(file_path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|error| {
            ConfigFileError::new(
                format!("Unable to read config file: {file_path}"),
                Some(&error),
            )
        })?;
    let parsed = js_json_parse(&content).map_err(|message| ConfigFileError {
        message: format!("Unable to parse config file as JSON: {file_path}"),
        cause: Some(message),
        not_found: false,
    })?;
    match parsed {
        Value::Object(map) => Ok(map),
        _ => Err(ConfigFileError::new(
            format!("Config file must contain a JSON object: {file_path}"),
            None,
        )),
    }
}

fn read_json_config_file_or_empty(file_path: &str) -> Result<Map<String, Value>, ConfigFileError> {
    match read_json_config_file(file_path) {
        Err(error) if error.not_found => Ok(Map::new()),
        other => other,
    }
}

/// The value as a record, or an empty record (`isRecord(x) ? x : {}`).
fn record_of(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// The string entries of an array value (`[]` when it is not an array).
fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn patch_ui_locale(mut parsed: Map<String, Value>, locale: UiLocale) -> Map<String, Value> {
    let mut ui = record_of(parsed.get("ui"));
    let text = serde_json::to_value(locale).unwrap_or(Value::Null);
    ui.insert("locale".to_owned(), text);
    parsed.insert("ui".to_owned(), Value::Object(ui));
    parsed
}

fn patch_plugin_enabled(
    mut parsed: Map<String, Value>,
    plugin_id: &str,
    enabled: bool,
) -> Map<String, Value> {
    let mut plugins = record_of(parsed.get("plugins"));
    let mut enabled_plugins = record_of(plugins.get("enabledPlugins"));
    let canonical_plugin_id = canonicalize_plugin_id(plugin_id);
    for id in plugin_id_aliases(canonical_plugin_id) {
        enabled_plugins.shift_remove(id);
    }
    enabled_plugins.insert(canonical_plugin_id.to_owned(), Value::Bool(enabled));
    plugins.insert("enabledPlugins".to_owned(), Value::Object(enabled_plugins));
    parsed.insert("plugins".to_owned(), Value::Object(plugins));
    parsed
}

fn patch_plugin_options(
    mut parsed: Map<String, Value>,
    plugin_id: &str,
    options: &Map<String, Value>,
    clear_option_keys: &[String],
) -> Map<String, Value> {
    let mut plugins = record_of(parsed.get("plugins"));
    let current_options = record_of(plugins.get("options"));
    let canonical_plugin_id = canonicalize_plugin_id(plugin_id);
    let aliases = plugin_id_aliases(canonical_plugin_id);
    let legacy_plugin_id = aliases.get(1).copied();
    let current_plugin_options = match current_options.get(canonical_plugin_id) {
        Some(Value::Object(map)) => map.clone(),
        _ => legacy_plugin_id
            .and_then(|id| current_options.get(id))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
    };
    let mut next_options = current_options.clone();
    for id in &aliases {
        next_options.shift_remove(*id);
    }
    // Secret fields are never sent back to the settings page, so a second save of ordinary
    // fields lacks the stored secret: merge by option key instead of replacing the object.
    // An explicit clear goes through clearOptionKeys first.
    let mut merged: Map<String, Value> = current_plugin_options
        .into_iter()
        .filter(|(key, _)| !clear_option_keys.contains(key))
        .collect();
    for (key, value) in options {
        merged.insert(key.clone(), value.clone());
    }
    next_options.insert(canonical_plugin_id.to_owned(), Value::Object(merged));
    plugins.insert("options".to_owned(), Value::Object(next_options));
    parsed.insert("plugins".to_owned(), Value::Object(plugins));
    parsed
}

fn patch_plugin_removed(
    mut parsed: Map<String, Value>,
    plugin_id: &str,
) -> (Map<String, Value>, bool, bool) {
    let mut plugins = record_of(parsed.get("plugins"));
    let mut enabled_plugins = record_of(plugins.get("enabledPlugins"));
    let mut options = record_of(plugins.get("options"));
    let aliases = plugin_id_aliases(plugin_id);
    let removed_enabled = aliases.iter().any(|id| enabled_plugins.contains_key(*id));
    let removed_options = aliases.iter().any(|id| options.contains_key(*id));
    if !removed_enabled && !removed_options {
        return (parsed, removed_enabled, removed_options);
    }
    for id in &aliases {
        enabled_plugins.shift_remove(*id);
        options.shift_remove(*id);
    }
    plugins.insert("enabledPlugins".to_owned(), Value::Object(enabled_plugins));
    plugins.insert("options".to_owned(), Value::Object(options));
    parsed.insert("plugins".to_owned(), Value::Object(plugins));
    (parsed, removed_enabled, removed_options)
}

/// Writes `JSON.stringify(value, null, 2)` and a newline through a temporary file in the same
/// directory (mode 0600) and a rename, creating the directory first.
fn atomic_write_json(file_path: &str, value: &Map<String, Value>) -> Result<(), ConfigFileError> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let directory = roots::dirname(file_path);
    std::fs::create_dir_all(&directory)
        .map_err(|error| ConfigFileError::new(error.to_string(), Some(&error)))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let unique = u64::from(now.subsec_nanos()) ^ (COUNTER.fetch_add(1, Ordering::Relaxed) << 32);
    let temp_path = roots::join(
        &directory,
        &format!(
            ".{}.{}.{}.{unique:x}.tmp",
            roots::basename(file_path),
            std::process::id(),
            now.as_millis()
        ),
    );
    let content = format!("{}\n", to_string_pretty(&Value::Object(value.clone()), 2));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temp_path)
        .and_then(|mut file| file.write_all(content.as_bytes()))
        .and_then(|()| std::fs::rename(&temp_path, file_path));
    written.map_err(|error| {
        // The temporary file is this function's own; it is removed when the write failed.
        let _ = std::fs::remove_file(&temp_path);
        ConfigFileError::new(
            format!("Unable to write config file: {file_path}"),
            Some(&error),
        )
    })
}

#[cfg(test)]
mod tests {
    //! Expected values pinned by running the original under bun: `lanes/t4/port_probe.ts` (section
    //! W, `scratch/port-out/1796185012887.txt`). The message of `JSON.parse` is node's
    //! (`lanes/t23/engine_errors_probe.out`, v26.15.0; 24.14.0, which the original's package names,
    //! is not measured); the parser itself is tested in `zc_json::js_parse`.

    use std::os::unix::fs::PermissionsExt as _;

    use serde_json::json;
    use zc_json::stringify::to_string;

    use super::*;

    /// A JSON `\uXXXX` escape, built so that no tool decodes it on the way into this file.
    fn esc(hex: &str) -> String {
        format!("\\u{hex}")
    }

    fn scratch(name: &str) -> String {
        let exe = std::env::current_exe().expect("the test executable has a path");
        let dir = exe
            .parent()
            .expect("the test executable lies in a directory")
            .join(format!("t4-file-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the scratch directory can be created");
        dir.display().to_string()
    }

    #[test]
    fn load_file_config_reads_edge_files_as_the_original() {
        let root = scratch("edge");
        let null_key = format!("{{\"a{}b\":1}}", esc("0000"));
        let cases: Vec<(&str, String, &str)> = vec![
            ("num-fraction", r#"{"network":{"timeout":1.5},"toolConcurrency":{"maxConcurrency":0.5}}"#.into(), r#"{"loaded":true,"config":{"network":{"timeout":1.5},"toolConcurrency":{"maxConcurrency":0.5}},"diagnostics":[]}"#),
            ("num-tiny", r#"{"toolConcurrency":{"maxConcurrency":1e-7}}"#.into(), r#"{"loaded":true,"config":{"toolConcurrency":{"maxConcurrency":1e-7}},"diagnostics":[]}"#),
            ("num-bigint", r#"{"modelAnomalyGuard":{"toolCallWarningThreshold":1e21,"maxBudgetWarningsPerTurn":-0}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["modelAnomalyGuard.toolCallWarningThreshold: Too big: expected int to be <=9007199254740991"]}"#),
            ("num-negzero", r#"{"network":{"timeout":-0}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["network.timeout: Too small: expected number to be >0"]}"#),
            ("two-issues", r#"{"permission":{"mode":"x","allowedTools":[1]},"features":{"mcp":1}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["permission.mode: Invalid option: expected one of \"plan\"|\"build\"|\"edit\"|\"yolo\"|\"guarded\"|\"auto\"; permission.allowedTools.0: Invalid input: expected string, received number; features.mcp: Invalid input: expected boolean, received number"]}"#),
            ("hook-missing-command", r#"{"hooks":{"events":{"Stop":[{"hooks":[{"type":"command"}]}]}}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["hooks.events.Stop.0.hooks.0.command: Invalid input: expected string, received undefined"]}"#),
            ("hook-bad-type", r#"{"hooks":{"events":{"Stop":[{"hooks":[{"type":"x","command":"c"}]}]}}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["hooks.events.Stop.0.hooks.0.type: Invalid discriminator value. Expected 'process' | 'command'"]}"#),
            ("hook-empty", r#"{"hooks":{"events":{"Stop":[{"hooks":[]}]}}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["hooks.events.Stop.0.hooks: Too small: expected array to have >=1 items"]}"#),
            ("hook-matcher-extra", r#"{"hooks":{"events":{"Stop":[{"hooks":[{"type":"process","command":"c","x":1}],"y":2}]}}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["hooks.events.Stop.0: Unrecognized key: \"y\""]}"#),
            ("hook-shell", r#"{"hooks":{"enabled":true,"events":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"c","shell":true,"async":false,"timeout":3}]}]}}}"#.into(), r#"{"loaded":true,"config":{"hooks":{"enabled":true,"events":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"c","async":false,"shell":true,"timeout":3}]}]}}},"diagnostics":[]}"#),
            ("hook-shell-false", r#"{"hooks":{"events":{"Stop":[{"hooks":[{"type":"command","command":"c","shell":false}]}]}}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["hooks.events.Stop.0.hooks.0.shell: Invalid input"]}"#),
            ("mcp-shapes", r#"{"mcp":{"servers":{"sse":{"type":"sse"},"oauth":{"type":"http","url":"u","oauth":{"type":"client_credentials"}},"proto":{"command":"c","protocolVersion":"x"},"ws":{"type":"ws","url":"u"},"str":"x","nul":null,"blank":{"command":"  "},"empty":{},"num":{"command":"c","timeoutMs":0},"envnum":{"command":"c","env":{"A":1}}}}}"#.into(), r#"{"loaded":true,"config":{"mcp":{"servers":{}}},"diagnostics":["url: Invalid input: expected string, received undefined","oauth: Invalid input","protocolVersion: Invalid option: expected one of \"auto\"|\"legacy\"|\"2026-07-28\"","type: Invalid discriminator value. Expected 'stdio' | 'http' | 'sse'","<server>: Invalid input: expected object, received string","<server>: Invalid input: expected object, received null","type: Invalid discriminator value. Expected 'stdio' | 'http' | 'sse'","type: Invalid discriminator value. Expected 'stdio' | 'http' | 'sse'","timeoutMs: Too small: expected number to be >0","env.A: Invalid input: expected string, received number"]}"#),
            ("mcp-good-shapes", r#"{"mcp":{"servers":{"h":{"url":"http://127.0.0.1:9","oauth":{"type":"authorization_code","scope":"s"},"alwaysLoad":true,"protocolVersion":"2026-07-28","timeoutMs":5},"s":{"type":"sse","url":"http://127.0.0.1:8","headers":{"a":"b"},"enable":true},"both":{"command":"c","env":{"E":"1"},"environment":{"X":"2"},"http_headers":{"q":"r"}},"hh":{"type":"http","url":"u","headers":{"k":"v"},"http_headers":{"q":"r"}}}}}"#.into(), r#"{"loaded":true,"config":{"mcp":{"servers":{"h":{"alwaysLoad":true,"protocolVersion":"2026-07-28","timeoutMs":5,"type":"http","url":"http://127.0.0.1:9","oauth":{"type":"authorization_code","scope":"s"}},"s":{"enabled":true,"type":"sse","url":"http://127.0.0.1:8","headers":{"a":"b"}},"both":{"type":"stdio","command":"c","env":{"E":"1"}},"hh":{"type":"http","url":"u","headers":{"k":"v"}}}}},"diagnostics":[]}"#),
            ("mcp-not-object", r#"{"mcp":[]}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["mcp: Invalid input: expected object, received array"]}"#),
            ("mcp-servers-null", r#"{"mcp":{"servers":null},"logging":{"level":"warn"}}"#.into(), r#"{"loaded":true,"config":{"mcp":{"servers":{}},"logging":{"level":"warn"}},"diagnostics":["mcp.servers must be a JSON object; ignoring all MCP servers."]}"#),
            ("mcp-extra-key", r#"{"mcp":{"servers":{},"other":1}}"#.into(), r#"{"loaded":true,"config":{"mcp":{"servers":{}}},"diagnostics":[]}"#),
            ("plugins-bad", r#"{"plugins":{"extraKnownMarketplaces":{"m":{"source":{"source":"svn"}}},"options":{"p":{"k":[1]}},"dirs":[""]}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["plugins.dirs.0: Too small: expected string to have >=1 characters; plugins.extraKnownMarketplaces.m.source.source: Invalid discriminator value. Expected 'url' | 'github' | 'git' | 'npm' | 'file' | 'directory'; plugins.options.p.k: Invalid input"]}"#),
            ("plugins-good", r#"{"plugins":{"extraKnownMarketplaces":{"g":{"source":{"source":"github","repo":"o/r","sparsePaths":["a"]}},"u":{"source":{"source":"url","url":"http://127.0.0.1:1/m.json"}}},"options":{"p":{"s":"v","n":2,"b":false}},"suppressedBuiltins":["x@m","x@m"],"foo":1}}"#.into(), r#"{"loaded":true,"config":{"plugins":{"extraKnownMarketplaces":{"g":{"source":{"source":"github","repo":"o/r","sparsePaths":["a"]}},"u":{"source":{"source":"url","url":"http://127.0.0.1:1/m.json"}}},"options":{"p":{"s":"v","n":2,"b":false}},"suppressedBuiltins":["x@m","x@m"]}},"diagnostics":[]}"#),
            ("skills-catchall", r#"{"skills":{"x":{"enable":"no"}}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["skills.x.enable: Invalid input: expected boolean, received string"]}"#),
            ("skills-catchall-num", r#"{"skills":{"x":5}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["skills.x: Invalid input: expected object, received number"]}"#),
            ("skills-windows", r#"{"skills":{"C:\\a\\SKILL.md":{"enable":false},"\\\\srv\\SKILL.md":{},"/u":{"enable":true,"more":1},"enabled":true}}"#.into(), r#"{"loaded":true,"config":{"skills":{"enabled":true},"skillOverrides":{"C:\\a\\SKILL.md":{"enable":false},"\\\\srv\\SKILL.md":{},"/u":{"enable":true}}},"diagnostics":[]}"#),
            ("skill-passthrough", r#"{"skill":{"/a":{"enable":true,"extra":1}},"skills":{"/a":{"enable":false},"/b":{}},"command":{"/c":{"x":1}}}"#.into(), r#"{"loaded":true,"config":{"skillOverrides":{"/a":{"enable":false},"/b":{}},"commandOverrides":{"/c":{"x":1}}},"diagnostics":[]}"#),
            ("skill-bad", r#"{"skill":{"/a":{"enable":1}}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["skill./a.enable: Invalid input: expected boolean, received number"]}"#),
            ("ui-null", r#"{"ui":null}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["ui: Invalid input: expected object, received null"]}"#),
            ("schema-num", r#"{"$schema":1}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["$schema: Invalid input: expected string, received number"]}"#),
            ("unknown-nested", r#"{"permission":{"mode":"plan","other":1},"storage":{"x":1}}"#.into(), r#"{"loaded":true,"config":{"permission":{"mode":"plan"},"storage":{}},"diagnostics":[]}"#),
            ("legacy-cua-both", r#"{"plugins":{"enabledPlugins":{"computer-use@zcode-plugins-official":false},"suppressedBuiltins":["computer-use@zcode-plugins-official","zcode-cua@zcode-plugins-official"]}}"#.into(), r#"{"loaded":true,"config":{"plugins":{"enabledPlugins":{"computer-use@zcode-plugins-official":false},"suppressedBuiltins":["computer-use@zcode-plugins-official"]}},"diagnostics":[]}"#),
            ("deep-array-index", r#"{"permission":{"disallowedTools":["a",2,"c",4]}}"#.into(), r#"{"loaded":false,"config":{},"diagnostics":["permission.disallowedTools.1: Invalid input: expected string, received number; permission.disallowedTools.3: Invalid input: expected string, received number"]}"#),
            ("nul-in-key", null_key, r#"{"loaded":true,"config":{},"diagnostics":[]}"#),
            // Deviation: the original refuses 1e400 (`network.timeout: Invalid input: expected
            // number, received Infinity`); the port reads it as the largest finite double.
            ("num-overflow", r#"{"network":{"timeout":1e400}}"#.into(), r#"{"loaded":true,"config":{"network":{"timeout":1.7976931348623157e+308}},"diagnostics":[]}"#),
        ];
        let count = cases.len();
        for (name, text, expected) in cases {
            let path = format!("{root}/{name}.json");
            std::fs::write(&path, &text).expect("the case file can be written");
            let loaded = load_file_config(Some(&path), &FileConfigOptions::default(), &root);
            let messages: Vec<&str> = loaded
                .diagnostics
                .iter()
                .map(|d| d.message.as_str())
                .collect();
            let actual = to_string(&json!({
                "loaded": loaded.loaded,
                "config": loaded.config,
                "diagnostics": messages,
            }));
            assert_eq!(actual, expected, "case {name}");
        }
        assert_eq!(count, 30);
    }

    fn file_text(path: &str) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|_| "MISSING".to_owned())
    }

    fn file_mode(path: &str) -> u32 {
        std::fs::metadata(path)
            .map(|meta| meta.permissions().mode() & 0o777)
            .unwrap_or(0)
    }

    fn case_file(root: &str, name: &str, initial: Option<&str>) -> String {
        let dir = format!("{root}/{name}");
        std::fs::create_dir_all(&dir).expect("the case directory can be created");
        let path = format!("{dir}/config.json");
        if let Some(text) = initial {
            std::fs::write(&path, text).expect("the initial file can be written");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))
                .expect("the initial mode can be set");
        }
        path
    }

    #[test]
    fn locale_save_writes_what_the_original_writes() {
        let root = scratch("locale");
        let path = case_file(&root, "new", None);
        let result = update_ui_locale_in_file_config(&path, UiLocale::ZhCn, &root).expect("saves");
        assert_eq!(result.path, path);
        assert_eq!(
            file_text(&path),
            "{\n  \"ui\": {\n    \"locale\": \"zh-CN\"\n  }\n}\n"
        );
        assert_eq!(file_mode(&path), 0o600);

        let path = case_file(
            &root,
            "keep",
            Some(r#"{"b":1,"ui":{"theme":"dark","locale":"en-US"},"a":[1]}"#),
        );
        update_ui_locale_in_file_config(&path, UiLocale::FaIr, &root).expect("saves");
        assert_eq!(
            file_text(&path),
            "{\n  \"b\": 1,\n  \"ui\": {\n    \"theme\": \"dark\",\n    \"locale\": \"fa-IR\"\n  },\n  \"a\": [\n    1\n  ]\n}\n"
        );

        let path = case_file(&root, "ui-not-object", Some(r#"{"ui":5}"#));
        update_ui_locale_in_file_config(&path, UiLocale::Auto, &root).expect("saves");
        assert_eq!(
            file_text(&path),
            "{\n  \"ui\": {\n    \"locale\": \"auto\"\n  }\n}\n"
        );

        let path = case_file(&root, "array", Some("[1]"));
        let error =
            update_ui_locale_in_file_config(&path, UiLocale::ZhCn, &root).expect_err("array");
        assert_eq!(
            error.message,
            format!("Config file must contain a JSON object: {path}")
        );
        assert_eq!(error.cause, None);
        assert_eq!(
            (file_text(&path).as_str(), file_mode(&path)),
            ("[1]", 0o644)
        );

        let path = case_file(&root, "badjson", Some("{ bad"));
        let error = update_ui_locale_in_file_config(&path, UiLocale::ZhCn, &root).expect_err("bad");
        assert_eq!(
            error.message,
            format!("Unable to parse config file as JSON: {path}")
        );
        assert_eq!(
            error.cause.as_deref(),
            Some("Expected property name or '}' in JSON at position 2 (line 1 column 3)")
        );

        let nested = format!("{root}/nested/a/b/config.json");
        let result =
            update_ui_locale_in_file_config(&nested, UiLocale::ZhCn, &root).expect("saves");
        assert_eq!(result.path, nested);
        assert_eq!(file_mode(&nested), 0o600);
    }

    #[test]
    fn plugin_saves_write_what_the_original_writes() {
        let root = scratch("plugins");
        let cua = "computer-use@zcode-plugins-official";
        let legacy = "zcode-cua@zcode-plugins-official";

        let path = case_file(
            &root,
            "enabled-legacy",
            Some(
                r#"{"plugins":{"enabledPlugins":{"zcode-cua@zcode-plugins-official":true,"x@m":false}}}"#,
            ),
        );
        let result = update_plugin_enabled_in_file_config(&path, legacy, false, &root).expect("ok");
        assert_eq!((result.enabled, result.plugin_id.as_str()), (false, legacy));
        assert_eq!(
            file_text(&path),
            "{\n  \"plugins\": {\n    \"enabledPlugins\": {\n      \"x@m\": false,\n      \"computer-use@zcode-plugins-official\": false\n    }\n  }\n}\n"
        );

        let path = case_file(
            &root,
            "options",
            Some(
                r#"{"plugins":{"options":{"zcode-cua@zcode-plugins-official":{"a":1,"s":"secret","c":true},"y@m":{"k":1}}}}"#,
            ),
        );
        let options = json!({ "b": 2 }).as_object().cloned().expect("an object");
        let result =
            update_plugin_options_in_file_config(&path, cua, &options, &["c".to_owned()], &root)
                .expect("ok");
        assert_eq!(result.cleared_option_keys, vec!["c".to_owned()]);
        assert_eq!(
            file_text(&path),
            "{\n  \"plugins\": {\n    \"options\": {\n      \"y@m\": {\n        \"k\": 1\n      },\n      \"computer-use@zcode-plugins-official\": {\n        \"a\": 1,\n        \"s\": \"secret\",\n        \"b\": 2\n      }\n    }\n  }\n}\n"
        );

        let path = case_file(
            &root,
            "remove",
            Some(
                r#"{"plugins":{"enabledPlugins":{"x@m":true,"y@m":true},"options":{"x@m":{"a":1}}}}"#,
            ),
        );
        let result = remove_plugin_from_file_config(&path, "x@m", &root).expect("ok");
        assert_eq!(
            (result.removed_enabled, result.removed_options),
            (true, true)
        );
        assert_eq!(
            file_text(&path),
            "{\n  \"plugins\": {\n    \"enabledPlugins\": {\n      \"y@m\": true\n    },\n    \"options\": {}\n  }\n}\n"
        );

        let path = case_file(&root, "remove-none", Some(r#"{"plugins":{}}"#));
        let result = remove_plugin_from_file_config(&path, "x@m", &root).expect("ok");
        assert_eq!(
            (result.removed_enabled, result.removed_options),
            (false, false)
        );
        assert_eq!(
            (file_text(&path).as_str(), file_mode(&path)),
            (r#"{"plugins":{}}"#, 0o644)
        );

        let path = case_file(
            &root,
            "remove-enabled",
            Some(
                r#"{"plugins":{"enabledPlugins":{"computer-use@zcode-plugins-official":true},"options":{"computer-use@zcode-plugins-official":{"a":1}}}}"#,
            ),
        );
        let result = remove_plugin_enabled_from_file_config(&path, legacy, &root).expect("ok");
        assert!(result.removed_enabled);
        assert_eq!(
            file_text(&path),
            "{\n  \"plugins\": {\n    \"enabledPlugins\": {},\n    \"options\": {\n      \"computer-use@zcode-plugins-official\": {\n        \"a\": 1\n      }\n    }\n  }\n}\n"
        );

        let path = case_file(
            &root,
            "suppress-add",
            Some(
                r#"{"plugins":{"suppressedBuiltins":["zcode-cua@zcode-plugins-official",5,"b@m"]}}"#,
            ),
        );
        assert!(
            add_suppressed_builtin_in_file_config(&path, cua, &root)
                .expect("ok")
                .suppressed
        );
        assert_eq!(
            file_text(&path),
            "{\n  \"plugins\": {\n    \"suppressedBuiltins\": [\n      \"b@m\",\n      \"computer-use@zcode-plugins-official\"\n    ]\n  }\n}\n"
        );

        // Already suppressed: the original still rewrites the file (the alias filter removes
        // the id, so the lengths differ).
        let path = case_file(
            &root,
            "suppress-idem",
            Some(r#"{"plugins":{"suppressedBuiltins":["b@m"]}}"#),
        );
        assert!(
            add_suppressed_builtin_in_file_config(&path, "b@m", &root)
                .expect("ok")
                .suppressed
        );
        assert_eq!(file_mode(&path), 0o600);

        let path = case_file(
            &root,
            "suppress-remove",
            Some(r#"{"plugins":{"suppressedBuiltins":["b@m","c@m"]}}"#),
        );
        let result = remove_suppressed_builtin_in_file_config(&path, "b@m", &root).expect("ok");
        assert!(!result.suppressed);
        assert_eq!(
            file_text(&path),
            "{\n  \"plugins\": {\n    \"suppressedBuiltins\": [\n      \"c@m\"\n    ]\n  }\n}\n"
        );
        let path = case_file(
            &root,
            "suppress-none",
            Some(r#"{"plugins":{"suppressedBuiltins":["c@m"]}}"#),
        );
        remove_suppressed_builtin_in_file_config(&path, "b@m", &root).expect("ok");
        assert_eq!(file_mode(&path), 0o644);

        let path = case_file(
            &root,
            "by-default",
            Some(r#"{"plugins":{"enabledPlugins":{"a@m":false}}}"#),
        );
        let ids: Vec<String> = ["a@m", "b@m", "c@m"].map(str::to_owned).to_vec();
        let result = enable_plugins_by_default_in_file_config(&path, &ids, &root).expect("ok");
        assert_eq!(result.enabled_ids, vec!["b@m".to_owned(), "c@m".to_owned()]);
        assert_eq!(
            file_text(&path),
            "{\n  \"plugins\": {\n    \"enabledPlugins\": {\n      \"a@m\": false,\n      \"b@m\": true,\n      \"c@m\": true\n    }\n  }\n}\n"
        );
        let path = case_file(&root, "by-default-empty", Some("{}"));
        let result = enable_plugins_by_default_in_file_config(&path, &[], &root).expect("ok");
        assert!(result.enabled_ids.is_empty());
        assert_eq!(file_mode(&path), 0o644);
    }

    #[test]
    fn paths_resolve_as_the_original() {
        assert_eq!(
            get_default_config_path("/h"),
            "/h/.polybius/cli/config.json"
        );
        assert_eq!(resolve_path("~/x/y", "/h"), "/h/x/y");
        assert_eq!(resolve_path("/a/../b/./c", "/h"), "/b/c");
        assert_eq!(resolve_path("~", "/h"), format!("{}/~", process_cwd()));
    }
}
