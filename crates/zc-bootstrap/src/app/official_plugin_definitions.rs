//! Port of `apps/zcode-cli/packages/bootstrap/src/app/official-plugin-definitions.ts` (460
//! lines): the table of the plugins the original brings along. This build brings none of their
//! files along; the table says what a set of such files has to look like.
//!
//! RECORDED DEVIATION: the author of a listing has no `url` (original line 62: the vendor's
//! address). The name stays.
//!
//! The Chinese display texts are the original's, written as escapes; the comment beside each
//! names its line there.

use std::sync::OnceLock;

use serde_json::{Map, Value, json};
use zc_contracts::plugins::index::ZCODE_OFFICIAL_PLUGIN_MARKETPLACE;

/// The store entry of a bundled plugin, as it is written into the official marketplace file: the
/// members have the names of a catalog, and `parse_entry_store_listing` of the adapter reads
/// them.
pub type OfficialPluginListingSeed = Map<String, Value>;

/// The name of the browser plugin.
pub const OFFICIAL_BROWSER_USE_PLUGIN_NAME: &str = "browser-use";
/// The id of the browser plugin.
pub const OFFICIAL_BROWSER_USE_PLUGIN_ID: &str = "browser-use@zcode-plugins-official";
/// The host of `node_repl`. It is no plugin for users: no skill, no listing, not in the store. It
/// only carries `dist/mcp/server.js`, which the browser plugin and the computer plugin share, so
/// that each of the two has it without the other.
pub const OFFICIAL_NODE_REPL_HOST_PLUGIN_NAME: &str = "node-repl-host";
/// The id of the `node_repl` host.
pub const OFFICIAL_NODE_REPL_HOST_PLUGIN_ID: &str = "node-repl-host@zcode-plugins-official";
/// The name of the computer plugin.
pub const OFFICIAL_CUA_PLUGIN_NAME: &str = "computer-use";
/// The id of the computer plugin.
pub const OFFICIAL_CUA_PLUGIN_ID: &str = "computer-use@zcode-plugins-official";

/// What the original says about one bundled plugin.
#[derive(Debug, Clone, PartialEq)]
pub struct OfficialPluginDefinition {
    /// `ui` for a plugin with panels: the store has nothing else to go by while the plugin is
    /// not installed. The manifest says the same with `ui.surfaces`.
    pub component_types: &'static [&'static str],
    /// On without a word of the user. Meant for plugins that are content only.
    pub default_enabled: bool,
    /// The store entry; none for a plugin that is not shown.
    pub listing: Option<OfficialPluginListingSeed>,
    /// MCP servers the host provides for this plugin; they are not in its manifest.
    pub host_mcp_server_names: &'static [&'static str],
    /// The name.
    pub name: &'static str,
    /// Without one of these files no cache is made from a set of files.
    pub required_seed_paths: Vec<String>,
    /// Where the plugin's directory may be, relative to a base directory.
    pub root_candidates: Vec<String>,
    /// Further entries of the plugin's directory that belong to it.
    pub runtime_top_level_paths: &'static [&'static str],
    /// The version: the plugin's manifest and the cache directory have the same.
    pub version: &'static str,
}

/// An embedded picture: the audited source of the original asks no server for one.
const OFFICIAL_PLUGIN_ICON: &str = "data:image/svg+xml,%3Csvg xmlns=%22http://www.w3.org/2000/svg%22 width=%2232%22 height=%2232%22%3E%3Crect width=%2232%22 height=%2232%22 rx=%226%22 fill=%22%23666%22/%3E%3C/svg%3E";

/// The files of the `node_repl` host.
pub const OFFICIAL_NODE_REPL_HOST_REQUIRED_SEED_PATHS: [&str; 1] = ["dist/mcp/server.js"];

/// The built viewer panel of the document plugins.
pub const OFFICIAL_OFFICE_VIEWER_RUNTIME_PATHS: [&str; 3] = [
    "dist/server.mjs",
    "dist/ui/assets.json",
    "dist/ui/panel.html",
];

/// The files of the browser plugin.
pub const OFFICIAL_BROWSER_USE_REQUIRED_SEED_PATHS: [&str; 8] = [
    "docs/api.json",
    "docs/documents.json",
    "docs/overview.md",
    // documents.json names the recording guide: without its text the plugin would be incomplete.
    "docs/recording.md",
    "docs/workflow.md",
    "scripts/browser-client.mjs",
    "skills/control-browser/SKILL.md",
    "skills/web-gui-tester/SKILL.md",
];

