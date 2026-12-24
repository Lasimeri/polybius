//! Port of `apps/zcode-cli/packages/bootstrap/src/app/bundled-plugins.ts` (724 lines): copies the
//! plugins an application brings along into the cache of the plugin storage, one directory per
//! version, and names the directories to load instead of those that could not be brought up to
//! date.
//!
//! THE SET OF BUNDLED PLUGINS IS AN INPUT and empty in this build: [`BundledPluginsHost::of_process`]
//! has neither assets nor base directories.
//!
//! DIFFERENCES OF FORM
//! - What the original takes from its process is [`BundledPluginsHost`]: the assets of a packaged
//!   program (`node:sea`), the base directories ([`candidate_base_dirs`]), the clock.
//! - `of_process()` gives no base directory, where the original looks beside its script, in its own
//!   directory and in the working directory: a project of the user that holds
//!   `packages/browser-use-plugin` would be taken for a bundled plugin.
//! - `resolveOfficialPluginRoots` builds a set of suppressed ids from `suppressedBuiltins` and `env`
//!   and never reads it (probe case "suppressed"): both inputs are absent here.
//! - A packaged list of files that is none ends with a message of this port's own.
//!
//! The hash of a plugin depends on the order of its files, which is that of
//! `zc_libs::locale_compare` (its header says for which characters it is proven).
//!
//! READ, NOT PROBED: the races with another process (a cache directory that is moved away between
//! two steps, or finished by the other process first).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_adapters::config::file_config_adapter::js_json_parse;
use zc_adapters::plugins::helpers::{make_directories, path_exists, read_directory};
use zc_adapters::plugins::official_marketplace::write_bundled_official_marketplace_partition_sync;
use zc_adapters::plugins::source_errors::PluginError;
use zc_adapters::plugins::zip_source::sha256_hex;
use zc_adapters::skills::roots::{dirname, join, resolve_path};
use zc_contracts::logging::logger::{LogContext, Logger};
use zc_contracts::plugins::index::ZCODE_OFFICIAL_PLUGIN_MARKETPLACE;
use zc_json::number::is_js_whitespace;
use zc_json::stringify::{to_string, to_string_pretty};
use zc_libs::locale_compare::{CompareOptions, Sensitivity, locale_compare};
use zc_rt::{Clock, SystemClock};
use zc_shared::mcp::ZCODE_CUA_OFFICIAL_PLUGIN_ID;

use super::official_plugin_cache_fs::{
    OfficialPluginCacheRetryBudget, OfficialPluginError, create_official_plugin_cache_retry_budget,
    get_official_plugin_cache_retry_attempts, is_transient_official_plugin_cache_fs_error,
    remove_official_plugin_cache_directory, rename_official_plugin_cache_path, write_file,
};
use super::official_plugin_definitions::{OfficialPluginDefinition, official_plugin_definitions};
use super::official_plugin_runtime::{
    OfficialRuntimeManifestInput, PluginHostProcess, write_official_plugin_runtime_manifest,
};
use super::official_plugin_seed_lock::{
    OfficialPluginSeedLockOptions, is_official_plugin_seed_lock_timeout_error,
    with_official_plugin_seed_lock,
};

const PLUGIN_ASSET_PREFIX: &str = "zcode-official-plugins/";
const SEED_MARKER_FILE: &str = ".zcode-plugin-seed.json";
const SEED_LOCK_TOTAL_BUDGET_MS: i64 = 15_000;
const PLUGIN_MANIFEST_PATH: &str = ".zcode-plugin/plugin.json";

/// The entries of a plugin's directory that belong to the plugin.
const INCLUDED_TOP_LEVEL_PATHS: [&str; 13] = [
    ".mcp.json",
    ".zcode-plugin",
    "README.md",
    "agents",
    "commands",
    "dist",
    "docs",
    "hooks",
    "output-styles",
    "package.json",
    // The browser skill imports scripts/browser-client.mjs from the plugin's directory.
    "scripts",
    "skills",
    "templates",
];

/// The assets packed into a program that is one file.
pub trait BundledPluginAssets: Send + Sync {
    /// The bytes of the asset `key`; `None` when there is none.
    fn asset(&self, key: &str) -> Option<Vec<u8>>;
}

/// What the bundled plugins take from the process.
#[derive(Clone)]
pub struct BundledPluginsHost {
    /// How a plugin's servers are started; its working directory is the one paths are relative to.
    pub process: PluginHostProcess,
    /// The assets, when the program is packaged with some. They come before the directories.
    pub assets: Option<Arc<dyn BundledPluginAssets>>,
    /// Where directories of bundled plugins are looked for, first match first.
    pub base_dirs: Vec<String>,
    /// The time.
    pub clock: Arc<dyn Clock>,
}

impl BundledPluginsHost {
    /// This process: a program without bundled plugins.
    pub fn of_process() -> BundledPluginsHost {
        BundledPluginsHost {
            process: PluginHostProcess::of_process(),
            assets: None,
            base_dirs: Vec::new(),
            clock: Arc::new(SystemClock::new()),
        }
    }
}

