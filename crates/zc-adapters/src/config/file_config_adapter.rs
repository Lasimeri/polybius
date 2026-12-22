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
//! - `JSON.parse` is [`js_json_parse`]: a parser that accepts exactly what `JSON.parse` accepts
//!   and reports a syntax error with the wording of JavaScriptCore (bun), the engine the probes
//!   run on (`lanes/t4/json_parse_probe.ts`, `json_parse_probe2.ts`: 136 inputs pinned). The
//!   shipped original runs on Node, whose V8 words the same errors differently (for example
//!   `Unexpected end of JSON input` for an empty file); V8's texts cannot be pinned under
//!   `./x js`, which runs bun only, so the pinnable wording is the one reproduced.
//! - Three inputs JavaScript reads differently, because a Rust value cannot hold them: a number
//!   literal beyond the double range (`1e400`, JavaScript Infinity, which every number key then
//!   refuses with `expected number, received Infinity`) is read as the largest finite double; a
//!   lone surrogate escape (`"\ud800"`) becomes U+FFFD; a character outside the BMP in token
//!   position is named as U+FFFD instead of its high surrogate. Nesting deeper than 1,000
//!   arrays or objects is refused with `Maximum call stack size exceeded.` (JavaScriptCore
//!   parses deeper; the limit keeps the recursive consumers of the value off the stack limit).
//! - A file that exists but cannot be read gives the Rust I/O error text in its diagnostic
//!   (Node words it as `EISDIR: illegal operation on a directory, read` and the like).

use std::fmt;
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value};
use zc_contracts::config::index::UiLocale;
use zc_json::stringify::{js_ordered, to_string_pretty};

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

// ============================================================
// JSON.parse with JavaScriptCore's error texts
// ============================================================

/// The nesting limit of [`js_json_parse`].
const MAX_JSON_DEPTH: usize = 1000;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    End,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Dot,
    LParen,
    RParen,
    Assign,
    Semi,
    Str(String),
    Num(f64),
    True,
    False,
    Null,
    Ident(String),
}

impl Token {
    /// The character of a punctuation token, for `Unexpected token '<c>'`.
    fn punct(&self) -> char {
        match self {
            Token::LBracket => '[',
            Token::RBracket => ']',
            Token::LBrace => '{',
            Token::RBrace => '}',
            Token::Comma => ',',
            Token::Colon => ':',
            Token::Dot => '.',
            Token::LParen => '(',
            Token::RParen => ')',
            Token::Assign => '=',
            _ => ';',
        }
    }
}

struct Lexer {
    chars: Vec<char>,
    pos: usize,
}