/// The files of the computer plugin.
pub const OFFICIAL_CUA_REQUIRED_SEED_PATHS: [&str; 3] = [
    "docs/computer-use.md",
    "scripts/computer-use-client.mjs",
    "skills/computer-use/SKILL.md",
];

/// The files of the guide plugin.
pub const OFFICIAL_ZCODE_GUIDE_REQUIRED_SEED_PATHS: [&str; 1] =
    ["skills/zcode-configuration-guide/SKILL.md"];

const VISUALIZE_REQUIRED_SEED_PATHS: [&str; 24] = [
    "skills/visualize/SKILL.md",
    "skills/visualize/references/api.md",
    "skills/visualize/references/styles.md",
    "skills/visualize/tweak.md",
    "skills/visualize/LICENSE.md",
    "skills/visualize/scripts/render.py",
    "skills/visualize/assets/visualize.css",
    "skills/visualize/assets/visualize.html",
    "skills/visualize/assets/calendar.js",
    "skills/visualize/assets/runtime-manifest.json",
    "skills/visualize/scripts/vendor.py",
    "skills/visualize/assets/vendor/manifest.json",
    "skills/visualize/assets/vendor/floating-ui-core-1.7.3.min.js",
    "skills/visualize/assets/vendor/floating-ui-core-1.7.3.min.js.LICENSE",
    "skills/visualize/assets/vendor/floating-ui-dom-1.7.4.min.js",
    "skills/visualize/assets/vendor/floating-ui-dom-1.7.4.min.js.LICENSE",
    "skills/visualize/assets/vendor/lucide-1.17.0.js",
    "skills/visualize/assets/vendor/lucide-1.17.0.js.LICENSE",
    "skills/visualize/assets/vendor/d3-7.9.0.min.js",
    "skills/visualize/assets/vendor/d3-7.9.0.min.js.LICENSE",
    "skills/visualize/widgets/calendar.md",
    "skills/visualize/examples/calendar.html",
    "skills/visualize/assets/standalone-host-bridge.js",
    "skills/visualize/assets/standalone-shell.js",
];

const PLUGIN_CREATOR_REQUIRED_SEED_PATHS: [&str; 8] = [
    "skills/plugin-creator/SKILL.md",
    "skills/plugin-creator/scripts/create-basic-plugin.mjs",
    "skills/plugin-creator/scripts/marketplace-files.mjs",
    "skills/plugin-creator/scripts/upsert-dev-marketplace.mjs",
    "skills/plugin-creator/scripts/scaffold-files.mjs",
    "skills/plugin-creator/scripts/validate-plugin.mjs",
    "skills/plugin-creator/references/plugin-json-spec.md",
    "skills/plugin-creator/references/installing-and-updating.md",
];

/// The four document plugins (original lines 214 to 217): name, skill, display name, Chinese
/// name, version. The version rises with the content, so that an old cache is not used again.
const DOCUMENT_PLUGINS: [(&str, &str, &str, &str, &str); 4] = [
    (
        "documents",
        "docx",
        "Documents",
        "Word\u{6587}\u{6863}",
        "0.2.0",
    ),
    ("pdf", "pdf", "PDF", "PDF", "0.2.1"),
    (
        "presentations",
        "pptx",
        "Presentations",
        "\u{6f14}\u{793a}\u{6587}\u{6863}",
        "0.2.0",
    ),
    (
        "spreadsheets",
        "xlsx",
        "Spreadsheets",
        "\u{7535}\u{5b50}\u{8868}\u{683c}",
        "0.2.0",
    ),
];

/// `OFFICIAL_PLUGIN_DEFINITIONS`.
pub fn official_plugin_definitions() -> &'static [OfficialPluginDefinition] {
    static DEFINITIONS: OnceLock<Vec<OfficialPluginDefinition>> = OnceLock::new();
    DEFINITIONS.get_or_init(build_definitions)
}

/// The bundled plugins that are on by default (`DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS`). Whoever
/// loads plugins has to hand them to the loader, or `default_enabled` has no effect.
pub fn default_enabled_official_plugin_ids() -> Vec<String> {
    official_plugin_definitions()
        .iter()
        .filter(|definition| definition.default_enabled)
        .map(OfficialPluginDefinition::id)
        .collect()
}

/// The MCP servers the host provides for the plugin with this id.
pub fn resolve_official_plugin_host_mcp_server_names(plugin_id: &str) -> Vec<String> {
    official_plugin_definitions()
        .iter()
        .find(|definition| definition.id() == plugin_id)
        .map(|definition| owned(definition.host_mcp_server_names))
        .unwrap_or_default()
}

