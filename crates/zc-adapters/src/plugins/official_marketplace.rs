//! Port of `apps/zcode-cli/packages/adapters/src/plugins/official-marketplace.ts`: the directory
//! file of the official marketplace, merged from two parts that are stored on their own: the
//! plugins an application brings along (`bundled-marketplace.json`) and the downloaded directory
//! (`cdn-marketplace.json`).
//!
//! The set of bundled plugins is an input and empty in this build. No address stands here.

use std::fs;

use serde_json::{Map, Value, json};
use zc_contracts::plugins::index::ZCODE_OFFICIAL_PLUGIN_MARKETPLACE;
use zc_json::stringify::{js_ordered, to_string_pretty};

use super::helpers::{make_directories, read_text, relative, resolve_from_cwd};
use super::source_errors::PluginError;
use crate::config::file_config_adapter::js_json_parse;
use crate::skills::roots::{dirname, resolve_path};

const BUNDLED_PARTITION_FILE: &str = "bundled-marketplace.json";
const CDN_PARTITION_FILE: &str = "cdn-marketplace.json";
const MERGED_MARKETPLACE_FILE: &str = "marketplace.json";

type JsonRecord = Map<String, Value>;

/// Stores the part of the bundled plugins; the merged directory.
pub fn write_bundled_official_marketplace_partition_sync(
    manifest: &JsonRecord,
    storage_root: &str,
) -> Result<JsonRecord, PluginError> {
    assert_official_manifest(manifest)?;
    write_json_file_sync(
        &partition_path(storage_root, BUNDLED_PARTITION_FILE),
        &json!({ "manifest": manifest, "version": 1 }),
    )?;
    rebuild_official_marketplace_sync(storage_root)
}

/// Stores the downloaded part; the merged directory.
pub fn write_cdn_official_marketplace_partition_sync(
    manifest: &JsonRecord,
    storage_root: &str,
) -> Result<JsonRecord, PluginError> {
    assert_official_manifest(manifest)?;
    write_json_file_sync(
        &partition_path(storage_root, CDN_PARTITION_FILE),
        &Value::Object(manifest.clone()),
    )?;
    rebuild_official_marketplace_sync(storage_root)
}

/// The cache directories of the bundled plugins, each strictly inside its own plugin's cache;
/// `None` when no bundled part is stored.
pub fn load_bundled_official_plugin_roots_sync(storage_root: &str) -> Option<Vec<String>> {
    let manifest = read_bundled_partition(storage_root)?;
    let official_cache_root = resolve_path(
        &resolve_from_cwd(storage_root),
        &format!("cache/{ZCODE_OFFICIAL_PLUGIN_MARKETPLACE}"),
    );
    let roots = read_plugin_entries(Some(&manifest))
        .into_iter()
        .filter_map(|plugin| {
            let name = read_plugin_name(plugin)?;
            let cache_path = plugin
                .get("cachePath")
                .and_then(Value::as_str)
                .filter(|path| !path.is_empty())?;
            let plugin_cache_root = resolve_path(&official_cache_root, name);
            let resolved = resolve_from_cwd(cache_path);
            (is_strict_descendant(&official_cache_root, &plugin_cache_root)
                && is_strict_descendant(&plugin_cache_root, &resolved))
            .then_some(resolved)
        })
        .collect();
    Some(roots)
}