/// The input of [`resolve_official_plugin_roots`].
#[derive(Clone, Copy, Default)]
pub struct OfficialPluginRootsInput<'a> {
    /// Further directories of plugins; they come first.
    pub extra_roots: &'a [String],
    /// Gets a warning for every plugin that could not be brought up to date.
    pub logger: Option<&'a dyn Logger>,
    /// The plugin storage.
    pub storage_root: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SeedFile {
    mode: Option<u32>,
    path: String,
    sha256: String,
    source_path: Option<String>,
}

struct SeedPlugin {
    definition: &'static OfficialPluginDefinition,
    files: Vec<SeedFile>,
    hash: String,
    missing_seed_paths: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SeedKind {
    Filesystem,
    Sea,
}

impl SeedKind {
    fn name(self) -> &'static str {
        match self {
            SeedKind::Filesystem => "filesystem",
            SeedKind::Sea => "sea",
        }
    }
}

struct SeedSource {
    kind: SeedKind,
    plugins: Vec<SeedPlugin>,
}

/// Brings the cache of the bundled plugins up to date and gives the directories to load beside it:
/// the extra ones, then for every plugin that failed its newest usable older version.
pub fn resolve_official_plugin_roots(
    input: &OfficialPluginRootsInput<'_>,
    host: &BundledPluginsHost,
) -> Result<Vec<String>, OfficialPluginError> {
    let mut roots = input.extra_roots.to_vec();
    for definition in seed_bundled_official_plugins(input, host)? {
        // The computer plugin and what it talks to change together: an older version would be read
        // wrongly, so without the current one there is none.
        if definition.id() == ZCODE_CUA_OFFICIAL_PLUGIN_ID {
            continue;
        }
        roots.extend(find_usable_fallback(input.storage_root, definition)?);
    }
    let mut seen = HashSet::new();
    roots.retain(|root| seen.insert(root.clone()));
    Ok(roots)
}

/// Copies every bundled plugin that is not current; the plugins that failed for a reason the
/// program can live with.
fn seed_bundled_official_plugins(
    input: &OfficialPluginRootsInput<'_>,
    host: &BundledPluginsHost,
) -> Result<Vec<&'static OfficialPluginDefinition>, OfficialPluginError> {
    let Some(source) = resolve_seed_source(host)? else {
        return Ok(Vec::new());
    };
    // The directory names suppressed plugins too: otherwise a removed plugin could not be shown
    // and brought back.
    write_official_marketplace(input.storage_root, &source, host)?;
    let retry_budget = create_official_plugin_cache_retry_budget(None, Some(host.clock.clone()));
    // One deadline for all locks: a group of locks left behind must not stop the start once each.
    let lock_deadline_at = host.clock.wall_ms() + SEED_LOCK_TOTAL_BUDGET_MS;
    let mut failed = Vec::new();
    for plugin in &source.plugins {
        let target_root = cache_root(input.storage_root, plugin.definition);
        let error = if plugin.missing_seed_paths.is_empty() {
            let options = OfficialPluginSeedLockOptions {
                timeout_ms: Some((lock_deadline_at - host.clock.wall_ms()).max(0)),
                ..OfficialPluginSeedLockOptions::default()
            };
            let seeded = with_official_plugin_seed_lock(
                &target_root,
                || seed_plugin(&source, plugin, &target_root, &retry_budget, host),
                options,
                host.clock.as_ref(),
            );
            let Err(error) = seeded else { continue };
            let passing = is_transient_official_plugin_cache_fs_error(&error)
                || is_official_plugin_seed_lock_timeout_error(&error)
                // Another process replaced the whole directory while this one wrote into it. Only
                // a complete new one excuses that.
                || (error.is("ENOENT") && is_seed_current(&target_root, plugin));
            if !passing {
                return Err(error);
            }
            error
        } else {
            // One incomplete plugin must not take the others with it.
            OfficialPluginError::new(format!(
                "Bundled official plugin {} is missing required seed assets: {}",
                plugin.definition.name,
                plugin.missing_seed_paths.join(", ")
            ))
            .with_code("ZCODE_PLUGIN_SEED_INCOMPLETE")
        };
        warn_cache_degraded(input.logger, &error, plugin, &target_root);
        failed.push(plugin.definition);
    }
    Ok(failed)
}

/// Brings one plugin up to date; the caller holds its lock.
fn seed_plugin(
    source: &SeedSource,
    plugin: &SeedPlugin,
    target_root: &str,
    retry_budget: &OfficialPluginCacheRetryBudget,
    host: &BundledPluginsHost,
) -> Result<(), OfficialPluginError> {
    let name = plugin.definition.name;
    let manifest_file = manifest_file(plugin).ok_or_else(|| {
        OfficialPluginError::new(format!("Bundled plugin manifest is missing: {name}"))
    })?;
    let manifest_bytes = read_seed_file_bytes(source, plugin, manifest_file, host)?;
    let source_manifest = String::from_utf8_lossy(&manifest_bytes);
    let write_manifest = || {
        let input = OfficialRuntimeManifestInput {
            source_manifest_contents: Some(&source_manifest),
            plugin_name: name,
            retry_budget: Some(retry_budget.clone()),
            root_path: target_root,
        };
        write_official_plugin_runtime_manifest(&input, &host.process)
    };
    // Asked again under the lock: the process that had it before may have done the work.
    if is_seed_current(target_root, plugin) {
        cleanup_legacy_backup(target_root, retry_budget)?;
        match write_manifest() {
            Ok(()) => return Ok(()),
            Err(error) if is_transient_official_plugin_cache_fs_error(&error) => return Err(error),
            // The cached manifest is broken: the plugin is copied anew.
            Err(_) => {}
        }
    }

    let temporary_root = format!(
        "{target_root}.tmp-{}-{}",
        std::process::id(),
        host.clock.wall_ms()
    );
    remove_official_plugin_cache_directory(&temporary_root, retry_budget)?;
    make_directories(&temporary_root)?;
    let copied = copy_files(source, plugin, &temporary_root, host)
        .and_then(|()| replace_seed_root(&temporary_root, target_root, plugin, retry_budget, host))
        .and_then(|()| write_manifest());
    if copied.is_err() {
        // What stays behind has a name of its own; it must not hide the error of the copying.
        let _ = remove_official_plugin_cache_directory(&temporary_root, retry_budget);
    }
    copied
}