/// The bundled plugin whose MCP server of this name the host provides: the first definition that
/// lists it. Such a server's name (`node_repl` of browser-use) has no `plugin:` in front, so
/// whoever shows which plugin a process belongs to has to look the plugin up.
pub fn resolve_official_plugin_name_by_host_mcp_server_name(
    server_name: &str,
) -> Option<&'static str> {
    official_plugin_definitions()
        .iter()
        .find(|definition| definition.host_mcp_server_names.contains(&server_name))
        .map(|definition| definition.name)
}

impl OfficialPluginDefinition {
    /// `<name>@<official marketplace>`.
    pub fn id(&self) -> String {
        format!("{}@{ZCODE_OFFICIAL_PLUGIN_MARKETPLACE}", self.name)
    }

    /// A plugin whose directory is called `package`, with nothing else said about it.
    fn new(name: &'static str, package: &str, version: &'static str) -> OfficialPluginDefinition {
        OfficialPluginDefinition {
            component_types: &[],
            default_enabled: false,
            listing: None,
            host_mcp_server_names: &[],
            name,
            required_seed_paths: Vec::new(),
            root_candidates: ["packages/", "../", "../../", "../../../"]
                .map(|base| format!("{base}{package}"))
                .to_vec(),
            runtime_top_level_paths: &[],
            version,
        }
    }
}

fn owned(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| text.to_string()).collect()
}

/// A store entry with the members every one has, in the original's order.
fn listing(
    category: &str,
    display_name: &str,
    chinese_name: &str,
    icon: Option<&str>,
    chinese_description: &str,
) -> OfficialPluginListingSeed {
    let mut listing = Map::new();
    let mut set = |key: &str, value: Value| listing.insert(key.to_string(), value);
    set("author", json!({ "name": "Z.ai" }));
    set("category", json!(category));
    set("displayName", json!(display_name));
    set("displayName_i18n", json!({ "zh-CN": chinese_name }));
    if let Some(icon) = icon {
        set("icon", json!(icon));
    }
    set("description_i18n", json!({ "zh-CN": chinese_description }));
    listing
}