/// The two parts are stored on their own and then merged: with one file, the start of the
/// application would overwrite the downloaded directory, or a refresh the bundled one. For equal
/// names the downloaded entry counts, since it can be refreshed; only the merged list drops the
/// other one, no bundled cache is deleted.
fn rebuild_official_marketplace_sync(storage_root: &str) -> Result<JsonRecord, PluginError> {
    let bundled_manifest = read_bundled_partition(storage_root);
    let cdn_manifest = read_json_record(&partition_path(storage_root, CDN_PARTITION_FILE));
    let cdn_plugins = read_plugin_entries(cdn_manifest.as_ref());
    let cdn_plugin_names: Vec<&str> = cdn_plugins
        .iter()
        .filter_map(|plugin| read_plugin_name(plugin))
        .collect();
    let bundled_plugins = read_plugin_entries(bundled_manifest.as_ref())
        .into_iter()
        .filter(|plugin| {
            read_plugin_name(plugin).is_some_and(|name| !cdn_plugin_names.contains(&name))
        });
    let plugins: Vec<Value> = cdn_plugins
        .iter()
        .copied()
        .chain(bundled_plugins)
        .map(|plugin| Value::Object(plugin.clone()))
        .collect();

    let mut merged = bundled_manifest.clone().unwrap_or_default();
    merged.extend(cdn_manifest.clone().unwrap_or_default());
    merged.insert(
        "name".to_string(),
        Value::from(ZCODE_OFFICIAL_PLUGIN_MARKETPLACE),
    );
    merged.insert("plugins".to_string(), Value::Array(plugins));
    let merged = js_ordered(merged);
    write_json_file_sync(
        &partition_path(storage_root, MERGED_MARKETPLACE_FILE),
        &Value::Object(merged.clone()),
    )?;
    Ok(merged)
}

/// The manifest of the bundled part.
fn read_bundled_partition(storage_root: &str) -> Option<JsonRecord> {
    let mut value = read_json_record(&partition_path(storage_root, BUNDLED_PARTITION_FILE))?;
    if value.get("version").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    match value.remove("manifest") {
        Some(Value::Object(manifest)) => Some(manifest),
        _ => None,
    }
}

fn read_plugin_entries(manifest: Option<&JsonRecord>) -> Vec<&JsonRecord> {
    manifest
        .and_then(|manifest| manifest.get("plugins"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .collect()
}

fn read_plugin_name(plugin: &JsonRecord) -> Option<&str> {
    plugin
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
}

fn is_strict_descendant(parent_path: &str, child_path: &str) -> bool {
    let relative_path = relative(parent_path, child_path);
    !relative_path.is_empty() && relative_path != ".." && !relative_path.starts_with("../")
}

fn assert_official_manifest(manifest: &JsonRecord) -> Result<(), PluginError> {
    if manifest.get("name").and_then(Value::as_str) == Some(ZCODE_OFFICIAL_PLUGIN_MARKETPLACE) {
        return Ok(());
    }
    Err(PluginError::new(format!(
        "Official marketplace manifest must be named {ZCODE_OFFICIAL_PLUGIN_MARKETPLACE}"
    )))
}

fn partition_path(storage_root: &str, file_name: &str) -> String {
    resolve_path(
        &resolve_from_cwd(storage_root),
        &format!("marketplaces/{ZCODE_OFFICIAL_PLUGIN_MARKETPLACE}/{file_name}"),
    )
}

fn read_json_record(path: &str) -> Option<JsonRecord> {
    match js_json_parse(&read_text(path).ok()?).ok()? {
        Value::Object(record) => Some(record),
        _ => None,
    }
}

/// Writes the file unless it holds these bytes already: the directory is rebuilt at every start.
/// A file that cannot be read is written, so that the caller sees the error of the write.
fn write_json_file_sync(path: &str, value: &Value) -> Result<(), PluginError> {
    let contents = format!("{}\n", to_string_pretty(value, 2));
    make_directories(&dirname(path))?;
    if read_text(path).is_ok_and(|current| current == contents) {
        return Ok(());
    }
    fs::write(path, contents).map_err(|error| PluginError::system(&error, "open", path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::helpers::probe::SourcesCase;

    #[test]
    fn the_two_parts_merge_as_in_the_original() {
        for mut case in SourcesCase::all("official", 6) {
            let root = case.path("");
            for index in 0..case.step_count() {
                let step = case.step_value(index);
                let result = match &step {
                    Value::String(_) => Ok(Some(
                        json!(load_bundled_official_plugin_roots_sync(&root)).to_string(),
                    )),
                    step => {
                        let manifest = step[1].as_object().expect("a manifest");
                        let written = if step[0] == "bundled" {
                            write_bundled_official_marketplace_partition_sync(manifest, &root)
                        } else {
                            write_cdn_official_marketplace_partition_sync(manifest, &root)
                        };
                        written.map(|_| None)
                    }
                };
                case.assert_step(&result);
            }
        }
    }
}