/// Writes the files and the marker into the temporary directory.
fn copy_files(
    source: &SeedSource,
    plugin: &SeedPlugin,
    temporary_root: &str,
    host: &BundledPluginsHost,
) -> Result<(), OfficialPluginError> {
    for file in &plugin.files {
        let bytes = read_seed_file_bytes(source, plugin, file, host)?;
        if sha256_hex(&bytes) != file.sha256 {
            return Err(OfficialPluginError::new(format!(
                "Bundled plugin asset hash mismatch: {}/{}",
                plugin.definition.name, file.path
            )));
        }
        let output_path = join(temporary_root, &file.path);
        make_directories(&dirname(&output_path))?;
        write_file(&output_path, &bytes)?;
        let mode = fs::Permissions::from_mode(mode_for_seed_file(&file.path, file.mode));
        fs::set_permissions(&output_path, mode)
            .map_err(|error| PluginError::system(&error, "chmod", &output_path))?;
    }
    let marker = to_string_pretty(&seed_marker(source, plugin), 2);
    write_file(&join(temporary_root, SEED_MARKER_FILE), marker.as_bytes())
}

/// The packaged plugins, else the ones found in directories; `None` without any.
fn resolve_seed_source(
    host: &BundledPluginsHost,
) -> Result<Option<SeedSource>, OfficialPluginError> {
    if let Some(source) = resolve_packaged_source(host)? {
        return Ok(Some(source));
    }
    let mut plugins = Vec::new();
    for definition in official_plugin_definitions() {
        if let Some(root_path) = resolve_filesystem_plugin_root(definition, host) {
            let files = collect_filesystem_plugin_files(&root_path, definition)?;
            plugins.push(seed_plugin_source(definition, files));
        }
    }
    Ok(seed_source(SeedKind::Filesystem, plugins))
}

fn resolve_packaged_source(
    host: &BundledPluginsHost,
) -> Result<Option<SeedSource>, OfficialPluginError> {
    let Some(packed) = host.assets.as_deref().and_then(read_packaged_manifest) else {
        return Ok(None);
    };
    let mut plugins = Vec::new();
    for definition in official_plugin_definitions() {
        let plugin = packed.iter().find(|item| {
            item["marketplace"] == ZCODE_OFFICIAL_PLUGIN_MARKETPLACE
                && item["name"] == definition.name
                && item["version"] == definition.version
        });
        if let Some(plugin) = plugin {
            let files = packaged_files(&plugin["files"]).ok_or_else(|| {
                OfficialPluginError::new(format!(
                    "Bundled plugin asset list is malformed: {}",
                    definition.name
                ))
            })?;
            plugins.push(seed_plugin_source(definition, files));
        }
    }
    Ok(seed_source(SeedKind::Sea, plugins))
}

fn seed_source(kind: SeedKind, plugins: Vec<SeedPlugin>) -> Option<SeedSource> {
    (!plugins.is_empty()).then_some(SeedSource { kind, plugins })
}

fn seed_plugin_source(
    definition: &'static OfficialPluginDefinition,
    files: Vec<SeedFile>,
) -> SeedPlugin {
    let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    SeedPlugin {
        definition,
        hash: hash_seed_files(&files),
        missing_seed_paths: find_missing_official_plugin_seed_paths(
            &definition.required_seed_paths,
            &paths,
        ),
        files,
    }
}

/// The required paths that are not among the files.
pub fn find_missing_official_plugin_seed_paths(
    required_seed_paths: &[String],
    paths: &[&str],
) -> Vec<String> {
    let missing = required_seed_paths.iter();
    missing
        .filter(|required| !paths.contains(&required.as_str()))
        .cloned()
        .collect()
}

/// The plugins of the packaged list; `None` when there is no list of the known form.
fn read_packaged_manifest(assets: &dyn BundledPluginAssets) -> Option<Vec<Value>> {
    let bytes = assets.asset(&format!("{PLUGIN_ASSET_PREFIX}manifest.json"))?;
    let mut manifest = js_json_parse(&String::from_utf8_lossy(&bytes)).ok()?;
    if manifest.get("version")?.as_f64() != Some(1.0) {
        return None;
    }
    match manifest.get_mut("plugins")?.take() {
        Value::Array(plugins) => Some(plugins),
        _ => None,
    }
}