fn build_definitions() -> Vec<OfficialPluginDefinition> {
    let plugin = OfficialPluginDefinition::new;
    let icon = Some(OFFICIAL_PLUGIN_ICON);
    let mut definitions = vec![
        OfficialPluginDefinition {
            default_enabled: true,
            listing: Some(listing(
                "productivity",
                "Visualize",
                // Line 108.
                "\u{4ea4}\u{4e92}\u{89c6}\u{56fe}",
                None,
                // Line 109.
                "\u{5728}\u{5bf9}\u{8bdd}\u{4e2d}\u{521b}\u{5efa}\u{4ea4}\u{4e92}\u{56fe}\u{8868}\u{3001}\u{89e3}\u{91ca}\u{548c}\u{8bbe}\u{8ba1}\u{9884}\u{89c8}\u{3002}",
            )),
            required_seed_paths: owned(&VISUALIZE_REQUIRED_SEED_PATHS),
            ..plugin("visualize", "visualize-plugin", "0.1.0")
        },
        // On by default although it is no content: the host starts nothing and gives the model no
        // tool by itself; the two plugins that use it decide that.
        OfficialPluginDefinition {
            default_enabled: true,
            required_seed_paths: owned(&OFFICIAL_NODE_REPL_HOST_REQUIRED_SEED_PATHS),
            ..plugin(
                OFFICIAL_NODE_REPL_HOST_PLUGIN_NAME,
                "node-repl-host",
                "0.6.1",
            )
        },
        OfficialPluginDefinition {
            listing: Some(listing(
                "developer-tools",
                "Android Emulator",
                // Line 169.
                "Android \u{6a21}\u{62df}\u{5668}",
                icon,
                // Line 172.
                "\u{63d0}\u{4f9b} Android \u{5f00}\u{53d1}\u{5de5}\u{4f5c}\u{6d41}\u{4e0e}\u{6a21}\u{62df}\u{5668}\u{81ea}\u{52a8}\u{5316}\u{80fd}\u{529b}\u{3002}",
            )),
            ..plugin("android-emulator", "android-emulator-plugin", "0.1.0")
        },
        // The manifest declares the skills only; the host adds the `node_repl` server.
        OfficialPluginDefinition {
            default_enabled: true,
            host_mcp_server_names: &["node_repl"],
            listing: Some(listing(
                "productivity",
                "Browser Use",
                // Line 193.
                "\u{6d4f}\u{89c8}\u{5668}\u{64cd}\u{4f5c}",
                icon,
                // Line 196.
                "\u{64cd}\u{4f5c} ZCode \u{5185}\u{7f6e}\u{6d4f}\u{89c8}\u{5668}\u{ff0c}\u{68c0}\u{67e5}\u{7f51}\u{9875}\u{5e76}\u{9a8c}\u{8bc1}\u{4ea4}\u{4e92}\u{3002}",
            )),
            required_seed_paths: owned(&OFFICIAL_BROWSER_USE_REQUIRED_SEED_PATHS),
            ..plugin(
                OFFICIAL_BROWSER_USE_PLUGIN_NAME,
                "browser-use-plugin",
                "0.5.1",
            )
        },
    ];
    definitions.extend(DOCUMENT_PLUGINS.map(document_plugin));
    definitions.extend([
        OfficialPluginDefinition {
            default_enabled: true,
            listing: Some(listing(
                "productivity",
                "Image Search",
                // Line 257.
                "\u{641c}\u{56fe}",
                None,
                // Line 258.
                "\u{67e5}\u{627e}\u{63d2}\u{56fe}\u{4e0e}\u{53c2}\u{8003}\u{914d}\u{56fe}\u{3002}",
            )),
            required_seed_paths: owned(&[".mcp.json"]),
            ..plugin("image-search", "image-search-plugin", "0.1.1")
        },
        OfficialPluginDefinition {
            listing: Some(listing(
                "developer-tools",
                "iOS Simulator",
                // Line 275.
                "iOS \u{6a21}\u{62df}\u{5668}",
                icon,
                // Line 278.
                "\u{63d0}\u{4f9b} iOS \u{5f00}\u{53d1}\u{5de5}\u{4f5c}\u{6d41}\u{4e0e}\u{6a21}\u{62df}\u{5668}\u{81ea}\u{52a8}\u{5316}\u{80fd}\u{529b}\u{3002}",
            )),
            ..plugin("ios-simulator", "ios-simulator-plugin", "0.1.0")
        },
        OfficialPluginDefinition {
            listing: Some(listing(
                "utilities",
                "Restore Legacy Sessions",
                // Line 295.
                "\u{6062}\u{590d}\u{65e7}\u{7248}\u{4f1a}\u{8bdd}",
                icon,
                // Line 298.
                "\u{5c06}\u{65e7}\u{7248}\u{4f1a}\u{8bdd}\u{6062}\u{590d}\u{4e3a} ZCode \u{4efb}\u{52a1}\u{4e0e}\u{4f1a}\u{8bdd}\u{8bb0}\u{5f55}\u{3002}",
            )),
            ..plugin(
                "restore-legacy-sessions",
                "restore-legacy-sessions-plugin",
                "0.1.0",
            )
        },
        OfficialPluginDefinition {
            default_enabled: true,
            listing: Some(listing(
                "utilities",
                "Plugin Creator",
                // Line 319.
                "\u{63d2}\u{4ef6}\u{521b}\u{5efa}\u{5668}",
                None,
                // Line 321.
                "\u{5f00}\u{53d1}\u{3001}\u{6821}\u{9a8c} ZCode \u{63d2}\u{4ef6}\u{ff0c}\u{5b8c}\u{6210}\u{672c}\u{5730} dev \u{5e02}\u{573a}\u{5b89}\u{88c5}\u{3001}\u{8bd5}\u{7528}\u{4e0e}\u{66f4}\u{65b0}\u{3002}",
            )),
            required_seed_paths: owned(&PLUGIN_CREATOR_REQUIRED_SEED_PATHS),
            ..plugin("plugin-creator", "plugin-creator-plugin", "0.1.1")
        },
        OfficialPluginDefinition {
            default_enabled: true,
            listing: Some(listing(
                "utilities",
                "Skill Creator",
                // Line 347.
                "\u{6280}\u{80fd}\u{521b}\u{5efa}\u{5668}",
                icon,
                // Line 349.
                "\u{521b}\u{5efa}\u{3001}\u{7f16}\u{8f91}\u{548c}\u{9a8c}\u{8bc1}\u{53ef}\u{590d}\u{7528}\u{7684} ZCode \u{6280}\u{80fd}\u{3002}",
            )),
            ..plugin("skill-creator", "skill-creator-plugin", "0.1.0")
        },
        guide_plugin(),
        computer_plugin(),
    ]);
    definitions
}

