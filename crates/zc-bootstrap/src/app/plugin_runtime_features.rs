//! Port of `apps/zcode-cli/packages/bootstrap/src/app/plugin-runtime-features.ts` (34 lines): what
//! the runtime switches on for the two bundled plugins that share the `node_repl` server.
//!
//! `node_repl` itself is never set here: it is an MCP server, and that member would register the
//! older built-in tool beside it.

use zc_adapters::skills::roots::join;
use zc_contracts::plugins::index::PluginMetadata;
use zc_core::runtime::types::RuntimeFeatures;

use super::official_plugin_definitions::{OFFICIAL_BROWSER_USE_PLUGIN_ID, OFFICIAL_CUA_PLUGIN_ID};

/// The switches for the plugins of a discovery.
pub fn resolve_plugin_runtime_features(plugins: &[PluginMetadata]) -> RuntimeFeatures {
    let enabled = |id: &str| {
        plugins
            .iter()
            .find(|plugin| plugin.id == id && plugin.enabled)
    };
    let browser_use_plugin = enabled(OFFICIAL_BROWSER_USE_PLUGIN_ID);
    RuntimeFeatures {
        node_repl: None,
        browser_use: browser_use_plugin.map(|_| true),
        computer_use: enabled(OFFICIAL_CUA_PLUGIN_ID).map(|_| true),
        browser_documentation_root: browser_use_plugin
            .map(|plugin| join(&plugin.root_path, "docs")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::*;
    use crate::app::official_plugin_cache_fs::probe::rows;

    fn plugin(row: &Value) -> PluginMetadata {
        let mut metadata = json!({
            "commandRootCount": 0, "components": [], "dataPath": "", "declaredMcpServerNames": [],
            "hookDetails": [], "manifestPath": "", "marketplace": "", "mcpServerNames": [],
            "name": "", "skillCount": 0, "skillRootCount": 0, "source": "official",
        });
        for (key, value) in row.as_object().expect("a plugin") {
            metadata[key] = value.clone();
        }
        serde_json::from_value(metadata).expect("the metadata of a plugin")
    }

    /// The rows `features` of plugin_seed_leaves_probe.out.
    #[test]
    fn the_two_plugins_switch_on_what_they_do_in_the_original() {
        for row in rows("features", 7) {
            let plugins = row["plugins"].as_array().expect("the plugins");
            let plugins: Vec<PluginMetadata> = plugins.iter().map(plugin).collect();
            let features = resolve_plugin_runtime_features(&plugins);
            let mut value = Map::new();
            for (key, member) in [
                ("nodeRepl", features.node_repl.map(Value::from)),
                ("browserUse", features.browser_use.map(Value::from)),
                ("computerUse", features.computer_use.map(Value::from)),
                (
                    "browserDocumentationRoot",
                    features.browser_documentation_root.map(Value::from),
                ),
            ] {
                if let Some(member) = member {
                    value.insert(key.to_string(), member);
                }
            }
            assert_eq!(Value::Object(value), row["value"], "{row}");
        }
    }
}