fn packaged_files(files: &Value) -> Option<Vec<SeedFile>> {
    let files = files.as_array()?.iter();
    files
        .map(|file| {
            Some(SeedFile {
                mode: file["mode"].as_u64().map(|mode| mode as u32),
                path: file["path"].as_str()?.to_string(),
                sha256: file["sha256"].as_str()?.to_string(),
                source_path: None,
            })
        })
        .collect()
}

fn resolve_filesystem_plugin_root(
    definition: &OfficialPluginDefinition,
    host: &BundledPluginsHost,
) -> Option<String> {
    let places = host.base_dirs.iter().flat_map(|base_dir| {
        let base_dir = resolve_path(&host.process.cwd, base_dir);
        let candidates = definition.root_candidates.iter();
        candidates.map(move |relative_path| resolve_path(&base_dir, relative_path))
    });
    places
        .into_iter()
        .find(|root_path| path_exists(&join(root_path, PLUGIN_MANIFEST_PATH)))
}

fn collect_filesystem_plugin_files(
    root_path: &str,
    definition: &OfficialPluginDefinition,
) -> Result<Vec<SeedFile>, OfficialPluginError> {
    let mut allowed: HashSet<&str> = INCLUDED_TOP_LEVEL_PATHS.into_iter().collect();
    allowed.extend(definition.runtime_top_level_paths);
    let mut paths = Vec::new();
    walk_files(root_path, "", &allowed, &mut paths)?;
    let mut files = Vec::new();
    for path in paths {
        if !should_include_plugin_file(&path, &allowed) {
            continue;
        }
        let source_path = join(root_path, &path);
        let bytes = read_file(&source_path)?;
        let metadata = fs::metadata(&source_path)
            .map_err(|error| PluginError::system(&error, "stat", &source_path))?;
        files.push(SeedFile {
            mode: Some(mode_for_seed_file(
                &path,
                Some(metadata.permissions().mode()),
            )),
            sha256: sha256_hex(&bytes),
            path,
            source_path: Some(source_path),
        });
    }
    files.sort_by(|left, right| locale_compare(&left.path, &right.path, CompareOptions::default()));
    Ok(files)
}

/// The files below `root_path`, relative to it; links are left out.
fn walk_files(
    root_path: &str,
    directory: &str,
    allowed: &HashSet<&str>,
    paths: &mut Vec<String>,
) -> Result<(), OfficialPluginError> {
    for (name, file_type) in read_directory(&join(root_path, directory))? {
        if should_skip_directory(&name, directory.is_empty(), allowed) {
            continue;
        }
        let path = format!("{directory}{name}");
        if file_type.is_dir() {
            walk_files(root_path, &format!("{path}/"), allowed, paths)?;
        } else if file_type.is_file() {
            paths.push(path);
        }
    }
    Ok(())
}

fn read_file(path: &str) -> Result<Vec<u8>, OfficialPluginError> {
    fs::read(path).map_err(|error| PluginError::system(&error, "open", path).into())
}

fn read_seed_file_bytes(
    source: &SeedSource,
    plugin: &SeedPlugin,
    file: &SeedFile,
    host: &BundledPluginsHost,
) -> Result<Vec<u8>, OfficialPluginError> {
    if source.kind == SeedKind::Filesystem
        && let Some(source_path) = &file.source_path
    {
        return read_file(source_path);
    }
    let assets = host.assets.as_ref().ok_or_else(|| {
        OfficialPluginError::new("SEA plugin asset is unavailable outside SEA runtime.")
    })?;
    let key = format!(
        "{PLUGIN_ASSET_PREFIX}{ZCODE_OFFICIAL_PLUGIN_MARKETPLACE}/{}/{}/{}",
        plugin.definition.name, plugin.definition.version, file.path
    );
    let missing = || OfficialPluginError::new(format!("Bundled plugin asset is missing: {key}"));
    assets.asset(&key).ok_or_else(missing)
}

/// Stores the bundled part of the official marketplace's directory: the store shows a plugin's
/// names, group and description from there.
fn write_official_marketplace(
    storage_root: &str,
    source: &SeedSource,
    host: &BundledPluginsHost,
) -> Result<(), OfficialPluginError> {
    let entries = source.plugins.iter().map(|plugin| {
        let definition = plugin.definition;
        let mut entry = Map::new();
        let mut set = |key: &str, value: Value| entry.insert(key.to_string(), value);
        set("cachePath", json!(cache_root(storage_root, definition)));
        if !definition.component_types.is_empty() {
            set("componentTypes", json!(definition.component_types));
        }
        if let Some(description) = read_seed_plugin_description(source, plugin, host) {
            set("description", json!(description));
        }
        set("name", json!(definition.name));
        set("source", json!(source.kind.name()));
        set("version", json!(definition.version));
        for (key, value) in definition.listing.iter().flatten() {
            set(key, value.clone());
        }
        Value::Object(entry)
    });
    let mut manifest = Map::new();
    manifest.insert("name".to_string(), json!(ZCODE_OFFICIAL_PLUGIN_MARKETPLACE));
    manifest.insert("plugins".to_string(), Value::Array(entries.collect()));
    manifest.insert("version".to_string(), json!(1));
    write_bundled_official_marketplace_partition_sync(&manifest, storage_root)?;
    Ok(())
}