/// One of the document plugins: each has a viewer panel, so each needs the panel's files too.
fn document_plugin(
    (name, skill, display_name, chinese_name, version): (
        &'static str,
        &str,
        &str,
        &str,
        &'static str,
    ),
) -> OfficialPluginDefinition {
    let mut required_seed_paths = vec![
        "agents/visual-judge.md".to_string(),
        format!("skills/{skill}/SKILL.md"),
        format!("skills/{skill}-viewer/SKILL.md"),
    ];
    required_seed_paths.extend(owned(&OFFICIAL_OFFICE_VIEWER_RUNTIME_PATHS));
    // Line 230.
    let description = format!(
        "\u{521b}\u{5efa}\u{3001}\u{7f16}\u{8f91}\u{4e0e}\u{5ba1}\u{9605}{chinese_name}\u{ff08}{}\u{ff09}\u{3002}",
        skill.to_uppercase()
    );
    OfficialPluginDefinition {
        component_types: &["ui"],
        default_enabled: true,
        listing: Some(listing(
            "productivity",
            display_name,
            chinese_name,
            Some(OFFICIAL_PLUGIN_ICON),
            &description,
        )),
        required_seed_paths,
        ..OfficialPluginDefinition::new(name, &format!("{name}-plugin"), version)
    }
}

/// Commands and skills only, so it is on by default.
fn guide_plugin() -> OfficialPluginDefinition {
    let mut listing = listing(
        "utilities",
        "ZCode Guide",
        // Line 368.
        "ZCode \u{4f7f}\u{7528}\u{6307}\u{5357}",
        Some(OFFICIAL_PLUGIN_ICON),
        // Line 371.
        "\u{63d0}\u{4f9b} ZCode \u{914d}\u{7f6e}\u{6307}\u{5357}\u{4e0e}\u{63d2}\u{4ef6}\u{3001}\u{6280}\u{80fd}\u{3001}MCP\u{3001}\u{547d}\u{4ee4}\u{548c}\u{94a9}\u{5b50}\u{8bca}\u{65ad}\u{3002}",
    );
    listing.insert(
        "examplePrompts".to_string(),
        json!([
            "How do I configure MCP servers in ZCode?",
            "Diagnose my current ZCode setup",
        ]),
    );
    listing.insert(
        "examplePrompts_i18n".to_string(),
        // Line 378.
        json!({ "zh-CN": [
            "ZCode \u{91cc}\u{600e}\u{4e48}\u{914d}\u{7f6e} MCP \u{670d}\u{52a1}\u{5668}\u{ff1f}",
            "\u{5e2e}\u{6211}\u{8bca}\u{65ad}\u{5f53}\u{524d}\u{7684} ZCode \u{914d}\u{7f6e}",
        ] }),
    );
    OfficialPluginDefinition {
        default_enabled: true,
        listing: Some(listing),
        required_seed_paths: owned(&OFFICIAL_ZCODE_GUIDE_REQUIRED_SEED_PATHS),
        ..OfficialPluginDefinition::new("zcode-guide", "zcode-guide-plugin", "0.3.0")
    }
}

