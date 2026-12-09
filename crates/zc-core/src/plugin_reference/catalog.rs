//! Port of `apps/zcode-cli/packages/core/src/plugin-reference/catalog.ts` (82 lines).
//!
//! Builds the plugin identity catalog a session freezes: bootstrap builds it once from the
//! result of resolveStartupPlugins when the App (session runtime) is created; it does not follow
//! later workspace configuration changes. The original's `[...set].sort()` is a deduplication
//! followed by `sort_by_code_units` (UTF-16 code unit order, the default `Array.sort`).

use std::collections::{BTreeMap, BTreeSet};

use zc_contracts::plugins::index::{
    PluginComponentKind, PluginMetadata, PluginReferenceCatalog, PluginReferenceCatalogEntry,
};

/// The original's default `Array.prototype.sort`: UTF-16 code unit order.
fn sort_by_code_units(values: &mut [String]) {
    values.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
}

fn collect_declared_names(plugin: &PluginMetadata, kind: PluginComponentKind) -> Vec<String> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for group in &plugin.components {
        if group.kind != kind {
            continue;
        }
        for item in &group.items {
            let name = item.name.trim();
            if name.is_empty() {
                continue;
            }
            names.insert(format!("{}:{}", plugin.name, name));
        }
    }
    let mut names: Vec<String> = names.into_iter().collect();
    sort_by_code_units(&mut names);
    names
}

/// `collectDeclaredSkillQualifiedNames(plugin)`.
fn collect_declared_skill_qualified_names(plugin: &PluginMetadata) -> Vec<String> {
    collect_declared_names(plugin, PluginComponentKind::Skill)
}

/// `collectDeclaredSubagentNames(plugin)`.
fn collect_declared_subagent_names(plugin: &PluginMetadata) -> Vec<String> {
    collect_declared_names(plugin, PluginComponentKind::Agent)
}

/// `buildPluginReferenceCatalog(plugins)`: the identity catalog from the plugin loader's
/// authoritative metadata.
/// - Every discovered plugin (disabled ones too) enters the catalog: a disabled entry backs the
///   `disabled_in_session` diagnostic and the picker filter, and cannot be referenced.
/// - Conflict: several enabled plugins of the same manifest.name mark each other in
///   `conflicting_plugin_ids` (the V1 fail-closed evidence). A disabled entry takes no part.
pub fn build_plugin_reference_catalog(plugins: &[PluginMetadata]) -> PluginReferenceCatalog {
    let mut enabled_ids_by_name: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for plugin in plugins {
        if !plugin.enabled {
            continue;
        }
        enabled_ids_by_name
            .entry(plugin.name.as_str())
            .or_default()
            .push(plugin.id.as_str());
    }

    let entries = plugins
        .iter()
        .map(|plugin| {
            let same_name_enabled_ids: &[&str] = if plugin.enabled {
                enabled_ids_by_name
                    .get(plugin.name.as_str())
                    .map(Vec::as_slice)
                    .unwrap_or(&[])
            } else {
                &[]
            };
            let mut conflicting_plugin_ids: Vec<String> = same_name_enabled_ids
                .iter()
                .filter(|id| **id != plugin.id)
                .map(|id| id.to_string())
                .collect();
            sort_by_code_units(&mut conflicting_plugin_ids);
            // mcp_server_names come from the namespaced servers the enabled branch resolved
            // (`plugin:${name}:${server}`); a disabled plugin has none and stays empty.
            let mut mcp_server_names = plugin.mcp_server_names.clone();
            sort_by_code_units(&mut mcp_server_names);
            PluginReferenceCatalogEntry {
                plugin_id: plugin.id.clone(),
                name: plugin.name.clone(),
                marketplace: plugin.marketplace.clone(),
                enabled: plugin.enabled,
                conflicting_plugin_ids,
                skill_qualified_names: collect_declared_skill_qualified_names(plugin),
                mcp_server_names,
                subagent_names: collect_declared_subagent_names(plugin),
                root_path: plugin.root_path.clone(),
                ui_surfaces: plugin
                    .ui_surfaces
                    .as_ref()
                    .filter(|surfaces| !surfaces.is_empty())
                    .cloned(),
            }
        })
        .collect();

    PluginReferenceCatalog { plugins: entries }
}