fn manifest_file(plugin: &SeedPlugin) -> Option<&SeedFile> {
    let mut files = plugin.files.iter();
    files.find(|file| file.path == PLUGIN_MANIFEST_PATH)
}

/// The description in the plugin's own manifest; `None` for every manifest that has none.
fn read_seed_plugin_description(
    source: &SeedSource,
    plugin: &SeedPlugin,
    host: &BundledPluginsHost,
) -> Option<String> {
    let bytes = read_seed_file_bytes(source, plugin, manifest_file(plugin)?, host).ok()?;
    let manifest = js_json_parse(&String::from_utf8_lossy(&bytes)).ok()?;
    let description = manifest.get("description")?.as_str()?;
    let blank = description.trim_matches(is_js_whitespace).is_empty();
    (!blank).then(|| description.to_string())
}

/// The JSON file `path`; `None` when there is none (the bundled skills read theirs with it too).
pub(super) fn read_json(path: &str) -> Option<Value> {
    js_json_parse(&String::from_utf8_lossy(&fs::read(path).ok()?)).ok()
}

/// Whether the marker of the cached directory names this content and this version.
fn is_seed_current(target_root: &str, plugin: &SeedPlugin) -> bool {
    read_json(&join(target_root, SEED_MARKER_FILE)).is_some_and(|marker| {
        marker["hash"] == plugin.hash && marker["pluginVersion"] == plugin.definition.version
    })
}

/// Whether a cached directory can serve: its manifest and every required file are there. Another
/// hash only means that there is something newer.
fn is_seed_usable(target_root: &str, definition: &OfficialPluginDefinition) -> bool {
    let manifest = read_json(&join(target_root, PLUGIN_MANIFEST_PATH));
    let mut required = definition.required_seed_paths.iter();
    manifest.is_some_and(|manifest| manifest["name"] == definition.name)
        && required.all(|path| path_exists(&join(target_root, path)))
}