impl Lexer {
    fn peek_is(&self, offset: usize, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(index, c)| self.chars.get(self.pos + offset + index) == Some(&c))
    }

    /// The next token, or the lexer's error text.
    fn next(&mut self) -> Result<Token, String> {
        while matches!(self.chars.get(self.pos), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
        let Some(&c) = self.chars.get(self.pos) else {
            return Ok(Token::End);
        };
        let single = match c {
            '[' => Some(Token::LBracket),
            ']' => Some(Token::RBracket),
            '{' => Some(Token::LBrace),
            '}' => Some(Token::RBrace),
            ',' => Some(Token::Comma),
            ':' => Some(Token::Colon),
            '.' => Some(Token::Dot),
            '(' => Some(Token::LParen),
            ')' => Some(Token::RParen),
            '=' => Some(Token::Assign),
            ';' => Some(Token::Semi),
            _ => None,
        };
        if let Some(token) = single {
            self.pos += 1;
            return Ok(token);
        }
        match c {
            '"' => self.string(),
            '\'' => Err("Single quotes (') are not allowed in JSON".to_owned()),
            '-' | '0'..='9' => self.number(),
            't' if self.peek_is(1, "rue") => {
                self.pos += 4;
                Ok(Token::True)
            }
            'f' if self.peek_is(1, "alse") => {
                self.pos += 5;
                Ok(Token::False)
            }
            'n' if self.peek_is(1, "ull") => {
                self.pos += 4;
                Ok(Token::Null)
            }
            c if c.is_ascii_alphabetic() || c == '_' || c == '$' => {
                let start = self.pos;
                while self
                    .chars
                    .get(self.pos)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
                {
                    self.pos += 1;
                }
                Ok(Token::Ident(self.chars[start..self.pos].iter().collect()))
            }
            c => {
                let shown = if u32::from(c) > 0xFFFF { '\u{FFFD}' } else { c };
                Err(format!("Unrecognized token '{shown}'"))
            }
        }
    }

    fn string(&mut self) -> Result<Token, String> {
        self.pos += 1;
        let mut units: Vec<u16> = Vec::new();
        loop {
            let Some(&c) = self.chars.get(self.pos) else {
                return Err("Unterminated string".to_owned());
            };
            if c == '"' {
                self.pos += 1;
                return Ok(Token::Str(String::from_utf16_lossy(&units)));
            }
            if c == '\\' {
                self.pos += 1;
                let Some(&escape) = self.chars.get(self.pos) else {
                    return Err("Unterminated string".to_owned());
                };
                let unit = match escape {
                    '"' => 0x22,
                    '\\' => 0x5C,
                    '/' => 0x2F,
                    'b' => 0x08,
                    'f' => 0x0C,
                    'n' => 0x0A,
                    'r' => 0x0D,
                    't' => 0x09,
                    'u' => {
                        if self.chars.len() - self.pos < 5 {
                            return Err("\\u must be followed by 4 hex digits".to_owned());
                        }
                        let digits = &self.chars[self.pos + 1..self.pos + 5];
                        if !digits.iter().all(char::is_ascii_hexdigit) {
                            let shown: String = self.chars[self.pos..self.pos + 5].iter().collect();
                            return Err(format!("\"\\{shown}\" is not a valid unicode escape"));
                        }
                        let unit = digits.iter().fold(0u16, |acc, digit| {
                            (acc << 4) | digit.to_digit(16).map_or(0, |d| d as u16)
                        });
                        self.pos += 4;
                        unit
                    }
                    other => return Err(format!("Invalid escape character {other}")),
                };
                units.push(unit);
                self.pos += 1;
                continue;
            }
            if u32::from(c) < 0x20 {
                return Err("Unterminated string".to_owned());
            }
            let mut buffer = [0u16; 2];
            units.extend_from_slice(c.encode_utf16(&mut buffer));
            self.pos += 1;
        }
    }

    fn number(&mut self) -> Result<Token, String> {
        let digit_at =
            |lexer: &Lexer, at: usize| lexer.chars.get(at).is_some_and(char::is_ascii_digit);
        let start = self.pos;
        if self.chars.get(self.pos) == Some(&'-') {
            self.pos += 1;
        }
        match self.chars.get(self.pos) {
            Some('0') => self.pos += 1,
            Some('1'..='9') => {
                while digit_at(self, self.pos) {
                    self.pos += 1;
                }
            }
            _ => return Err("Invalid number".to_owned()),
        }
        if self.chars.get(self.pos) == Some(&'.') {
            self.pos += 1;
            if !digit_at(self, self.pos) {
                return Err("Invalid digits after decimal point".to_owned());
            }
            while digit_at(self, self.pos) {
                self.pos += 1;
            }
        }
        if matches!(self.chars.get(self.pos), Some('e' | 'E')) {
            let mut at = self.pos + 1;
            if matches!(self.chars.get(at), Some('+' | '-')) {
                at += 1;
            }
            if digit_at(self, at) {
                while digit_at(self, at) {
                    at += 1;
                }
                self.pos = at;
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        Ok(Token::Num(text.parse::<f64>().unwrap_or(f64::NAN)))
    }
}

/// A JSON number as `JSON.parse` gives it: integer-valued numbers in the safe range are
/// integers (`-0` is `0`); a literal beyond the double range is the largest finite double.
fn json_number(n: f64) -> Value {
    let finite = if n.is_infinite() {
        f64::MAX.copysign(n)
    } else {
        n
    };
    zc_json::number::canonical(finite).map_or(Value::Null, Value::Number)
}

enum Frame {
    Array(Vec<Value>),
    Object(Map<String, Value>, String),
}

/// `JSON.parse(text)`. The error is the `message` of the `SyntaxError` JavaScriptCore throws
/// (`JSON Parse error: <reason>`): a lexer error wins, then the parser's, then `Unable to parse
/// JSON string` for text left after a complete value.
pub fn js_json_parse(text: &str) -> Result<Value, String> {
    let prefixed = |reason: String| format!("JSON Parse error: {reason}");
    let mut lexer = Lexer {
        chars: text.chars().collect(),
        pos: 0,
    };
    let mut stack: Vec<Frame> = Vec::new();
    let mut token = lexer.next().map_err(prefixed)?;
    loop {
        if matches!(token, Token::LBracket | Token::LBrace) && stack.len() >= MAX_JSON_DEPTH {
            return Err("Maximum call stack size exceeded.".to_owned());
        }
        let mut value = match token {
            Token::LBracket => {
                token = lexer.next().map_err(prefixed)?;
                if token == Token::RBracket {
                    Value::Array(Vec::new())
                } else {
                    stack.push(Frame::Array(Vec::new()));
                    continue;
                }
            }
            Token::LBrace => {
                token = lexer.next().map_err(prefixed)?;
                match token {
                    Token::RBrace => Value::Object(Map::new()),
                    Token::Str(key) => {
                        token = lexer.next().map_err(prefixed)?;
                        if token != Token::Colon {
                            return Err(prefixed(
                                "Expected ':' before value in object property definition"
                                    .to_owned(),
                            ));
                        }
                        token = lexer.next().map_err(prefixed)?;
                        stack.push(Frame::Object(Map::new(), key));
                        continue;
                    }
                    _ => return Err(prefixed("Expected '}'".to_owned())),
                }
            }
            Token::Str(text) => Value::String(text),
            Token::Num(n) => json_number(n),
            Token::True => Value::Bool(true),
            Token::False => Value::Bool(false),
            Token::Null => Value::Null,
            Token::Ident(name) => {
                return Err(prefixed(format!("Unexpected identifier \"{name}\"")));
            }
            Token::End => return Err(prefixed("Unexpected EOF".to_owned())),
            other => return Err(prefixed(format!("Unexpected token '{}'", other.punct()))),
        };
        // The value is complete: hand it to the open containers, closing those that end here.
        loop {
            let Some(frame) = stack.pop() else {
                return match lexer.next().map_err(prefixed)? {
                    Token::End => Ok(value),
                    _ => Err(prefixed("Unable to parse JSON string".to_owned())),
                };
            };
            match frame {
                Frame::Array(mut items) => {
                    items.push(value);
                    token = lexer.next().map_err(prefixed)?;
                    match token {
                        Token::Comma => {
                            token = lexer.next().map_err(prefixed)?;
                            if token == Token::RBracket {
                                return Err(prefixed(
                                    "Unexpected comma at the end of array expression".to_owned(),
                                ));
                            }
                            stack.push(Frame::Array(items));
                            break;
                        }
                        Token::RBracket => value = Value::Array(items),
                        _ => return Err(prefixed("Expected ']'".to_owned())),
                    }
                }
                Frame::Object(mut map, key) => {
                    map.insert(key, value);
                    token = lexer.next().map_err(prefixed)?;
                    match token {
                        Token::Comma => {
                            token = lexer.next().map_err(prefixed)?;
                            let Token::Str(next_key) = token else {
                                return Err(prefixed(
                                    "Property name must be a string literal".to_owned(),
                                ));
                            };
                            token = lexer.next().map_err(prefixed)?;
                            if token != Token::Colon {
                                return Err(prefixed(
                                    "Expected ':' before value in object property definition"
                                        .to_owned(),
                                ));
                            }
                            token = lexer.next().map_err(prefixed)?;
                            stack.push(Frame::Object(map, next_key));
                            break;
                        }
                        Token::RBrace => value = Value::Object(js_ordered(map)),
                        _ => return Err(prefixed("Expected '}'".to_owned())),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! Expected values pinned by running the original under bun: `lanes/t4/json_parse_probe.ts`
    //! (sections A and D, printout `scratch/jsonp-out/1796183605293.txt`),
    //! `lanes/t4/json_parse_probe2.ts` (section E, `1796183704559-2.txt`) and
    //! `lanes/t4/port_probe.ts` (section W, `scratch/port-out/1796185012887.txt`).

    use std::os::unix::fs::PermissionsExt as _;

    use serde_json::json;
    use zc_json::stringify::to_string;

    use super::*;

    /// A JSON `\uXXXX` escape, built so that no tool decodes it on the way into this file.
    fn esc(hex: &str) -> String {
        format!("\\u{hex}")
    }

    fn outcome(text: &str) -> String {
        match js_json_parse(text) {
            Ok(value) => format!("OK {}", to_string(&value)),
            Err(message) => message
                .strip_prefix("JSON Parse error: ")
                .map_or_else(|| format!("RAW {message}"), str::to_owned),
        }
    }

    #[test]
    fn json_parse_errors_carry_the_javascriptcore_texts() {
        let expected_colon = "Expected ':' before value in object property definition";
        let quotes = "Single quotes (') are not allowed in JSON";
        let unable = "Unable to parse JSON string";
        let property = "Property name must be a string literal";
        let trailing = "Unexpected comma at the end of array expression";
        let four = "\\u must be followed by 4 hex digits";
        let cases: Vec<(String, &str)> = vec![
            ("".into(), "Unexpected EOF"),
            (" ".into(), "Unexpected EOF"),
            ("\n".into(), "Unexpected EOF"),
            ("{".into(), "Expected '}'"),
            ("[".into(), "Unexpected EOF"),
            ("{ bad".into(), "Expected '}'"),
            ("{ \"a\" }".into(), expected_colon),
            ("{ \"a\": }".into(), "Unexpected token '}'"),
            ("{ \"a\": 1,}".into(), property),
            ("{ \"a\": 1 \"b\": 2}".into(), "Expected '}'"),
            ("[1,]".into(), trailing),
            ("[1 2]".into(), "Expected ']'"),
            ("{\"a\":1}x".into(), unable),
            ("{\"a\":1} // c".into(), "Unrecognized token '/'"),
            ("// c".into(), "Unrecognized token '/'"),
            ("/* c */ {}".into(), "Unrecognized token '/'"),
            ("\u{feff}{}".into(), "Unrecognized token '\u{feff}'"),
            ("'a'".into(), quotes),
            ("{'a':1}".into(), quotes),
            ("{a:1}".into(), "Expected '}'"),
            ("tru".into(), "Unexpected identifier \"tru\""),
            ("truex".into(), unable),
            ("nul".into(), "Unexpected identifier \"nul\""),
            ("NaN".into(), "Unexpected identifier \"NaN\""),
            ("Infinity".into(), "Unexpected identifier \"Infinity\""),
            ("-".into(), "Invalid number"),
            ("-a".into(), "Invalid number"),
            ("01".into(), unable),
            ("1.".into(), "Invalid digits after decimal point"),
            (".5".into(), "Unexpected token '.'"),
            ("1e".into(), unable),
            ("1e+".into(), unable),
            ("+1".into(), "Unrecognized token '+'"),
            ("\"abc".into(), "Unterminated string"),
            ("\"a\\x\"".into(), "Invalid escape character x"),
            ("\"a\\u12\"".into(), four),
            ("\"a\nb\"".into(), "Unterminated string"),
            ("\"\t\"".into(), "Unterminated string"),
            ("]".into(), "Unexpected token ']'"),
            ("}".into(), "Unexpected token '}'"),
            (":".into(), "Unexpected token ':'"),
            (",".into(), "Unexpected token ','"),
            ("{\"a\" 1}".into(), expected_colon),
            ("{,}".into(), "Expected '}'"),
            ("[,1]".into(), "Unexpected token ','"),
            ("{\"a\":1,,}".into(), property),
            ("1 2".into(), unable),
            ("{} {}".into(), unable),
            ("\u{0}".into(), "Unrecognized token '\u{0}'"),
            ("x".into(), "Unexpected identifier \"x\""),
            ("@".into(), "Unrecognized token '@'"),
            ("\u{e9}".into(), "Unrecognized token '\u{e9}'"),
            ("{\"a\":\u{a0}1}".into(), "Unrecognized token '\u{a0}'"),
            ("{\"a\":1".into(), "Expected '}'"),
            ("[1".into(), "Expected ']'"),
            ("{\"a\"".into(), expected_colon),
            ("{\"a\":".into(), "Unexpected EOF"),
            ("\"".into(), "Unterminated string"),
            ("[\"a\" \"b\"]".into(), "Expected ']'"),
            ("{\"a\":[}".into(), "Unexpected token '}'"),
            ("{\"a\":{]}".into(), "Expected '}'"),
            ("-01".into(), unable),
            ("1e5x".into(), unable),
            ("0x10".into(), unable),
            ("[true false]".into(), "Expected ']'"),
            ("{\"a\":true,}".into(), property),
            ("{\"a\":tru}".into(), "Unexpected identifier \"tru\""),
            ("\u{2028}".into(), "Unrecognized token '\u{2028}'"),
            ("[1,\n2,\n]".into(), trailing),
            ("{\n  \"a\": 1,\n}\n".into(), property),
            ("falsy".into(), "Unexpected identifier \"falsy\""),
            ("nulll".into(), unable),
            (
                "[\"\\u00G0\"]".into(),
                "\"\\u00G0\" is not a valid unicode escape",
            ),
            ("\"\\".into(), "Unterminated string"),
            ("[1]]".into(), unable),
            ("{}}".into(), unable),
            ("\r\n{".into(), "Expected '}'"),
            ("\u{b}{}".into(), "Unrecognized token '\u{b}'"),
            ("\u{c}{}".into(), "Unrecognized token '\u{c}'"),
            // Section E.
            ("(".into(), "Unexpected token '('"),
            (")".into(), "Unexpected token ')'"),
            ("=".into(), "Unexpected token '='"),
            (";".into(), "Unexpected token ';'"),
            ("$a".into(), "Unexpected identifier \"$a\""),
            ("_a".into(), "Unexpected identifier \"_a\""),
            ("a1".into(), "Unexpected identifier \"a1\""),
            ("[1e]".into(), "Expected ']'"),
            ("[1.e5]".into(), "Invalid digits after decimal point"),
            ("[-]".into(), "Invalid number"),
            ("1.5e".into(), unable),
            ("[01]".into(), "Expected ']'"),
            ("{\"a\"=1}".into(), expected_colon),
            ("[1;]".into(), "Expected ']'"),
            ("{\"a\":1;}".into(), "Expected '}'"),
            ("[(]".into(), "Unexpected token '('"),
            ("{\"a\":)}".into(), "Unexpected token ')'"),
            ("[1E+5,2e-3,-0.0e-0]".into(), "OK [100000,0.002,0]"),
            ("1.5e+".into(), unable),
            ("[1e5.5]".into(), "Expected ']'"),
            ("[.]".into(), "Unexpected token '.'"),
            ("{.}".into(), "Expected '}'"),
            ("{\"a\":.5}".into(), "Unexpected token '.'"),
            ("-.5".into(), "Invalid number"),
            ("[--1]".into(), "Invalid number"),
            ("[1-]".into(), "Invalid number"),
            (
                format!("[\"{}{}\"]", esc("0041"), esc("004a")),
                "OK [\"AJ\"]",
            ),
            (
                format!("[\"{}{}\"]", esc("d83d"), esc("de00")),
                "OK [\"\u{1f600}\"]",
            ),
            (
                "[\"\\b\\f\\n\\r\\t\\/\\\\\\\"\"]".into(),
                "OK [\"\\b\\f\\n\\r\\t/\\\\\\\"\"]",
            ),
            ("[\"\\'\"]".into(), "Invalid escape character '"),
            ("[\"\\a\"]".into(), "Invalid escape character a"),
            ("\"\\u".into(), four),
            ("\"\\u00".into(), four),
            ("\"\\u00e".into(), four),
            (format!("\"{}", esc("00e9")), "Unterminated string"),
            (format!("\"{}\"", esc("00e9")), "OK \"\u{e9}\""),
            (format!("[\"{}", esc("00e9")), "Unterminated string"),
            ("n".into(), "Unexpected identifier \"n\""),
            ("t".into(), "Unexpected identifier \"t\""),
            ("f".into(), "Unexpected identifier \"f\""),
            ("true".into(), "OK true"),
            ("false".into(), "OK false"),
            ("null".into(), "OK null"),
            ("[true,false,null]".into(), "OK [true,false,null]"),
            ("{\"\":1}".into(), "OK {\"\":1}"),
            ("\"\u{7f}\"".into(), "OK \"\u{7f}\""),
            ("{\"a\":1}\n".into(), "OK {\"a\":1}"),
            ("[1]\t".into(), "OK [1]"),
            ("{\"a\":{\"b\":{\"c\":[1,{\"d\":2,}]}}}".into(), property),
            ("[1,{]".into(), "Expected '}'"),
            ("[1,{\"a\"]".into(), expected_colon),
            // Section B: key order, duplicate keys, number forms.
            ("{\"a\":1,\"b\":2,\"a\":3}".into(), "OK {\"a\":3,\"b\":2}"),
            (
                "{\"b\":1,\"2\":2,\"1\":3,\"x\":4}".into(),
                "OK {\"1\":3,\"2\":2,\"b\":1,\"x\":4}",
            ),
            (
                "[1.0,1e2,-0,12345678901234567890,0.1,1E-7,1e21]".into(),
                "OK [1,100,0,12345678901234567000,0.1,1e-7,1e+21]",
            ),
            (
                "{\"__proto__\":{\"a\":1}}".into(),
                "OK {\"__proto__\":{\"a\":1}}",
            ),
            (" \t\r\n{ } ".into(), "OK {}"),
        ];
        let count = cases.len();
        for (text, expected) in cases {
            assert_eq!(outcome(&text), expected, "input {text:?}");
        }
        assert_eq!(count, 135);
    }

    #[test]
    fn json_parse_differs_where_a_rust_value_cannot_follow() {
        // The original names the high surrogate U+D83D; a Rust string cannot hold it.
        assert_eq!(outcome("\u{1f600}"), "Unrecognized token '\u{fffd}'");
        assert_eq!(
            outcome("[\"a\",\u{1f600}]"),
            "Unrecognized token '\u{fffd}'"
        );
        // A lone surrogate escape becomes U+FFFD (JavaScript keeps the unit).
        assert_eq!(
            outcome(&format!("[\"{}\"]", esc("d800"))),
            "OK [\"\u{fffd}\"]"
        );
        // Beyond the double range: JavaScript gives Infinity (printed as null).
        assert_eq!(outcome("[1e400]"), "OK [1.7976931348623157e+308]");
        // Nesting: 1,000 levels parse; deeper is refused (JavaScriptCore parsed 5,000 levels and
        // answered `Unexpected EOF` for 200,000 unclosed brackets).
        let deep = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(outcome(&deep(1000)).starts_with("OK [[["));
        let refused = js_json_parse(&deep(1001)).expect_err("too deep");
        assert_eq!(refused, "Maximum call stack size exceeded.");
        let unclosed = js_json_parse(&"[".repeat(200_000)).expect_err("too deep");
        assert_eq!(unclosed, "Maximum call stack size exceeded.");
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
            Some("JSON Parse error: Expected '}'")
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
