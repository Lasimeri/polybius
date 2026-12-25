//! Port of `packages/services/src/plugins/installedPluginRoots.ts` (65 lines): where the plugins
//! stand that `installed_plugins.json` of a storage directory lists.
//!
//! A file that cannot be read, is no JSON or has another shape is an empty list; an entry without
//! an id, a marketplace or an absolute path is left out.
//!
//! Proven by the 20 `installed` rows of lanes/t26/group_d_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

/// The place of one installed plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPluginRoot {
    /// Always false for a plugin of this list.
    pub default_enabled: bool,
    /// The marketplace it came from.
    pub marketplace: String,
    /// Its directory, absolute.
    pub root_path: String,
}

/// The plugins that the list below `plugin_storage_root` names, in the order of the file.
pub fn read_installed_plugin_roots(plugin_storage_root: &str) -> Vec<InstalledPluginRoot> {
    let file = zc_libs::posix_path::join(&[plugin_storage_root, INSTALLED_PLUGINS_FILE]);
    let Ok(raw) = std::fs::read(file) else {
        return Vec::new();
    };
    let Ok(parsed) = zc_json::js_parse::js_json_parse(&String::from_utf8_lossy(&raw)) else {
        return Vec::new();
    };
    let Some(plugins) = parsed.get("plugins").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    plugins
        .iter()
        .filter_map(|item| {
            let text = |key: &str| {
                let text = item.get(key)?.as_str()?;
                let text = text.trim_matches(zc_json::number::is_js_whitespace);
                (!text.is_empty()).then_some(text)
            };
            text("id")?;
            let marketplace = text("marketplace")?;
            let root_path =
                text("installPath").filter(|path| zc_libs::posix_path::is_absolute(path))?;
            Some(InstalledPluginRoot {
                default_enabled: false,
                marketplace: marketplace.to_owned(),
                root_path: root_path.to_owned(),
            })
        })
        .collect()
}

const INSTALLED_PLUGINS_FILE: &str = "installed_plugins.json";

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn the_list_is_read_as_the_rows_say() {
        let scratch = std::env::current_exe()
            .expect("the test executable")
            .parent()
            .expect("its directory")
            .join(format!("t26-installed-plugins-{}", std::process::id()));
        let rows: Vec<Value> = include_str!("../../../../lanes/t26/group_d_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row"))
            .filter(|row| row["kind"] == "installed")
            .collect();
        assert_eq!(rows.len(), 20);
        for (index, row) in rows.iter().enumerate() {
            let root = scratch.join(index.to_string());
            std::fs::create_dir_all(&root).expect("a scratch directory");
            if let Some(raw) = row["raw"].as_str() {
                std::fs::write(root.join("installed_plugins.json"), raw).expect("a file");
            }
            let answer: Vec<Value> =
                read_installed_plugin_roots(root.to_str().expect("a path of text"))
                    .into_iter()
                    .map(|found| {
                        json!({
                            "defaultEnabled": found.default_enabled,
                            "marketplace": found.marketplace,
                            "rootPath": found.root_path,
                        })
                    })
                    .collect();
            assert_eq!(row["answer"], Value::Array(answer), "{row}");
        }
        std::fs::remove_dir_all(&scratch).expect("the scratch directory goes");
    }
}