/// Off by default: it needs a helper of the system, and every new user would get all its tools
/// at the first start. The package keeps its older name `zcode-cua`.
fn computer_plugin() -> OfficialPluginDefinition {
    let mut listing = listing(
        "productivity",
        "Computer Use",
        // Line 409.
        "\u{7535}\u{8111}\u{63a7}\u{5236}",
        None,
        // Line 411.
        "\u{81ea}\u{52a8}\u{5316}\u{684c}\u{9762}\u{5e94}\u{7528}\u{ff1a}\u{667a}\u{80fd}\u{4f53}\u{9a71}\u{52a8}\u{9f20}\u{6807}\u{3001}\u{952e}\u{76d8}\u{4e0e}\u{754c}\u{9762}\u{5143}\u{7d20}\u{ff0c}\u{4ee3}\u{4f60}\u{5b8c}\u{6210}\u{5b9e}\u{9645}\u{4efb}\u{52a1}\u{3002}",
    );
    listing.insert("icon".to_string(), json!(OFFICIAL_PLUGIN_ICON));
    OfficialPluginDefinition {
        host_mcp_server_names: &["node_repl"],
        listing: Some(listing),
        required_seed_paths: owned(&OFFICIAL_CUA_REQUIRED_SEED_PATHS),
        // The image library of its client lies there.
        runtime_top_level_paths: &["node_modules"],
        ..OfficialPluginDefinition::new(OFFICIAL_CUA_PLUGIN_NAME, "zcode-cua-plugin", "0.6.5")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use zc_shared::plugin_marketplaces::DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS;

    use super::*;
    use crate::app::official_plugin_cache_fs::probe::rows;

    /// A definition as the original's object: what is not said is absent.
    fn json_of(definition: &OfficialPluginDefinition) -> Value {
        let mut value = Map::new();
        let mut set = |key: &str, member: Value, said: bool| {
            if said {
                value.insert(key.to_string(), member);
            }
        };
        let types = definition.component_types;
        set("componentTypes", json!(types), !types.is_empty());
        let enabled = definition.default_enabled;
        set("defaultEnabled", json!(enabled), enabled);
        let listing = &definition.listing;
        set("listing", json!(listing), listing.is_some());
        let servers = definition.host_mcp_server_names;
        set("hostMcpServerNames", json!(servers), !servers.is_empty());
        set("name", json!(definition.name), true);
        let paths = &definition.required_seed_paths;
        set("requiredSeedPaths", json!(paths), !paths.is_empty());
        set("rootCandidates", json!(definition.root_candidates), true);
        let extra = definition.runtime_top_level_paths;
        set("runtimeTopLevelPaths", json!(extra), !extra.is_empty());
        set("version", json!(definition.version), true);
        Value::Object(value)
    }

    #[test]
    fn the_table_is_the_originals() {
        let recorded = rows("definitions", 15);
        let definitions = official_plugin_definitions();
        assert_eq!(definitions.len(), recorded.len());
        for (definition, row) in definitions.iter().zip(&recorded) {
            let expected = &row["definition"];
            assert_eq!(json_of(definition), *expected);
            // The marketplace file keeps the order of a listing's members.
            assert_eq!(
                json!(definition.listing).to_string(),
                expected["listing"].to_string()
            );
        }
        let ids = &rows("ids", 1)[0];
        assert_eq!(json!(default_enabled_official_plugin_ids()), ids["enabled"]);
        assert_eq!(
            json!([
                OFFICIAL_BROWSER_USE_PLUGIN_NAME,
                OFFICIAL_BROWSER_USE_PLUGIN_ID,
                OFFICIAL_NODE_REPL_HOST_PLUGIN_NAME,
                OFFICIAL_NODE_REPL_HOST_PLUGIN_ID,
                OFFICIAL_CUA_PLUGIN_NAME,
                OFFICIAL_CUA_PLUGIN_ID,
            ]),
            ids["names"]
        );
        assert_eq!(
            json!([
                &OFFICIAL_NODE_REPL_HOST_REQUIRED_SEED_PATHS[..],
                &OFFICIAL_OFFICE_VIEWER_RUNTIME_PATHS[..],
                &OFFICIAL_BROWSER_USE_REQUIRED_SEED_PATHS[..],
                &OFFICIAL_CUA_REQUIRED_SEED_PATHS[..],
                &OFFICIAL_ZCODE_GUIDE_REQUIRED_SEED_PATHS[..],
            ]),
            ids["paths"]
        );
        for row in rows("hosts", 6) {
            let id = row["id"].as_str().expect("an id");
            let names = resolve_official_plugin_host_mcp_server_names(id);
            assert_eq!(json!(names), row["names"], "{id}");
        }
    }

    /// The rows of the original, lanes/t23/plugin_host_name_probe.ts. Two definitions list
    /// `node_repl`: the first one is the answer.
    #[test]
    fn a_host_server_names_its_plugin_as_the_original() {
        let record = include_str!("../../../../lanes/t23/plugin_host_name_probe.out");
        let mut played = 0;
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a JSON row");
            let server = row["server"].as_str().expect("a server name");
            let name = resolve_official_plugin_name_by_host_mcp_server_name(server);
            assert_eq!(json!(name), row["name"], "{server:?}");
            played += 1;
        }
        assert_eq!(played, 8);
    }

    /// The settings take their own list from zc-shared: both have to say the same.
    #[test]
    fn the_settings_and_the_table_agree_on_what_is_on_by_default() {
        let table = default_enabled_official_plugin_ids();
        let table: BTreeSet<&str> = table.iter().map(String::as_str).collect();
        assert_eq!(table, BTreeSet::from(DEFAULT_ENABLED_OFFICIAL_PLUGIN_IDS));
    }
}