/// `findPluginReferenceCatalogEntry(catalog, pluginId)`.
pub fn find_plugin_reference_catalog_entry<'a>(
    catalog: Option<&'a PluginReferenceCatalog>,
    plugin_id: &str,
) -> Option<&'a PluginReferenceCatalogEntry> {
    catalog?
        .plugins
        .iter()
        .find(|entry| entry.plugin_id == plugin_id)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn meta(id: &str, enabled: bool, extra: serde_json::Value) -> PluginMetadata {
        let (name, marketplace) = id.split_once('@').expect("id has @");
        let mut value = json!({
            "id": id, "name": name, "marketplace": marketplace, "enabled": enabled,
            "rootPath": format!("/plugins/{id}"), "mcpServerNames": [], "components": [],
            "commandRootCount": 0, "dataPath": "", "declaredMcpServerNames": [],
            "manifestPath": "", "hookDetails": [], "skillCount": 0, "skillRootCount": 0,
            "source": "inline",
        });
        for (key, field) in extra.as_object().expect("object") {
            value[key] = field.clone();
        }
        serde_json::from_value(value).expect("metadata deserializes")
    }

    // Expected value: lanes/t6/run7_plugin_reference_probe.ts (row `catalog`; the probe's
    // `solo@m` ui surface is left out here).
    #[test]
    fn builds_the_catalog_like_the_original() {
        let catalog = build_plugin_reference_catalog(&[
            meta(
                "k@m1",
                true,
                json!({
                    "mcpServerNames": ["plugin:k:z", "plugin:k:a"],
                    "components": [
                        {"kind": "skill", "items": [{"name": " b "}, {"name": "a"}, {"name": "  "}, {"name": "a"}]},
                        {"kind": "agent", "items": [{"name": "w"}]},
                        {"kind": "command", "items": [{"name": "c"}]}
                    ],
                    "uiSurfaces": []
                }),
            ),
            meta("k@m2", true, json!({})),
            meta("k@m0", true, json!({})),
            meta("k@m3", false, json!({})),
            meta("solo@m", true, json!({})),
        ]);
        let expected = r#"{"plugins":[{"pluginId":"k@m1","name":"k","marketplace":"m1","enabled":true,"conflictingPluginIds":["k@m0","k@m2"],"skillQualifiedNames":["k:a","k:b"],"mcpServerNames":["plugin:k:a","plugin:k:z"],"subagentNames":["k:w"],"rootPath":"/plugins/k@m1"},{"pluginId":"k@m2","name":"k","marketplace":"m2","enabled":true,"conflictingPluginIds":["k@m0","k@m1"],"skillQualifiedNames":[],"mcpServerNames":[],"subagentNames":[],"rootPath":"/plugins/k@m2"},{"pluginId":"k@m0","name":"k","marketplace":"m0","enabled":true,"conflictingPluginIds":["k@m1","k@m2"],"skillQualifiedNames":[],"mcpServerNames":[],"subagentNames":[],"rootPath":"/plugins/k@m0"},{"pluginId":"k@m3","name":"k","marketplace":"m3","enabled":false,"conflictingPluginIds":[],"skillQualifiedNames":[],"mcpServerNames":[],"subagentNames":[],"rootPath":"/plugins/k@m3"},{"pluginId":"solo@m","name":"solo","marketplace":"m","enabled":true,"conflictingPluginIds":[],"skillQualifiedNames":[],"mcpServerNames":[],"subagentNames":[],"rootPath":"/plugins/solo@m"}]}"#;
        assert_eq!(
            serde_json::to_string(&catalog).expect("serializes"),
            expected
        );
        let found = find_plugin_reference_catalog_entry(Some(&catalog), "k@m3");
        assert_eq!(found.map(|entry| entry.enabled), Some(false));
        assert!(find_plugin_reference_catalog_entry(None, "k@m3").is_none());
    }
}