/// The newest usable other version of a plugin; `None` when the current one is usable.
fn find_usable_fallback(
    storage_root: &str,
    definition: &OfficialPluginDefinition,
) -> Result<Option<String>, OfficialPluginError> {
    let target_root = cache_root(storage_root, definition);
    if is_seed_usable(&target_root, definition) {
        return Ok(None);
    }
    let versions_root = dirname(&target_root);
    let entries = match read_directory(&versions_root) {
        Ok(entries) => entries,
        Err(error) if error.code() == Some("ENOENT") => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    // The lock of the plugin stands among the versions, and so does what another process works on.
    let passing = [".backup", ".seed-lock", ".tmp-"];
    let mut names: Vec<String> = entries
        .into_iter()
        .filter(|(name, file_type)| {
            file_type.is_dir()
                && name != definition.version
                && !passing.iter().any(|part| name.contains(part))
        })
        .map(|(name, _)| name)
        .collect();
    let options = CompareOptions {
        numeric: true,
        sensitivity: Sensitivity::Base,
        ..CompareOptions::default()
    };
    names.sort_by(|left, right| locale_compare(right, left, options));
    let mut roots = names.iter().map(|name| join(&versions_root, name));
    Ok(roots.find(|root_path| is_seed_usable(root_path, definition)))
}

/// Puts the temporary directory in the place of the cached one.
fn replace_seed_root(
    temporary_root: &str,
    target_root: &str,
    plugin: &SeedPlugin,
    retry_budget: &OfficialPluginCacheRetryBudget,
    host: &BundledPluginsHost,
) -> Result<(), OfficialPluginError> {
    // A name of its own: a process puts back only the directory it moved away itself.
    let backup_root = format!(
        "{target_root}.backup-{}-{}",
        std::process::id(),
        host.clock.wall_ms()
    );
    let mut moved_to_backup = false;
    make_directories(&dirname(target_root))?;
    if path_exists(target_root) {
        match rename_official_plugin_cache_path(target_root, &backup_root, retry_budget) {
            Ok(()) => moved_to_backup = true,
            // Another process moved it away in between.
            Err(error) if error.is("ENOENT") => {}
            Err(error) => return Err(error),
        }
    }
    if let Err(error) = rename_official_plugin_cache_path(temporary_root, target_root, retry_budget)
    {
        if !is_seed_current(target_root, plugin) {
            if moved_to_backup && !path_exists(target_root) && path_exists(&backup_root) {
                rename_official_plugin_cache_path(&backup_root, target_root, retry_budget)?;
            }
            return Err(error);
        }
        // Another process was faster with the same content.
        remove_official_plugin_cache_directory(temporary_root, retry_budget)?;
    }
    if moved_to_backup {
        remove_official_plugin_cache_directory(&backup_root, retry_budget)?;
    }
    cleanup_legacy_backup(target_root, retry_budget)
}

/// Removes the backup of older programs. It names no owner, so it is never put back.
fn cleanup_legacy_backup(
    target_root: &str,
    retry_budget: &OfficialPluginCacheRetryBudget,
) -> Result<(), OfficialPluginError> {
    let backup_root = format!("{target_root}.backup");
    if !path_exists(&backup_root) {
        return Ok(());
    }
    remove_official_plugin_cache_directory(&backup_root, retry_budget)
}

fn warn_cache_degraded(
    logger: Option<&dyn Logger>,
    error: &OfficialPluginError,
    plugin: &SeedPlugin,
    target_root: &str,
) {
    let Some(logger) = logger else { return };
    let mut extra = Map::new();
    let mut set = |key: &str, value: Value| extra.insert(key.to_string(), value);
    let attempts = get_official_plugin_cache_retry_attempts(error);
    set("attempts", json!(attempts));
    set("degraded", json!(true));
    if let Some(code) = &error.code {
        set("errorCode", json!(code));
    }
    if !plugin.missing_seed_paths.is_empty() {
        set("missingSeedPaths", json!(plugin.missing_seed_paths));
    }
    set("operation", json!("seed_plugin"));
    set("pluginId", json!(plugin.definition.id()));
    set("targetRoot", json!(target_root));
    let context = LogContext {
        module: Some("bootstrap.official_plugin_cache".to_string()),
        extra,
        ..LogContext::default()
    };
    logger.warn("Official plugin cache operation degraded", Some(&context));
}

fn seed_marker(source: &SeedSource, plugin: &SeedPlugin) -> Value {
    json!({
        "hash": plugin.hash,
        "marketplace": ZCODE_OFFICIAL_PLUGIN_MARKETPLACE,
        "plugin": plugin.definition.name,
        "pluginVersion": plugin.definition.version,
        "source": source.kind.name(),
        "version": 1,
    })
}

/// `<storage>/cache/<marketplace>/<name>/<version>`.
fn cache_root(storage_root: &str, definition: &OfficialPluginDefinition) -> String {
    let path = format!(
        "cache/{ZCODE_OFFICIAL_PLUGIN_MARKETPLACE}/{}/{}",
        definition.name, definition.version
    );
    join(storage_root, &path)
}

/// Where the original looks for what it brings along (the bundled skills use the same list): the
/// directory of its script, the directory of its own file, the working directory.
pub fn candidate_base_dirs(process: &PluginHostProcess, runtime_dir: Option<&str>) -> Vec<String> {
    let entrypoint = process.entrypoint.as_deref();
    let entrypoint = entrypoint.filter(|path| !path.is_empty()).map(dirname);
    let dirs = [
        entrypoint,
        runtime_dir.map(str::to_string),
        Some(process.cwd.clone()),
    ];
    dirs.into_iter().flatten().collect()
}

fn should_skip_directory(name: &str, top_level: bool, allowed: &HashSet<&str>) -> bool {
    matches!(name, ".turbo" | "coverage" | ".venv" | "__pycache__")
        || (name == "node_modules" && !(top_level && allowed.contains(name)))
}

fn should_include_plugin_file(relative_path: &str, allowed: &HashSet<&str>) -> bool {
    let mut segments = relative_path.split('/');
    let top_level = segments.clone().next();
    !segments.any(|segment| segment == ".DS_Store" || segment.ends_with(".pyc"))
        && top_level.is_some_and(|name| allowed.contains(name))
}

/// 0755 for what is executable at its source, for the server file and for the scripts of hooks (a
/// packaged list may name no mode); 0644 for everything else.
fn mode_for_seed_file(file_path: &str, source_mode: Option<u32>) -> u32 {
    if source_mode.is_some_and(|mode| mode & 0o111 != 0) {
        return 0o755;
    }
    let lower = file_path.to_ascii_lowercase();
    let server = "dist/mcp/server.js";
    let is_server = lower == server || lower.ends_with(&format!("/{server}"));
    let is_text = [".json", ".md", ".txt"]
        .iter()
        .any(|extension| lower.ends_with(extension));
    if is_server || (file_path.starts_with("hooks/") && !is_text) {
        return 0o755;
    }
    0o644
}

fn hash_seed_files(files: &[SeedFile]) -> String {
    let files: Vec<Value> = files
        .iter()
        .map(|file| {
            let mode = mode_for_seed_file(&file.path, file.mode);
            json!([file.path, file.sha256, mode])
        })
        .collect();
    sha256_hex(to_string(&Value::Array(files)).as_bytes())
}

/// Assets held in memory: the form in which a build hands in its bundled plugins.
impl BundledPluginAssets for HashMap<String, Vec<u8>> {
    fn asset(&self, key: &str) -> Option<Vec<u8>> {
        self.get(key).cloned()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;
    use std::os::unix::fs::{MetadataExt, symlink};
    use std::path::Path;
    use std::sync::Mutex;
    use std::time::Duration;

    use zc_rt::{CancelToken, RtResult, Scheduled};

    use super::*;
    use crate::app::official_plugin_cache_fs::probe::{failure, scratch, with_nodes_texts};

    /// The time of the system, moved on by every wait instead of waiting.
    struct SkippingClock {
        system: SystemClock,
        skipped: Mutex<i64>,
    }

    impl Clock for SkippingClock {
        fn now_ms(&self) -> u64 {
            self.system.now_ms()
        }

        fn wall_ms(&self) -> i64 {
            self.system.wall_ms() + *self.skipped.lock().expect("the waits")
        }

        fn sleep(&self, duration: Duration, _cancel: &CancelToken) -> RtResult<()> {
            *self.skipped.lock().expect("the waits") += duration.as_millis() as i64;
            Ok(())
        }

        fn schedule(&self, _after: Duration, _task: Box<dyn FnOnce() + Send>) -> Scheduled {
            unreachable!("nothing is scheduled")
        }
    }

    /// Keeps the warnings as the probe writes them.
    #[derive(Default)]
    pub(crate) struct Warnings(pub(crate) Mutex<Vec<Value>>);

    impl Logger for Warnings {
        fn debug(&self, _message: &str, _context: Option<&LogContext>) {}
        fn info(&self, _message: &str, _context: Option<&LogContext>) {}
        fn warn(&self, message: &str, context: Option<&LogContext>) {
            let mut warnings = self.0.lock().expect("the warnings");
            warnings.push(json!([message, context]));
        }
        fn error(
            &self,
            _message: &str,
            _error: Option<&(dyn std::error::Error + 'static)>,
            _context: Option<&LogContext>,
        ) {
        }
        fn child(&self, _context: &LogContext) -> Arc<dyn Logger> {
            unreachable!("no child is made")
        }
    }

    fn record(kind: &str, count: usize) -> Vec<String> {
        let record = include_str!("../../../../lanes/t23/bundled_plugins_probe.out");
        let record = with_nodes_texts("lanes/t23/bundled_plugins_probe.out", record);
        let start = format!("{{\"kind\":\"{kind}\"");
        let rows = record.lines().filter(|line| line.starts_with(&start));
        let rows: Vec<String> = rows.map(str::to_string).collect();
        assert_eq!(rows.len(), count, "{kind}");
        rows
    }

    pub(crate) fn members(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
        value.as_object().expect("an object").iter()
    }

    /// `path` with the directories above it.
    pub(crate) fn at(root: &Path, path: &str) -> std::path::PathBuf {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        path
    }

    pub(crate) fn set_mode(path: &Path, mode: u64) {
        let mode = fs::Permissions::from_mode(mode as u32);
        fs::set_permissions(path, mode).expect("a mode");
    }

    /// What stands below `directory`, in the form of the record, and the inode of every directory.
    fn dump(
        directory: &Path,
        prefix: &str,
        tree: &mut BTreeMap<String, Value>,
        inodes: &mut BTreeMap<String, u64>,
    ) {
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        for entry in entries {
            let entry = entry.expect("an entry");
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let kind = entry.file_type().expect("a type");
            let metadata = entry.metadata().expect("the metadata");
            let value = if kind.is_dir() {
                dump(&entry.path(), &format!("{name}/"), tree, inodes);
                inodes.insert(name.clone(), metadata.ino());
                Value::Null
            } else if kind.is_symlink() {
                json!("a link")
            } else {
                let cached = name.starts_with("cache/");
                let mode = cached.then(|| metadata.permissions().mode() & 0o777);
                let text = fs::read_to_string(entry.path()).expect("a text");
                json!([mode, text])
            };
            tree.insert(name, value);
        }
    }

    /// Runs one recorded step in `root`; what differs from the record.
    fn differences(root: &Path, step: &Value) -> Vec<String> {
        for (path, file) in members(&step["files"]) {
            let (text, mode) = match file {
                Value::Array(file) => (&file[0], file[1].as_u64().expect("a mode")),
                text => (text, 0o644),
            };
            let text = text.as_str().expect("a text");
            fs::write(at(root, path), text).expect("a file");
            set_mode(&root.join(path), mode);
        }
        for (path, target) in members(&step["links"]) {
            symlink(target.as_str().expect("a target"), at(root, path)).expect("a link");
        }
        for (path, mode) in members(&step["modes"]) {
            set_mode(&root.join(path), mode.as_u64().expect("a mode"));
        }
        let store = root.join("store");
        let (mut before, mut earlier) = (BTreeMap::new(), BTreeMap::new());
        dump(&store, "", &mut before, &mut earlier);

        let assets = step["assets"].as_object().map(|assets| {
            let assets = assets.iter().map(|(key, text)| {
                let bytes = text.as_str().expect("a text").as_bytes().to_vec();
                (key.clone(), bytes)
            });
            Arc::new(assets.collect::<HashMap<_, _>>()) as Arc<dyn BundledPluginAssets>
        });
        let cwd = root.join(step["bases"][2].as_str().expect("a directory"));
        let process = PluginHostProcess {
            exec_path: "EXEC".to_string(),
            exec_argv: Vec::new(),
            entrypoint: step["bases"][0].as_str().map(str::to_string),
            cwd: cwd.display().to_string(),
            is_sea: assets.is_some(),
        };
        let clock = Arc::new(SkippingClock {
            system: SystemClock::new(),
            skipped: Mutex::new(0),
        });
        let host = BundledPluginsHost {
            base_dirs: candidate_base_dirs(&process, step["bases"][1].as_str()),
            process,
            assets,
            clock: clock.clone(),
        };
        let extra_roots: Vec<String> = match step["input"].get("extraRoots") {
            Some(roots) => serde_json::from_value(roots.clone()).expect("a list"),
            None => Vec::new(),
        };
        let warnings = Warnings::default();
        let input = OfficialPluginRootsInput {
            extra_roots: &extra_roots,
            logger: Some(&warnings),
            storage_root: &store.display().to_string(),
        };
        let started_at = clock.wall_ms();
        let result = resolve_official_plugin_roots(&input, &host);
        let waited = (clock.wall_ms() - started_at) / 1000;
        for (path, _) in members(&step["modes"]) {
            if root.join(path).exists() {
                set_mode(&root.join(path), 0o755);
            }
        }

        let (mut after, mut later) = (BTreeMap::new(), BTreeMap::new());
        dump(&store, "", &mut after, &mut later);
        let gone: Vec<&String> = before
            .keys()
            .filter(|path| !after.contains_key(*path))
            .collect();
        let replaced: Vec<&String> = later
            .iter()
            .filter(|(path, _)| path.split('/').count() == 4)
            .filter(|(path, inode)| earlier.get(*path).is_some_and(|old| old != *inode))
            .map(|(path, _)| path)
            .collect();
        let tree: Map<String, Value> = after
            .iter()
            .filter(|(path, entry)| before.get(*path) != Some(entry))
            .map(|(path, entry)| (path.clone(), entry.clone()))
            .collect();
        let mut recorded_gone: Vec<String> =
            serde_json::from_value(step["gone"].clone()).expect("a list");
        recorded_gone.sort();
        let (result, error) = match result {
            Ok(roots) => (json!(roots), Value::Null),
            Err(error) => (Value::Null, failure(&error)),
        };
        let logs = warnings.0.into_inner().expect("the warnings");
        let parts = [
            ("result", result, &step["result"]),
            ("error", error, &step["error"]),
            ("logs", json!(logs), &step["logs"]),
            ("waited", json!(waited), &step["waited"]),
            ("tree", Value::Object(tree), &step["tree"]),
            ("gone", json!(gone), &json!(recorded_gone)),
            ("replaced", json!(replaced), &step["replaced"]),
        ];
        let differing = parts.iter().filter(|(_, own, recorded)| own != *recorded);
        differing
            .map(|(part, own, recorded)| {
                format!("{part}:\n  own      {own}\n  original {recorded}")
            })
            .collect()
    }

    /// The rows `seed` of bundled_plugins_probe.out.
    #[test]
    fn the_cache_is_seeded_as_the_original_seeds_it() {
        let scratch = scratch("bundled");
        let mut differing = Vec::new();
        for line in record("seed", 54) {
            let name: Value = serde_json::from_str(&line).expect("a JSON row");
            let name = name["case"].as_str().expect("a name").to_string();
            let root = scratch.join(&name);
            for directory in ["d/e/entry", "d/e/run", "d/e/work"] {
                fs::create_dir_all(root.join(directory)).expect("a directory");
            }
            let line = line
                .replace("SCRATCH", &root.display().to_string())
                .replace("OWNPID", &std::process::id().to_string());
            let row: Value = serde_json::from_str(&line).expect("a JSON row");
            for (index, step) in row["steps"].as_array().expect("steps").iter().enumerate() {
                for difference in differences(&root, step) {
                    let text: String = difference.chars().take(1500).collect();
                    differing.push(format!("{name}#{index} {text}"));
                }
            }
        }
        let count = differing.len();
        differing.truncate(6);
        assert!(count == 0, "{count} differ:\n{}", differing.join("\n"));
    }

    /// The rows `missing` and `bases` of bundled_plugins_probe.out.
    #[test]
    fn missing_paths_and_base_directories_are_the_recorded_ones() {
        for line in record("missing", 5) {
            let row: Value = serde_json::from_str(&line).expect("a JSON row");
            let list = |value: &Value| -> Vec<String> {
                serde_json::from_value::<Option<Vec<String>>>(value.clone())
                    .expect("a list")
                    .unwrap_or_default()
            };
            let paths = list(&row["paths"]);
            let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
            let missing = find_missing_official_plugin_seed_paths(&list(&row["required"]), &paths);
            assert_eq!(json!(missing), row["value"], "{line}");
        }
        for line in record("bases", 6) {
            let row: Value = serde_json::from_str(&line).expect("a JSON row");
            let process = PluginHostProcess {
                exec_path: String::new(),
                exec_argv: Vec::new(),
                entrypoint: row["entry"].as_str().map(str::to_string),
                cwd: "SCRATCH/bases".to_string(),
                is_sea: false,
            };
            let dirs = candidate_base_dirs(&process, row["runtime"].as_str());
            assert_eq!(json!(dirs), row["value"], "{line}");
        }
    }

    #[test]
    fn this_build_brings_no_plugins_along() {
        let store = scratch("bundled-none");
        let extra_roots = ["/extra".to_string()];
        let input = OfficialPluginRootsInput {
            extra_roots: &extra_roots,
            logger: None,
            storage_root: &store.display().to_string(),
        };
        let roots = resolve_official_plugin_roots(&input, &BundledPluginsHost::of_process());
        assert_eq!(roots, Ok(extra_roots.to_vec()));
        assert_eq!(fs::read_dir(&store).expect("the storage").count(), 0);
    }
}
